//! Which of a take's channels carry its sound. An interface records every input, so a take
//! sung into one microphone can arrive as four channels with the voice on one of them.
//! Averaging all four would read the voice at a quarter of its level, so capture reads only the
//! channels that carry the take's sound, and says which.
//!
//! [`ChannelLevels`] measures each channel over the whole take: the RMS of every 50 ms block
//! ([`LEVEL_BLOCK_SECS`]), kept as a histogram in 0.1 dB steps, so it holds no samples and its
//! size does not grow with the take. A channel's *level* is the 95th percentile of its blocks
//! ([`LEVEL_PERCENTILE`]), the loud part of the take that a single pop cannot set alone, and its
//! *floor* is the 10th percentile ([`FLOOR_PERCENTILE`]), its quiet. The take's *noise floor* is
//! the quietest channel's floor: what an input reads when nothing is sung into it, or between
//! phrases. A channel's own floor is not its noise floor, since a voice that never pauses has a
//! floor near its level.
//!
//! [`choose_channels`] then reads a channel when it carries sound, its level at least
//! [`OVER_FLOOR_DB`] over the take's noise floor, and that sound is within [`WITHIN_LOUDEST_DB`]
//! of the loudest channel's that carries sound. The channels read are averaged, so two channels
//! of one source (a stereo microphone) are read as before, and a quieter channel (another
//! microphone's bleed) never pulls the voice down by more than the window allows. When no
//! channel carries sound, every channel is read, as before. Each channel's verdict is kept, so
//! a channel left out is never left out silently.

use crate::error::{Error, Result};
use crate::stage::Chunk;

/// The length of each block a channel's level is measured over, in seconds.
pub const LEVEL_BLOCK_SECS: f64 = 0.05;

/// Which of a channel's blocks gives its level: the 95th percentile of their RMS.
pub const LEVEL_PERCENTILE: f64 = 0.95;

/// Which of a channel's blocks gives its noise floor: the 10th percentile of their RMS.
pub const FLOOR_PERCENTILE: f64 = 0.10;

/// How far over the take's noise floor a channel's level must stand for the channel to carry
/// sound, in dB.
pub const OVER_FLOOR_DB: f64 = 12.0;

/// How far under the loudest channel that carries sound another such channel may be and still
/// be read, in dB. Averaging a channel this far under the loudest lowers the loudest's level
/// by at most 3.7 dB (by a factor of (1 + 10^(-10/20)) / 2), against 12 dB for one of four
/// channels averaged with three silent ones.
pub const WITHIN_LOUDEST_DB: f64 = 10.0;

/// The histogram's lowest bin, in dB: a quieter block, short of digital silence, counts here.
const LOWEST_DB: f64 = -200.0;
/// The histogram's step, in dB.
const BIN_DB: f64 = 0.1;
/// Bins from [`LOWEST_DB`] to +10 dB, above full scale, where a block of overs would land.
const BINS: usize = 2100;

/// One channel's level and floor over a take, in dB from full scale. Each is
/// `f64::NEG_INFINITY` when that many of its blocks are digital silence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelLevel {
    /// The 95th percentile of the channel's 50 ms RMS.
    pub level_db: f64,
    /// The 10th percentile of the channel's 50 ms RMS.
    pub floor_db: f64,
}

impl ChannelLevel {
    /// Whether the channel is digital silence through at least 95% of the take.
    pub fn is_silent(&self) -> bool {
        self.level_db == f64::NEG_INFINITY
    }
}

/// What became of one channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// It carries sound within [`WITHIN_LOUDEST_DB`] of the loudest, and is read.
    Read,
    /// It carries sound, `under_db` under the loudest channel that does: more than
    /// [`WITHIN_LOUDEST_DB`], so it is not read.
    Quieter { under_db: f64 },
    /// Its level is less than [`OVER_FLOOR_DB`] over the take's noise floor.
    Noise,
    /// Digital silence.
    Silent,
}

/// One channel, measured and judged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Channel {
    pub level: ChannelLevel,
    pub verdict: Verdict,
}

/// Every channel of a take, in order, each with its verdict, and the take's noise floor they
/// were judged against.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelChoice {
    pub channels: Vec<Channel>,
    /// The quietest channel's floor, in dB from full scale: `f64::NEG_INFINITY` when that is
    /// digital silence.
    pub floor_db: f64,
}

impl ChannelChoice {
    /// Whether any channel carries sound. When none does, every channel is read.
    pub fn carries_sound(&self) -> bool {
        self.channels.iter().any(|c| c.verdict == Verdict::Read)
    }

    /// The channels read, counted from 0: those whose verdict is [`Verdict::Read`], or every
    /// channel when none carries sound.
    pub fn read(&self) -> Vec<u16> {
        let all = 0..u16::try_from(self.channels.len()).unwrap_or(u16::MAX);
        if self.carries_sound() {
            all.filter(|&i| self.channels[usize::from(i)].verdict == Verdict::Read)
                .collect()
        } else {
            all.collect()
        }
    }
}

/// Judges each channel by its level (see the module's rule).
pub fn choose_channels(levels: &[ChannelLevel]) -> ChannelChoice {
    let floor_db = levels
        .iter()
        .map(|l| l.floor_db)
        .fold(f64::INFINITY, f64::min);
    let carries_sound = |l: &ChannelLevel| !l.is_silent() && l.level_db - floor_db >= OVER_FLOOR_DB;
    let loudest = levels
        .iter()
        .filter(|l| carries_sound(l))
        .map(|l| l.level_db)
        .fold(f64::NEG_INFINITY, f64::max);
    let channels = levels
        .iter()
        .map(|&level| {
            let verdict = if level.is_silent() {
                Verdict::Silent
            } else if !carries_sound(&level) {
                Verdict::Noise
            } else if loudest - level.level_db <= WITHIN_LOUDEST_DB {
                Verdict::Read
            } else {
                Verdict::Quieter {
                    under_db: loudest - level.level_db,
                }
            };
            Channel { level, verdict }
        })
        .collect();
    ChannelChoice { channels, floor_db }
}

/// Measures each channel of a take, a chunk at a time: fed every chunk a source yields, then
/// [`finish`](ChannelLevels::finish)ed. It holds one block's sums and a histogram per channel,
/// never the samples.
#[derive(Debug, Default)]
pub struct ChannelLevels {
    /// The take's rate and channel count, once the first chunk has come.
    format: Option<(u32, u16)>,
    /// Frames to a block, at the take's rate.
    block: usize,
    /// Frames in the block so far.
    filled: usize,
    /// The block's sum of squares, per channel.
    sums: Vec<f64>,
    histograms: Vec<Histogram>,
}

impl ChannelLevels {
    pub fn new() -> ChannelLevels {
        ChannelLevels::default()
    }

    /// Adds a chunk. A chunk that is not whole frames, or whose rate or channel count is not
    /// the first chunk's, is refused.
    pub fn push(&mut self, chunk: &Chunk) -> Result<()> {
        let channels = usize::from(chunk.channels);
        if channels == 0 || !chunk.samples.len().is_multiple_of(channels) {
            return Err(Error::Invalid(format!(
                "a chunk of {} samples is not a whole number of {}-channel frames",
                chunk.samples.len(),
                chunk.channels
            )));
        }
        match self.format {
            None => {
                self.format = Some((chunk.rate, chunk.channels));
                self.block = ((f64::from(chunk.rate) * LEVEL_BLOCK_SECS).round() as usize).max(1);
                self.sums = vec![0.0; channels];
                self.histograms = (0..channels).map(|_| Histogram::new()).collect();
            }
            Some((rate, held)) if (rate, held) != (chunk.rate, chunk.channels) => {
                return Err(Error::Invalid(format!(
                    "the take changed from {rate} Hz and {held} channels to {} Hz and {} \
                     mid-stream",
                    chunk.rate, chunk.channels
                )));
            }
            Some(_) => {}
        }
        for frame in chunk.samples.chunks_exact(channels) {
            for (sum, &s) in self.sums.iter_mut().zip(frame) {
                *sum += f64::from(s) * f64::from(s);
            }
            self.filled += 1;
            if self.filled == self.block {
                self.flush();
            }
        }
        Ok(())
    }

    /// Each channel's level and noise floor, in order: `None` when no chunk came. A last
    /// block shorter than the rest counts as one block, over the frames it has.
    pub fn finish(mut self) -> Option<Vec<ChannelLevel>> {
        self.format?;
        if self.filled > 0 {
            self.flush();
        }
        Some(
            self.histograms
                .iter()
                .map(|h| ChannelLevel {
                    level_db: h.percentile(LEVEL_PERCENTILE),
                    floor_db: h.percentile(FLOOR_PERCENTILE),
                })
                .collect(),
        )
    }

    /// Counts the block so far in each channel's histogram, and starts the next.
    fn flush(&mut self) {
        let frames = self.filled as f64;
        for (sum, histogram) in self.sums.iter_mut().zip(&mut self.histograms) {
            histogram.add(*sum / frames);
            *sum = 0.0;
        }
        self.filled = 0;
    }
}

/// How many blocks fell at each level, in [`BIN_DB`] steps, and how many were digital silence.
#[derive(Debug)]
struct Histogram {
    silent: u64,
    bins: Vec<u64>,
    total: u64,
}

impl Histogram {
    fn new() -> Histogram {
        Histogram {
            silent: 0,
            bins: vec![0; BINS],
            total: 0,
        }
    }

    /// Counts a block by its mean square.
    fn add(&mut self, mean_square: f64) {
        self.total += 1;
        if mean_square <= 0.0 {
            self.silent += 1;
            return;
        }
        let db = 10.0 * mean_square.log10();
        let bin = ((db - LOWEST_DB) / BIN_DB)
            .floor()
            .clamp(0.0, (BINS - 1) as f64) as usize;
        self.bins[bin] += 1;
    }

    /// The level at or below which a fraction `p` of the blocks fall: the middle of its bin, or
    /// `f64::NEG_INFINITY` when it falls among the silent blocks.
    fn percentile(&self, p: f64) -> f64 {
        let rank = ((p * self.total as f64).ceil() as u64).clamp(1, self.total.max(1));
        if rank <= self.silent {
            return f64::NEG_INFINITY;
        }
        let mut seen = self.silent;
        for (i, &count) in self.bins.iter().enumerate() {
            seen += count;
            if seen >= rank {
                return LOWEST_DB + (i as f64 + 0.5) * BIN_DB;
            }
        }
        f64::NEG_INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `secs` of `channels` channels at 1 kHz, channel `c`'s sample at frame `i` from `f(c, i)`.
    fn chunk(channels: u16, secs: f64, f: impl Fn(usize, usize) -> f32) -> Chunk {
        let frames = (secs * 1000.0) as usize;
        let samples = (0..frames)
            .flat_map(|i| (0..usize::from(channels)).map(move |c| (i, c)))
            .map(|(i, c)| f(c, i))
            .collect();
        Chunk {
            rate: 1000,
            channels,
            start_frame: 0,
            samples,
        }
    }

    fn levels(chunk: &Chunk) -> Vec<ChannelLevel> {
        let mut levels = ChannelLevels::new();
        levels.push(chunk).unwrap();
        levels.finish().unwrap()
    }

    /// A square wave of amplitude `a` (RMS `a`) in its first half, silence after.
    fn half_sung(a: f32, i: usize) -> f32 {
        if i < 1000 {
            if i.is_multiple_of(2) { a } else { -a }
        } else {
            0.0
        }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() <= BIN_DB
    }

    #[test]
    fn a_channel_is_measured_by_its_loud_blocks_and_its_quiet_ones() {
        // One second at 0.1 (-20 dBFS) and one at 0.001 (-60 dBFS).
        let take = chunk(1, 2.0, |_, i| {
            let a = if i < 1000 { 0.1 } else { 0.001 };
            if i.is_multiple_of(2) { a } else { -a }
        });
        let [level] = levels(&take)[..] else {
            panic!("one channel")
        };
        assert!(near(level.level_db, -20.0), "{level:?}");
        assert!(near(level.floor_db, -60.0), "{level:?}");
        assert_eq!(choose_channels(&[level]).read(), [0]);
    }

    /// A square wave of amplitude `a` throughout: a voice that never pauses, or steady noise.
    fn steady(a: f32, i: usize) -> f32 {
        if i.is_multiple_of(2) { a } else { -a }
    }

    #[test]
    fn digital_silence_is_silent() {
        let [level] = levels(&chunk(1, 1.0, |_, _| 0.0))[..] else {
            panic!("one channel")
        };
        assert!(level.is_silent(), "{level:?}");
        let choice = choose_channels(&[level, level]);
        assert_eq!(choice.channels[0].verdict, Verdict::Silent);
    }

    #[test]
    fn a_voice_that_never_pauses_beside_silent_inputs_is_read_alone() {
        // Its own floor is its level; the take's noise floor is the silent inputs'.
        let take = chunk(4, 2.0, |c, i| if c == 2 { steady(0.1, i) } else { 0.0 });
        let choice = choose_channels(&levels(&take));
        assert_eq!(choice.read(), [2]);
        assert_eq!(choice.floor_db, f64::NEG_INFINITY);
    }

    #[test]
    fn an_input_of_hiss_beside_a_voice_is_not_read() {
        // Both sound throughout: the hiss stands 6 dB over the take's floor, its own.
        let take = chunk(2, 2.0, |c, i| {
            if c == 0 {
                steady(if i < 1000 { 0.1 } else { 0.002 }, i)
            } else {
                steady(if i < 1000 { 0.002 } else { 0.001 }, i)
            }
        });
        let choice = choose_channels(&levels(&take));
        assert_eq!(choice.read(), [0]);
        assert_eq!(choice.channels[1].verdict, Verdict::Noise);
        assert!(near(choice.floor_db, -60.0), "{choice:?}");
    }

    #[test]
    fn the_voice_on_one_channel_of_four_is_read_and_the_silent_ones_are_not() {
        // The owner's take: the voice on channel 1, a faint hum on 2, nothing on 3 and 4.
        let take = chunk(4, 2.0, |c, i| match c {
            0 => half_sung(0.1, i),
            1 => half_sung(0.000_03, i),
            _ => 0.0,
        });
        let choice = choose_channels(&levels(&take));
        assert_eq!(choice.read(), [0]);
        let verdicts: Vec<Verdict> = choice.channels.iter().map(|c| c.verdict).collect();
        assert_eq!(verdicts[0], Verdict::Read);
        assert!(
            matches!(verdicts[1], Verdict::Quieter { under_db } if (under_db - 70.46).abs() < 0.2),
            "{verdicts:?}"
        );
        assert_eq!(verdicts[2..], [Verdict::Silent, Verdict::Silent]);
    }

    #[test]
    fn two_channels_of_one_source_are_both_read() {
        let take = chunk(2, 2.0, |c, i| half_sung(if c == 0 { 0.1 } else { 0.05 }, i));
        let choice = choose_channels(&levels(&take));
        assert_eq!(choice.read(), [0, 1]);
    }

    #[test]
    fn a_channel_just_inside_the_window_is_read_and_one_just_outside_is_not() {
        // 9 dB and 11 dB under the loudest.
        let quieter = |db: f64| 0.1 * 10f64.powf(-db / 20.0) as f32;
        let take = chunk(3, 2.0, |c, i| {
            half_sung([0.1, quieter(9.0), quieter(11.0)][c], i)
        });
        let choice = choose_channels(&levels(&take));
        assert_eq!(choice.read(), [0, 1]);
        assert!(matches!(
            choice.channels[2].verdict,
            Verdict::Quieter { .. }
        ));
    }

    #[test]
    fn when_no_channel_carries_sound_every_channel_is_read() {
        // Steady noise on every input, within a few dB of each other.
        let take = chunk(3, 2.0, |c, i| steady([0.01, 0.012, 0.008][c], i));
        let choice = choose_channels(&levels(&take));
        assert!(!choice.carries_sound());
        assert_eq!(choice.read(), [0, 1, 2]);
        assert_eq!(choice.channels[0].verdict, Verdict::Noise);
        // And when every input is digital silence.
        let silent = chunk(2, 1.0, |_, _| 0.0);
        assert_eq!(choose_channels(&levels(&silent)).read(), [0, 1]);
    }

    #[test]
    fn levels_do_not_depend_on_how_the_take_is_cut_into_chunks() {
        let whole = chunk(2, 2.0, |c, i| {
            half_sung(if c == 0 { 0.2 } else { 0.0 }, i) * (1.0 + (i % 7) as f32)
        });
        let mut cut = ChannelLevels::new();
        let width = 2;
        let mut start = 0;
        for frames in [1, 333, 49, 50, 51, 1000, 516] {
            let samples = whole.samples[start * width..(start + frames) * width].to_vec();
            cut.push(&Chunk {
                rate: 1000,
                channels: 2,
                start_frame: start as u64,
                samples,
            })
            .unwrap();
            start += frames;
        }
        assert_eq!(start, 2000);
        assert_eq!(cut.finish().unwrap(), levels(&whole));
    }

    #[test]
    fn a_ragged_chunk_and_a_change_of_channels_are_refused() {
        let mut levels = ChannelLevels::new();
        let ragged = Chunk {
            rate: 1000,
            channels: 2,
            start_frame: 0,
            samples: vec![0.0; 3],
        };
        assert!(levels.push(&ragged).is_err());
        levels.push(&chunk(2, 0.1, |_, _| 0.0)).unwrap();
        assert!(levels.push(&chunk(1, 0.1, |_, _| 0.0)).is_err());
    }

    #[test]
    fn no_chunk_has_no_levels() {
        assert_eq!(ChannelLevels::new().finish(), None);
    }
}

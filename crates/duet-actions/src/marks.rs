//! A take's marks, from the command line: `duet mark` points at a span of a take and says
//! something about it, `duet marks` reads a take's marks and their threads, `duet reply` answers
//! one, and `duet move` moves one's span. The names are working names, for the owner to confirm.
//!
//! The marks live in a `marks` 1.0 stream beside the take ([`duet_schemas::marks`]):
//! `takes/<take>/<take>.marks.duet.jsonl` in a project, `STEM.marks.duet.jsonl` outside one.
//!
//! - **A take is given as the capture commands take one:** in a project, by its name or by its
//!   file; outside one, by its file, whose stem (its name without its extension, or `-o STEM`)
//!   places the stream and the readings.
//! - **What a mark points at is named by digest.** The stream's head names the take's digest,
//!   and a mark about a reading (`--reading LABEL`, or the reading a `--note` is in) names that
//!   reading's digest: the FNV-1a of its `reading` as compact JSON, as a comp names a variant's.
//!   `duet marks` compares both with what the take and each reading are now, and says when one
//!   has changed since a mark was made. A mark or a move against a take that has changed since
//!   the stream was made is refused; a reply, which is about a mark already made, is not.
//! - **An append cannot lose a line.** Each one is a step under an exclusive lock on the stream's
//!   own file, as the journal's writer appends: cut a torn last line, write the head if the file
//!   is new, check the line against what the file holds, write it with one write, and
//!   `fdatasync`. Nothing already in the file is rewritten. In a project, a link anywhere between
//!   the root and the stream is refused, as the journal's writer refuses one.
//! - **Nothing is journalled, and nothing else is written.** A mark is talk about the material,
//!   not a document an action writes: no take, reading or note is read into or changed, and the
//!   journal records no `doc.written` for the stream (the ruling: marks are not journal events).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use clap::Args;
use duet_capture::{Analysis, Take, TakeDigest};
use duet_schemas::journal::{At, DocDigest, Id, Party};
use duet_schemas::marks::{
    Asks, Body, Mark, Marks, MarksHead, Move, NoteRef, ReadingRef, Record, Reply,
};
use duet_schemas::project::Name;
use duet_schemas::{Document, Project as ProjectDoc};
use schemars::JsonSchema;

use crate::io::tool;
use crate::take::{InProject, take_of};
use crate::{Context, PROJECT_FILE, actor, fresh_id};

/// A marks stream's name, after its take's stem.
const SUFFIX: &str = ".marks.duet.jsonl";

/// The shortest prefix of an id a command accepts in its place.
const MIN_PREFIX: usize = 4;

/// The take a marks command is given: its file or, in a project, its name.
#[derive(Debug, Args, JsonSchema)]
pub struct TakeArg {
    /// The take: its recording or, in a project, a take's name.
    take: PathBuf,
    /// The stem the take was captured to (`duet capture melody -o`), outside a project: the
    /// stream is STEM.marks.duet.jsonl, and its readings STEM.capture.duet and
    /// STEM.LABEL.capture.duet. Without it, the take's name without its extension.
    #[arg(short, long, value_name = "STEM")]
    output: Option<PathBuf>,
}

/// What `duet mark` is given.
#[derive(Debug, Args, JsonSchema)]
pub struct MarkInput {
    #[command(flatten)]
    take: TakeArg,
    /// Where the span starts, in seconds from the start of the take.
    from: f64,
    /// Where it ends, in seconds from the start of the take.
    to: f64,
    /// What is said about it.
    said: Option<String>,
    /// The reading the mark is about, by its label: in a project, the take's
    /// takes/TAKE/TAKE.LABEL.capture.duet; outside one, STEM.LABEL.capture.duet, or
    /// STEM.capture.duet when LABEL is its reader. Its digest is stored with the mark.
    #[arg(long, value_name = "LABEL")]
    reading: Option<String>,
    /// The note the mark is about, in the comp's grammar: the reading's label, a frame in the
    /// note's held part, and the MIDI key the reading gave it, such as hmm:328876:54. The mark is
    /// about that reading too.
    #[arg(long, value_name = "VARIANT:FRAME:KEY")]
    note: Option<String>,
    /// The mark asks for an answer. --to, --option and --clip ask too.
    #[arg(long)]
    ask: bool,
    /// Whom it asks: owner or claude.
    #[arg(long = "to", value_name = "PARTY")]
    ask_to: Option<String>,
    /// An answer it offers. Given again for each.
    #[arg(long = "option", value_name = "TEXT")]
    options: Vec<String>,
    /// Something to hear before answering. Given again for each.
    #[arg(long = "clip", value_name = "REF")]
    clips: Vec<String>,
}

/// What `duet marks` is given.
#[derive(Debug, Args, JsonSchema)]
pub struct ListInput {
    #[command(flatten)]
    take: TakeArg,
}

/// What `duet reply` is given.
#[derive(Debug, Args, JsonSchema)]
pub struct ReplyInput {
    #[command(flatten)]
    take: TakeArg,
    /// The mark it answers: its id, or enough of the id's start to name one mark.
    mark: String,
    /// What is said.
    said: String,
}

/// What `duet move` is given.
#[derive(Debug, Args, JsonSchema)]
pub struct MoveInput {
    #[command(flatten)]
    take: TakeArg,
    /// The mark whose span moves: its id, or enough of the id's start to name one mark.
    mark: String,
    /// Where the span starts now, in seconds from the start of the take.
    from: f64,
    /// Where it ends now.
    to: f64,
    /// Why, if it says.
    said: Option<String>,
}

/// The take a command runs on, and where its marks and readings are.
struct Target {
    /// The take's name: its name in the project, or its file's name.
    name: String,
    digest: TakeDigest,
    /// Its length, in seconds.
    secs: f64,
    /// Its marks stream.
    stream: PathBuf,
    readings: Readings,
}

impl Readings {
    /// The project's root, for a project's take.
    fn root(&self) -> Option<&Path> {
        match self {
            Self::Project(take) => Some(&take.root),
            Self::Stem(_) => None,
        }
    }
}

/// Where a take's readings are found by their labels.
enum Readings {
    /// A project's take: `takes/<take>/<take>.<label>.capture.duet`.
    Project(InProject),
    /// A stem outside a project: `STEM.<label>.capture.duet`, or `STEM.capture.duet` when its
    /// reader is the label.
    Stem(PathBuf),
}

fn with_suffix(stem: &Path, suffix: &str) -> PathBuf {
    let mut path = stem.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

fn secs_of(take: &Take) -> f64 {
    take.frames as f64 / f64::from(take.rate)
}

/// The take `arg` names, read in the project the command runs in, if any. A project's take named
/// by its name is not decoded: its digest and length are the project's. A file is decoded once,
/// for its digest.
fn target(ctx: &Context, arg: &TakeArg) -> Result<Target> {
    let given = &arg.take;
    if let (Some(project), None) = (ctx.project(), &arg.output) {
        let path = project.root.join(PROJECT_FILE);
        let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let doc =
            Document::<ProjectDoc>::read(&text).with_context(|| path.display().to_string())?;
        let in_project = |name: &Name| InProject {
            root: project.root.clone(),
            name: name.clone(),
        };
        let of = |take: &InProject, of: &Take| Target {
            name: take.name.to_string(),
            digest: of.digest,
            secs: secs_of(of),
            stream: take.dir().join(format!("{}{SUFFIX}", take.name)),
            readings: Readings::Project(take.clone()),
        };
        if let Some(name) = given.to_str().and_then(|s| s.parse::<Name>().ok())
            && let Some(entry) = doc.body.take(&name)
        {
            return Ok(of(&in_project(&entry.name), &entry.take));
        }
        if !given.is_file() {
            let names: Vec<&str> = doc.body.takes.iter().map(|t| t.name.as_str()).collect();
            bail!(
                "{} is no take of this project and no file: {}",
                given.display(),
                if names.is_empty() {
                    "the project has no takes yet; `duet take add <file>` adds one".to_owned()
                } else {
                    format!("its takes are {}", names.join(", "))
                }
            );
        }
        let take = take_of(given)?;
        if let Some(entry) = doc.body.takes.iter().find(|t| t.take.digest == take.digest) {
            return Ok(of(&in_project(&entry.name), &entry.take));
        }
        return Ok(bare(given, None, &take));
    }
    if !given.is_file() {
        bail!("{}: no such file", given.display());
    }
    let take = take_of(given)?;
    Ok(bare(given, arg.output.as_deref(), &take))
}

/// A take outside a project, or not one of its takes: its stream is beside its stem.
fn bare(file: &Path, stem: Option<&Path>, take: &Take) -> Target {
    let stem = stem.map_or_else(|| file.with_extension(""), Path::to_path_buf);
    Target {
        name: file.file_name().map_or_else(
            || file.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
        digest: take.digest,
        secs: secs_of(take),
        stream: with_suffix(&stem, SUFFIX),
        readings: Readings::Stem(stem),
    }
}

/// A reading's label: letters, digits, `-` and `_`, as a reader's name is.
fn label(text: &str, what: &str) -> Result<String> {
    if text.is_empty()
        || !text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("{what} {text:?}: a reading's label is letters, digits, - and _ only, such as hmm");
    }
    Ok(text.to_owned())
}

/// An analysis document's reader, as its reading names it.
fn reader_of(analysis: &Analysis) -> Option<String> {
    analysis
        .reading
        .as_ref()?
        .reader
        .and_then(|r| serde_json::to_value(r.name).ok())
        .and_then(|v| v.as_str().map(str::to_owned))
}

fn read_analysis(path: &Path) -> Result<Analysis> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    Ok(Document::<Analysis>::read(&text)
        .with_context(|| path.display().to_string())?
        .body)
}

impl Target {
    /// Where the reading `label` is, whether or not it is there.
    fn reading_path(&self, label: &str) -> PathBuf {
        match &self.readings {
            Readings::Project(take) => with_suffix(&take.stem(label), ".capture.duet"),
            Readings::Stem(stem) => {
                let labelled =
                    with_suffix(&with_suffix(stem, &format!(".{label}")), ".capture.duet");
                let own = with_suffix(stem, ".capture.duet");
                let own_is = || {
                    read_analysis(&own)
                        .ok()
                        .and_then(|a| reader_of(&a))
                        .is_some_and(|reader| reader == label)
                };
                if !labelled.exists() && own.exists() && own_is() {
                    own
                } else {
                    labelled
                }
            }
        }
    }

    /// The reading `label` as it is now: its path and its digest. Refused when it is missing,
    /// holds no reading, or is of another take.
    fn reading(&self, label: &str) -> Result<(PathBuf, DocDigest)> {
        let path = self.reading_path(label);
        if !path.exists() {
            bail!(
                "the take {} has no reading {label}: {} does not exist",
                self.name,
                path.display()
            );
        }
        let analysis = read_analysis(&path)?;
        let digest = reading_digest(&analysis, &path)?;
        if let Some(take) = &analysis.take
            && take.digest != self.digest
        {
            bail!(
                "{} is a reading of another take: it was read from {}, and the take {} is {}",
                path.display(),
                take.digest,
                self.name,
                self.digest
            );
        }
        Ok((path, digest))
    }

    /// Refuses a span that does not lie in the take.
    fn check_span(&self, from: f64, to: f64) -> Result<()> {
        if !from.is_finite() || !to.is_finite() || from < 0.0 {
            bail!("a span starts at 0 s or later, in seconds: {from} to {to} is not one");
        }
        if to <= from {
            bail!("a span ends after it starts: {from} s to {to} s does not");
        }
        if to > self.secs + 1e-9 {
            bail!(
                "{from} s to {to} s ends past the take {}, which is {:.3} s long",
                self.name,
                self.secs
            );
        }
        Ok(())
    }
}

/// A reading's digest: the FNV-1a of its `reading` as compact JSON, as a comp names a variant's.
fn reading_digest(analysis: &Analysis, path: &Path) -> Result<DocDigest> {
    let reading = analysis.reading.as_ref().with_context(|| {
        format!(
            "{} holds no reading: it is a rhythm take's, or was written before capture-analysis 1.1",
            path.display()
        )
    })?;
    Ok(DocDigest::of(&serde_json::to_vec(reading)?))
}

fn now() -> At {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    At::from_unix_ms(ms)
}

fn who() -> String {
    actor("cli").who
}

/// Writes `bytes` with one `write(2)`, the rest at once if a short write left any.
fn write_line(file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
    let n = file.write(bytes)?;
    if n < bytes.len() {
        file.write_all(&bytes[n..])?;
    }
    Ok(())
}

/// Cuts a last line with no newline, a write that never finished, back to just past the last
/// newline. Returns what was cut.
fn cut_torn_tail(file: &mut File) -> std::io::Result<Option<String>> {
    let mut text = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.read_to_end(&mut text)?;
    if text.is_empty() || text.ends_with(b"\n") {
        return Ok(None);
    }
    let keep = text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let dropped = String::from_utf8_lossy(&text[keep..]).into_owned();
    file.set_len(keep as u64)?;
    file.sync_data()?;
    Ok(Some(dropped))
}

/// Appends the record `make` gives, as one step under an exclusive lock on the stream: the lock,
/// a torn last line cut, the head written if the stream is new, `make` given what the stream
/// holds to check against, the line written with one write, and `fdatasync`.
fn append(
    target: &Target,
    create: bool,
    make: impl FnOnce(Option<&Marks>) -> Result<Record>,
) -> Result<Record> {
    let path = &target.stream;
    let io = || path.display().to_string();
    no_link(target.readings.root(), path)?;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    }
    if !create && !path.exists() {
        bail!(
            "the take {} has no marks: {} does not exist",
            target.name,
            path.display()
        );
    }
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(create)
        .open(path)
        .with_context(io)?;
    file.lock().with_context(io)?;
    if let Some(dropped) = cut_torn_tail(&mut file).with_context(io)? {
        eprintln!(
            "{}: cut a last line that was never finished: {dropped}",
            path.display()
        );
    }
    let mut text = String::new();
    file.seek(SeekFrom::Start(0))
        .and_then(|_| file.read_to_string(&mut text))
        .with_context(io)?;
    let existing = if text.is_empty() {
        None
    } else {
        Some(Marks::read(&text).with_context(io)?)
    };
    let record = make(existing.as_ref())?;
    let mut bytes = String::new();
    if existing.is_none() {
        bytes.push_str(&Marks::head_line(
            &tool(),
            &MarksHead::new(target.name.clone(), target.digest),
        )?);
    }
    bytes.push_str(&record.line()?);
    write_line(&mut file, bytes.as_bytes()).with_context(io)?;
    file.sync_data().with_context(io)?;
    if existing.is_none()
        && let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
    {
        File::open(dir)
            .and_then(|d| d.sync_all())
            .with_context(|| dir.display().to_string())?;
    }
    Ok(record)
}

/// Refuses `path` when it is a symbolic link, or, in a project, when any directory between the
/// project's root and it is one, as the journal's writer refuses: a stream a project holds, or a
/// link committed in its place, never leads a write out of the project. What does not exist yet
/// is made by the append.
fn no_link(root: Option<&Path>, path: &Path) -> Result<()> {
    let link = |here: &Path| -> Result<bool> {
        match fs::symlink_metadata(here) {
            Ok(meta) => Ok(meta.file_type().is_symlink()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e).with_context(|| here.display().to_string()),
        }
    };
    let refuse = |here: &Path| {
        anyhow::anyhow!(
            "{} is a symbolic link: a marks stream is never written through a link",
            here.display()
        )
    };
    if let Some(rest) = root.and_then(|root| path.strip_prefix(root).ok().map(|rest| (root, rest)))
    {
        let (root, rest) = rest;
        let mut here = root.to_path_buf();
        for part in rest.components() {
            here.push(part);
            if link(&here)? {
                return Err(refuse(&here));
            }
        }
    } else if link(path)? {
        return Err(refuse(path));
    }
    Ok(())
}

/// Refuses a new anchor on a stream made against another take.
fn same_take(target: &Target, marks: Option<&Marks>, what: &str) -> Result<()> {
    if let Some(marks) = marks
        && marks.head.digest != target.digest
    {
        bail!(
            "{} was made against the take {}, and the take {} is {} now: {what} is refused, since \
             its span would be read against another take; move the stream aside to start one for \
             the take as it is",
            target.stream.display(),
            marks.head.digest,
            target.name,
            target.digest
        );
    }
    Ok(())
}

/// The mark `given` names in `marks`: its id, or a start of one that names one mark.
fn find_mark(target: &Target, marks: Option<&Marks>, given: &str) -> Result<Id> {
    let Some(marks) = marks else {
        bail!(
            "the take {} has no marks: {} does not exist",
            target.name,
            target.stream.display()
        );
    };
    let ids: Vec<&Id> = marks.marks().map(|m| &m.id).collect();
    if let Some(id) = ids.iter().find(|id| id.as_str() == given) {
        return Ok((*id).clone());
    }
    let found: Vec<&&Id> = if given.len() >= MIN_PREFIX {
        ids.iter()
            .filter(|id| id.as_str().starts_with(given))
            .collect()
    } else {
        Vec::new()
    };
    match found.as_slice() {
        [one] => Ok((**one).clone()),
        [] => bail!(
            "{given} names no mark of the take {}: give a mark's id, or at least its first \
             {MIN_PREFIX} characters; `duet marks {}` lists them",
            target.name,
            target.name
        ),
        many => bail!(
            "{given} names {} marks of the take {}: {}; give more of the id",
            many.len(),
            target.name,
            many.iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `--note VARIANT:FRAME:KEY`.
fn note_of(text: &str) -> Result<NoteRef> {
    let bad = || {
        anyhow::anyhow!(
            "--note {text}: a note is VARIANT:FRAME:KEY, the reading's label, a frame in the note's \
             held part and the MIDI key the reading gave it, such as hmm:328876:54"
        )
    };
    let mut parts = text.split(':');
    let (Some(variant), Some(frame), Some(key), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let variant = label(variant, "--note")?;
    let frame: u64 = frame.parse().map_err(|_| bad())?;
    let key: u8 = key.parse().ok().filter(|k| *k <= 127).ok_or_else(bad)?;
    Ok(NoteRef::new(variant, frame, key))
}

fn party(text: &str) -> Result<Party> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| anyhow::anyhow!("--to {text}: a mark asks the owner or claude"))
}

/// `duet mark`: a new mark, appended. Its id is printed.
///
/// # Errors
///
/// When the take is not found, the span is not in it, a reading named is missing or of another
/// take, the stream was made against another take, or the stream cannot be appended to.
pub fn mark(ctx: &Context, input: MarkInput) -> Result<()> {
    let target = target(ctx, &input.take)?;
    target.check_span(input.from, input.to)?;
    let note = input.note.as_deref().map(note_of).transpose()?;
    let label = match (&input.reading, &note) {
        (Some(reading), Some(note)) if *reading != note.variant => bail!(
            "--reading {reading} and --note {}: a mark about a note is about the reading it is in",
            note.variant
        ),
        (Some(reading), _) => Some(label(reading, "--reading")?),
        (None, Some(note)) => Some(note.variant.clone()),
        (None, None) => None,
    };
    let reading = label
        .map(|label| {
            target
                .reading(&label)
                .map(|(_, digest)| ReadingRef::new(label, digest))
        })
        .transpose()?;
    let asks = if input.ask
        || input.ask_to.is_some()
        || !input.options.is_empty()
        || !input.clips.is_empty()
    {
        let mut asks = Asks::default();
        asks.to = input.ask_to.as_deref().map(party).transpose()?;
        asks.options = input.options;
        asks.clips = input.clips;
        Some(asks)
    } else {
        None
    };
    let record = append(&target, true, |marks| {
        same_take(&target, marks, "a new mark")?;
        let mut mark = Mark::new(fresh_id()?, now(), who(), input.from, input.to);
        mark.reading = reading;
        mark.note = note;
        mark.said = input.said;
        mark.asks = asks;
        Ok(mark.into())
    })?;
    println!("{}", record.id());
    eprintln!(
        "marked {} s to {} s of the take {} in {}",
        input.from,
        input.to,
        target.name,
        target.stream.display()
    );
    Ok(())
}

/// `duet reply`: an answer to a mark, appended. Its id is printed.
///
/// # Errors
///
/// When the take is not found, the mark is not named, or the stream cannot be appended to.
pub fn reply(ctx: &Context, input: ReplyInput) -> Result<()> {
    let target = target(ctx, &input.take)?;
    let record = append(&target, false, |marks| {
        let mark = find_mark(&target, marks, &input.mark)?;
        if let Some(marks) = marks
            && marks.head.digest != target.digest
        {
            eprintln!(
                "the take {} has changed since its marks were made: they were made against {}, \
                 and it is {} now",
                target.name, marks.head.digest, target.digest
            );
        }
        Ok(Reply::new(fresh_id()?, now(), who(), mark, input.said).into())
    })?;
    println!("{}", record.id());
    eprintln!(
        "replied to {} in {}",
        record.mark(),
        target.stream.display()
    );
    Ok(())
}

/// `duet move`: a mark's span moved, appended. The span it replaces stays in the stream. Its id
/// is printed.
///
/// # Errors
///
/// When the take is not found, the span is not in it, the mark is not named, the stream was made
/// against another take, or the stream cannot be appended to.
pub fn move_mark(ctx: &Context, input: MoveInput) -> Result<()> {
    let target = target(ctx, &input.take)?;
    target.check_span(input.from, input.to)?;
    let record = append(&target, false, |marks| {
        let mark = find_mark(&target, marks, &input.mark)?;
        same_take(&target, marks, "a move")?;
        let mut moved = Move::new(fresh_id()?, now(), who(), mark, input.from, input.to);
        moved.said = input.said;
        Ok(moved.into())
    })?;
    println!("{}", record.id());
    eprintln!(
        "moved {} to {} s to {} s in {}",
        record.mark(),
        input.from,
        input.to,
        target.stream.display()
    );
    Ok(())
}

/// One mark and what follows it in the stream, in file order.
struct Thread<'a> {
    mark: &'a Mark,
    after: Vec<&'a Record>,
}

/// `duet marks`: every mark of the take, each with its thread in order, and what has changed
/// since each was made.
///
/// # Errors
///
/// When the take is not found or the stream does not read.
pub fn list(ctx: &Context, input: ListInput) -> Result<()> {
    let target = target(ctx, &input.take)?;
    print!("{}", listing(&target)?);
    Ok(())
}

fn span(from: f64, to: f64) -> String {
    format!("{from} s to {to} s")
}

/// What `duet marks` prints.
fn listing(target: &Target) -> Result<String> {
    use std::fmt::Write as _;
    let path = &target.stream;
    let mut out = String::new();
    if !path.exists() {
        writeln!(
            out,
            "the take {} ({}) has no marks: {} does not exist",
            target.name,
            target.digest,
            path.display()
        )?;
        return Ok(out);
    }
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    if text.is_empty() {
        // A first append that never wrote its head: the stream holds nothing yet.
        writeln!(
            out,
            "the take {} ({}) has no marks: {} is empty",
            target.name,
            target.digest,
            path.display()
        )?;
        return Ok(out);
    }
    let marks = Marks::read(&text).with_context(|| path.display().to_string())?;
    let mut threads: Vec<Thread<'_>> = Vec::new();
    let mut notes = Vec::new();
    for (n, line) in marks.lines.iter().enumerate() {
        match &line.body {
            Body::Read(Record::Mark(mark)) => threads.push(Thread {
                mark,
                after: Vec::new(),
            }),
            Body::Read(record) => {
                match threads.iter_mut().find(|t| t.mark.id == *record.mark()) {
                    Some(thread) => thread.after.push(record),
                    None => notes.push(format!(
                        "line {}: a {} of {}, a mark this stream does not hold before it",
                        n + 2,
                        record.kind(),
                        record.mark()
                    )),
                }
            }
            Body::Skipped(kind) => notes.push(format!(
                "line {}: a line of kind {kind:?}, which this duet does not know: kept, and not read",
                n + 2
            )),
            _ => {}
        }
    }
    writeln!(
        out,
        "the take {} ({}): {} {}, in {}",
        target.name,
        target.digest,
        threads.len(),
        if threads.len() == 1 { "mark" } else { "marks" },
        path.display()
    )?;
    if marks.head.digest != target.digest {
        writeln!(
            out,
            "the take has changed since these marks were made: they were made against {}, and it \
             is {} now",
            marks.head.digest, target.digest
        )?;
    }
    if let Some(torn) = &marks.torn {
        writeln!(
            out,
            "the last line is a write that never finished, kept apart and not read: {torn}"
        )?;
    }
    let mut now: Vec<(String, std::result::Result<DocDigest, String>)> = Vec::new();
    for thread in &threads {
        let mark = thread.mark;
        writeln!(out)?;
        writeln!(out, "mark {}, by {} at {}", mark.id, mark.by, mark.at)?;
        let mut about = span(mark.from, mark.to);
        if let Some(reading) = &mark.reading {
            write!(about, ", about the reading {}", reading.label)?;
        }
        if let Some(note) = &mark.note {
            write!(
                about,
                ", the note at frame {} on key {} of {}",
                note.at, note.key, note.variant
            )?;
        }
        writeln!(out, "  {about}")?;
        if let Some(said) = &mark.said {
            writeln!(out, "  said: {said}")?;
        }
        if let Some(asks) = &mark.asks {
            let mut ask = String::from("  asks");
            if let Some(to) = asks.to {
                let to = serde_json::to_value(to)?;
                write!(ask, " {}", to.as_str().unwrap_or_default())?;
            }
            if !asks.options.is_empty() {
                write!(ask, ", offering: {}", asks.options.join(" | "))?;
            }
            if !asks.clips.is_empty() {
                write!(ask, "; hear first: {}", asks.clips.join(", "))?;
            }
            writeln!(out, "{ask}")?;
        }
        if let Some(reading) = &mark.reading {
            let known = now.iter().position(|(label, _)| *label == reading.label);
            let index = known.unwrap_or_else(|| {
                let found = target
                    .reading(&reading.label)
                    .map(|(_, d)| d)
                    .map_err(|e| format!("{e:#}"));
                now.push((reading.label.clone(), found));
                now.len() - 1
            });
            match &now[index].1 {
                Ok(digest) if *digest == reading.digest => {}
                Ok(digest) => writeln!(
                    out,
                    "  the reading {} has changed since this mark was made: it was made against {}, \
                     and {} reads {} now",
                    reading.label, reading.digest, reading.label, digest
                )?,
                Err(why) => writeln!(
                    out,
                    "  whether the reading {} has changed cannot be told: {why}",
                    reading.label
                )?,
            }
        }
        let mut current = (mark.from, mark.to);
        for record in &thread.after {
            match record {
                Record::Reply(reply) => {
                    writeln!(
                        out,
                        "  reply by {} at {}: {}",
                        reply.by, reply.at, reply.said
                    )?;
                }
                Record::Move(moved) => {
                    let mut line = format!(
                        "  moved by {} at {}: from {} to {}",
                        moved.by,
                        moved.at,
                        span(current.0, current.1),
                        span(moved.from, moved.to)
                    );
                    if let Some(said) = &moved.said {
                        write!(line, ": {said}")?;
                    }
                    writeln!(out, "{line}")?;
                    current = (moved.from, moved.to);
                }
                _ => {}
            }
        }
        if current != (mark.from, mark.to) {
            writeln!(out, "  now {}", span(current.0, current.1))?;
        }
    }
    if !notes.is_empty() {
        writeln!(out)?;
        for note in notes {
            writeln!(out, "{note}")?;
        }
    }
    Ok(out)
}

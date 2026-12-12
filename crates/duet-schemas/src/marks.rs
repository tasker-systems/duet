//! A take's marks: `marks` 1.0, a `.duet.jsonl` stream beside its take, where the owner and Claude
//! point at a span of it and talk about it (the ruling of 2026-11-29: a mark is a line in a marks
//! stream beside its take, anchored to the take's and the reading's digests).
//!
//! - **Where it lives:** `takes/<take>/<take>.marks.duet.jsonl` in a project, and
//!   `STEM.marks.duet.jsonl` beside a take outside one.
//! - **The head names the take** ([`MarksHead`]): its name and its digest, the SHA-256 of its
//!   decoded samples, so a stream read alone says which take it is about, and a reader can tell
//!   when the take is no longer the one the marks were made against.
//! - **Every later line is one record** ([`Record`]), named by its `kind`: a [`Mark`] points at a
//!   span, a [`Reply`] answers one, and a [`Move`] moves one's span. Each has an `id`, when it was
//!   written (`at`) and who wrote it (`by`). A reply and a move name their mark by its id.
//! - **Nothing is rewritten.** A stream is appended to, one line at a time, so a move keeps the
//!   span it replaced: the mark's own, or the move before it.
//!
//! # A line of a kind this build does not know is kept
//!
//! As the journal keeps an event it does not know ([`crate::journal`]), a reader keeps a line
//! whose `kind` it does not know verbatim, and says so ([`Body::Skipped`]): a later duet may append
//! a kind this one does not read to a stream this one made, and an append-only stream is never
//! written back, so keeping it loses nothing. A newer minor of `marks` itself, in the head, is
//! refused, as for every kind, and so is a field a known kind does not have, by name.
//!
//! # A torn last line
//!
//! A last line with no newline is a write that never finished. [`Marks::read`] keeps it apart
//! ([`Marks::torn`]) and reads everything before it; the next writer cuts it.
//!
//! # What a mark is not
//!
//! A mark is talk about the material, never a change to it. Nothing reads a mark into a take, a
//! reading or the notes: a choice that changes what is played is a comp's.

use duet_dsp::TakeDigest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::journal::{At, DocDigest, Id, Party};
use crate::{Error, From, Kind, Result, Stream, StreamKind, Tool, Version};

/// `marks` 1.0's first line holds the head: the take the marks are about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MarksHead {
    /// The take's name: its name in the project, or its file's name outside one.
    pub take: String,
    /// The take's digest when the stream was made: the SHA-256 of its decoded samples.
    pub digest: TakeDigest,
}

impl MarksHead {
    #[must_use]
    pub fn new(take: impl Into<String>, digest: TakeDigest) -> Self {
        Self {
            take: take.into(),
            digest,
        }
    }
}

/// `marks` 1.0: a take's marks. The head on the first line, then one [`Record`] per line.
impl Kind for MarksHead {
    const NAME: &'static str = "marks";
    const VERSION: Version = Version::new(1, 0);
}

impl StreamKind for MarksHead {
    type Record = Record;
}

/// The reading a mark is about: its label, and its digest when the mark was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ReadingRef {
    /// The reading's label: its reader, as a take's readings are named
    /// (`takes/<take>/<take>.<label>.capture.duet`).
    pub label: String,
    /// The 64-bit FNV-1a of the reading (the analysis's `reading`) as compact JSON, as a comp's
    /// variant names the reading it was made against.
    pub digest: DocDigest,
}

impl ReadingRef {
    #[must_use]
    pub fn new(label: impl Into<String>, digest: DocDigest) -> Self {
        Self {
            label: label.into(),
            digest,
        }
    }
}

/// A note a mark is about, in the comp's note grammar (the variants-and-comps design, question 4):
/// the reading it is in, a frame in its held part, and the key the reading gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct NoteRef {
    /// The reading's label.
    pub variant: String,
    /// A frame in the note's held part, in the analysis's frames.
    pub at: u64,
    /// The MIDI key the reading gave the note: the key as heard.
    #[schemars(range(max = 127))]
    pub key: u8,
}

impl NoteRef {
    #[must_use]
    pub fn new(variant: impl Into<String>, at: u64, key: u8) -> Self {
        Self {
            variant: variant.into(),
            at,
            key,
        }
    }
}

/// What a mark that wants an answer asks: whom, which answers it offers, and what to hear first.
/// Whether it is answered is read from its thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Asks {
    /// Whom it asks, if one party.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Party>,
    /// The answers it offers, if any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// What to hear before answering, if anything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<String>,
}

/// A span of the take, pointed at, and what is said about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Mark {
    /// The mark's own id: what a reply or a move names.
    pub id: Id,
    /// When it was written.
    pub at: At,
    /// Who wrote it: `owner`, `claude`, `duet`, or what `DUET_ACTOR` names.
    pub by: String,
    /// Where the span starts, in seconds from the start of the take.
    #[schemars(range(min = 0.0))]
    pub from: f64,
    /// Where it ends, in seconds from the start of the take: after `from`.
    pub to: f64,
    /// The reading it is about, if it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<ReadingRef>,
    /// The note it is about, if it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<NoteRef>,
    /// What is said about the span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// What it asks, when it wants an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks: Option<Asks>,
}

impl Mark {
    /// A mark of `from`..`to` seconds, about no reading or note, saying nothing yet.
    #[must_use]
    pub fn new(id: Id, at: At, by: impl Into<String>, from: f64, to: f64) -> Self {
        Self {
            id,
            at,
            by: by.into(),
            from,
            to,
            reading: None,
            note: None,
            said: None,
            asks: None,
        }
    }
}

/// An answer to a mark, or to its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Reply {
    pub id: Id,
    pub at: At,
    pub by: String,
    /// The mark it answers.
    pub mark: Id,
    /// What is said.
    pub said: String,
}

impl Reply {
    #[must_use]
    pub fn new(id: Id, at: At, by: impl Into<String>, mark: Id, said: impl Into<String>) -> Self {
        Self {
            id,
            at,
            by: by.into(),
            mark,
            said: said.into(),
        }
    }
}

/// A mark's span moved. The span it replaced stays in the stream: the mark's own, or the move
/// before this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Move {
    pub id: Id,
    pub at: At,
    pub by: String,
    /// The mark whose span it moves.
    pub mark: Id,
    /// Where the span starts now, in seconds from the start of the take.
    #[schemars(range(min = 0.0))]
    pub from: f64,
    /// Where it ends now: after `from`.
    pub to: f64,
    /// Why, if it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

impl Move {
    #[must_use]
    pub fn new(id: Id, at: At, by: impl Into<String>, mark: Id, from: f64, to: f64) -> Self {
        Self {
            id,
            at,
            by: by.into(),
            mark,
            from,
            to,
            said: None,
        }
    }
}

/// One line after the head, named by its `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[non_exhaustive]
pub enum Record {
    Mark(Mark),
    Reply(Reply),
    Move(Move),
}

impl Record {
    /// The kind's name, as `kind` gives it.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Mark(_) => "mark",
            Self::Reply(_) => "reply",
            Self::Move(_) => "move",
        }
    }

    /// The record's own id.
    #[must_use]
    pub const fn id(&self) -> &Id {
        match self {
            Self::Mark(m) => &m.id,
            Self::Reply(r) => &r.id,
            Self::Move(m) => &m.id,
        }
    }

    /// The mark it belongs to: a mark's own id, or the one a reply or a move names.
    #[must_use]
    pub const fn mark(&self) -> &Id {
        match self {
            Self::Mark(m) => &m.id,
            Self::Reply(r) => &r.mark,
            Self::Move(m) => &m.mark,
        }
    }

    /// The record as one line of compact JSON with its newline: `kind` first, then its fields in
    /// the order its type gives them.
    ///
    /// # Errors
    ///
    /// When it does not serialize.
    pub fn line(&self) -> Result<String> {
        Stream::<MarksHead>::record_line(self)
    }
}

impl std::convert::From<Mark> for Record {
    fn from(mark: Mark) -> Self {
        Self::Mark(mark)
    }
}

impl std::convert::From<Reply> for Record {
    fn from(reply: Reply) -> Self {
        Self::Reply(reply)
    }
}

impl std::convert::From<Move> for Record {
    fn from(moved: Move) -> Self {
        Self::Move(moved)
    }
}

/// A line's body: read as its kind, or kept unread and stated.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Body {
    Read(Record),
    /// A kind this build does not know, named: kept verbatim in [`Line::text`].
    Skipped(String),
}

/// One line after the head, as read: its exact text and its body.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Line {
    /// The line as it is in the file, without its newline.
    pub text: String,
    pub body: Body,
}

impl Line {
    /// The record, when this build read it.
    #[must_use]
    pub const fn read(&self) -> Option<&Record> {
        match &self.body {
            Body::Read(record) => Some(record),
            Body::Skipped(_) => None,
        }
    }

    /// The line as this build writes it: re-written from the record when it was read, or its text
    /// verbatim when it was skipped. With its newline.
    ///
    /// # Errors
    ///
    /// When the record does not serialize.
    pub fn write(&self) -> Result<String> {
        match &self.body {
            Body::Read(record) => record.line(),
            Body::Skipped(_) => Ok(format!("{}\n", self.text)),
        }
    }
}

/// Reads one line after the head (without its newline): a known kind by its type, which refuses
/// a field it does not have by name, and any other kind kept as it is.
///
/// # Errors
///
/// [`Error::Json`] when the line is not a JSON object with a string `kind`, and [`Error::Body`]
/// when a known kind does not read.
pub fn read_line(text: &str) -> Result<Line> {
    let value: Value = serde_json::from_str(text).map_err(Error::Json)?;
    let Some(kind) = value.get("kind").and_then(Value::as_str) else {
        return Err(Error::Json(serde::de::Error::custom(
            "a line of a marks stream is a JSON object with a string `kind`",
        )));
    };
    let body = if matches!(kind, "mark" | "reply" | "move") {
        Body::Read(serde_json::from_value(value).map_err(|source| Error::Body {
            kind: MarksHead::NAME,
            version: MarksHead::VERSION,
            part: "a record",
            source,
        })?)
    } else {
        Body::Skipped(kind.to_owned())
    };
    Ok(Line {
        text: text.to_owned(),
        body,
    })
}

/// A whole marks stream as read: its head, and every whole line in file order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Marks {
    /// What wrote the head.
    pub tool: Tool,
    pub from: Option<From>,
    pub statements: Vec<String>,
    pub head: MarksHead,
    /// Every whole line after the head, in file order.
    pub lines: Vec<Line>,
    /// A last line with no newline: a write that never finished. Not a line.
    pub torn: Option<String>,
}

impl Marks {
    /// A stream of `head`, written by `tool`, with no lines.
    #[must_use]
    pub const fn new(tool: Tool, head: MarksHead) -> Self {
        Self {
            tool,
            from: None,
            statements: Vec::new(),
            head,
            lines: Vec::new(),
            torn: None,
        }
    }

    /// The first line of a stream of `head`, written by `tool`, with its newline.
    ///
    /// # Errors
    ///
    /// When the head does not serialize.
    pub fn head_line(tool: &Tool, head: &MarksHead) -> Result<String> {
        Stream::new(tool.clone(), head.clone()).head_line()
    }

    /// Reads a stream: the head by the version policy, and each whole line after it by
    /// [`read_line`]. A last line with no newline is kept apart in [`Marks::torn`].
    ///
    /// # Errors
    ///
    /// [`Error::EmptyStream`] when there is no whole first line, and [`Error::Line`] naming the
    /// 1-based line and why it was refused.
    pub fn read(text: &str) -> Result<Self> {
        let (whole, torn) = match text.rfind('\n') {
            Some(i) if i + 1 < text.len() => (&text[..=i], Some(text[i + 1..].to_owned())),
            Some(_) => (text, None),
            None if text.is_empty() => (text, None),
            None => ("", Some(text.to_owned())),
        };
        let mut lines = whole.split_terminator('\n');
        let first = lines.next().ok_or(Error::EmptyStream)?;
        let head = Stream::<MarksHead>::read(first)?;
        let lines = lines
            .enumerate()
            .map(|(n, line)| {
                read_line(line).map_err(|source| Error::Line {
                    line: n + 2,
                    source: Box::new(source),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            tool: head.tool,
            from: head.from,
            statements: head.statements,
            head: head.head,
            lines,
            torn,
        })
    }

    /// Writes the stream: the head line, then each line as [`Line::write`] writes it. A torn last
    /// line is not written: it was never a line.
    ///
    /// # Errors
    ///
    /// When the head or a record does not serialize.
    pub fn write(&self) -> Result<String> {
        let mut stream = Stream::new(self.tool.clone(), self.head.clone());
        stream.from.clone_from(&self.from);
        stream.statements.clone_from(&self.statements);
        let mut text = stream.head_line()?;
        for line in &self.lines {
            text.push_str(&line.write()?);
        }
        Ok(text)
    }

    /// Every record read, in file order.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.lines.iter().filter_map(Line::read)
    }

    /// Every mark, in file order.
    pub fn marks(&self) -> impl Iterator<Item = &Mark> {
        self.records().filter_map(|r| match r {
            Record::Mark(mark) => Some(mark),
            _ => None,
        })
    }
}

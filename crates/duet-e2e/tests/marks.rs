//! A take's marks from the command line: `duet mark`, `duet marks`, `duet reply` and `duet move`
//! (shared-timeline build 1). Each test is a witness of a clause of the goal "the owner and Claude
//! point at the same moment of a take", named in its comment, and each fails on `main`, which has
//! none of these commands.
//!
//! The takes are tones the tests write, and the corpus's `synthetic-disagree.flac` (MIT) where a
//! reading is needed. Everything is written to a scratch directory.

#[path = "capture/audio.rs"]
#[expect(
    dead_code,
    reason = "the capture tests' shared generators: these tests use the tones alone"
)]
mod audio;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use duet_capture::Analysis;
use duet_e2e::{bin, duet, duet_env, ok, root, s, scratch};
use duet_schemas::journal::DocDigest;
use duet_schemas::marks::Record;
use duet_schemas::{Document, Marks, Project};

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// `duet` run as the owner: nothing names who acts, so duet says `owner`.
fn owner<S: AsRef<std::ffi::OsStr>>(cwd: &Path, args: &[S]) -> Output {
    duet(cwd, args)
}

/// `duet` run as Claude in a session: `CLAUDECODE=1`, as Claude Code sets it.
fn claude<S: AsRef<std::ffi::OsStr>>(cwd: &Path, args: &[S]) -> Output {
    duet_env(
        cwd,
        &cwd.join("no-config"),
        args,
        b"",
        &[("CLAUDECODE", "1")],
    )
}

/// The id a command printed: its one line of standard output.
fn id_of(out: &Output, what: &str) -> String {
    ok(out, what);
    let text = stdout(out);
    let id = text.trim();
    assert_eq!(id.len(), 36, "{what} prints the new line's id: {text:?}");
    id.to_owned()
}

/// A three-second take of three tones, written to `dir/name`.
fn tones(dir: &Path, name: &str, keys: [u8; 3]) -> PathBuf {
    let path = dir.join(name);
    audio::write_wav(&path, &audio::notes(0.2, &keys.map(|k| (k, 0.6))));
    path
}

fn read_marks(path: &Path) -> Marks {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Marks::read(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every file under `dir`, by its path from `dir`, with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// A project at `dir/porch` holding `synthetic-disagree.flac` as the take `turn`, read once by
/// the HMM: `takes/turn/turn.hmm.capture.duet`.
fn project_with_a_reading(dir: &Path) -> PathBuf {
    ok(&duet(dir, &["init", "porch"]), "init");
    let root = dir.join("porch");
    let source = dir.join("turn.flac");
    std::fs::copy(root_corpus("synthetic-disagree.flac"), &source).expect("copy the corpus take");
    ok(
        &duet(&root, &["take", "add", s(&source), "--name", "turn"]),
        "take add",
    );
    ok(
        &duet(
            &root,
            &[
                "capture", "melody", "turn", "--tuning", "440", "--tempo", "120",
            ],
        ),
        "capture melody",
    );
    assert!(root.join("takes/turn/turn.hmm.capture.duet").is_file());
    root
}

fn root_corpus(name: &str) -> PathBuf {
    root().join("crates/duet-capture/corpus").join(name)
}

/// `either-party-can-mark-a-span`: the owner marks a span with a note, and Claude, in another
/// process with no session between them, finds it, by its span, its note and who made it; then
/// Claude marks one and the owner finds that.
#[test]
fn either_party_marks_a_span_with_a_note_and_the_other_finds_it() {
    let dir = scratch("marks-either");
    let take = tones(&dir, "idea.wav", [57, 60, 64]);

    let mine = id_of(
        &owner(
            &dir,
            &["mark", s(&take), "0.8", "1.4", "the second note goes flat"],
        ),
        "the owner marks",
    );
    let found = claude(&dir, &["marks", s(&take)]);
    ok(&found, "Claude reads the marks");
    let found = stdout(&found);
    assert!(found.contains(&format!("mark {mine}, by owner")), "{found}");
    assert!(found.contains("0.8 s to 1.4 s"), "{found}");
    assert!(found.contains("said: the second note goes flat"), "{found}");

    let theirs = id_of(
        &claude(
            &dir,
            &[
                "mark",
                s(&take),
                "1.4",
                "2",
                "the third is a clean E4",
                "--ask",
                "--to",
                "owner",
            ],
        ),
        "Claude marks",
    );
    let found = stdout(&owner(&dir, &["marks", s(&take)]));
    assert!(found.contains("2 marks"), "{found}");
    assert!(
        found.contains(&format!("mark {theirs}, by claude")),
        "{found}"
    );
    assert!(found.contains("said: the third is a clean E4"), "{found}");
    assert!(found.contains("asks owner"), "{found}");

    // The stream is beside the take, and holds exactly what was said, by whom.
    let marks = read_marks(&dir.join("idea.marks.duet.jsonl"));
    let by: Vec<(&str, &str)> = marks
        .marks()
        .map(|m| (m.by.as_str(), m.said.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        by,
        [
            ("owner", "the second note goes flat"),
            ("claude", "the third is a clean E4")
        ]
    );
}

/// `the-talk-stays-with-the-span`: replies name their mark and read back in order, in a later
/// process with no session; a move keeps the span it replaced, in the stream and in the reading
/// of it; a reply naming no mark is refused and appends nothing.
#[test]
fn replies_read_back_in_order_with_their_mark_and_a_move_keeps_the_span_it_replaced() {
    let dir = scratch("marks-thread");
    let take = tones(&dir, "idea.wav", [57, 60, 64]);
    let first = id_of(
        &owner(&dir, &["mark", s(&take), "0.8", "1.4", "flat?"]),
        "mark",
    );
    let other = id_of(
        &owner(&dir, &["mark", s(&take), "2", "2.5", "the end"]),
        "mark",
    );
    // A start of the id names the mark when it names one mark.
    let start = &first[..13];
    id_of(
        &claude(
            &dir,
            &["reply", s(&take), start, "a few cents flat, no more"],
        ),
        "reply 1",
    );
    id_of(
        &owner(
            &dir,
            &["move", s(&take), &first, "0.75", "1.4", "it starts earlier"],
        ),
        "move 1",
    );
    id_of(
        &owner(&dir, &["reply", s(&take), &first, "then it is fine"]),
        "reply 2",
    );
    id_of(
        &claude(&dir, &["move", s(&take), &first, "0.7", "1.45"]),
        "move 2",
    );
    id_of(
        &claude(&dir, &["reply", s(&take), &other, "agreed"]),
        "reply on the other",
    );

    let listed = stdout(&owner(&dir, &["marks", s(&take)]));
    let thread: Vec<&str> = listed
        .split(&format!("mark {first}"))
        .nth(1)
        .unwrap()
        .split("\nmark ")
        .next()
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("reply") || l.starts_with("moved") || l.starts_with("now"))
        .collect();
    assert_eq!(thread.len(), 5, "{listed}");
    assert!(
        thread[0].starts_with("reply by claude")
            && thread[0].ends_with(": a few cents flat, no more"),
        "{listed}"
    );
    assert!(
        thread[1].contains("from 0.8 s to 1.4 s to 0.75 s to 1.4 s: it starts earlier"),
        "{listed}"
    );
    assert!(
        thread[2].starts_with("reply by owner") && thread[2].ends_with(": then it is fine"),
        "{listed}"
    );
    assert!(
        thread[3].contains("from 0.75 s to 1.4 s to 0.7 s to 1.45 s"),
        "{listed}"
    );
    assert_eq!(thread[4], "now 0.7 s to 1.45 s", "{listed}");
    let rest = listed.split(&format!("mark {other}")).nth(1).unwrap();
    assert!(
        rest.contains(": agreed"),
        "the other mark's reply stays with it: {listed}"
    );
    assert!(!rest.contains("then it is fine"), "{listed}");

    // In the stream, the mark's own span is never rewritten: every move is a line of its own.
    let stream = dir.join("idea.marks.duet.jsonl");
    let marks = read_marks(&stream);
    let mark = marks.marks().next().unwrap();
    assert_eq!((mark.from, mark.to), (0.8, 1.4));
    let kinds: Vec<&str> = marks.records().map(Record::kind).collect();
    assert_eq!(
        kinds,
        ["mark", "mark", "reply", "move", "reply", "move", "reply"]
    );

    let before = std::fs::read(&stream).unwrap();
    let out = owner(&dir, &["reply", s(&take), "ffffffff", "to nothing"]);
    assert!(!out.status.success(), "a reply naming no mark is refused");
    assert!(stderr(&out).contains("names no mark"), "{}", stderr(&out));
    let out = owner(&dir, &["move", s(&take), &first, "2.9", "3.9"]);
    assert!(
        !out.status.success(),
        "a span past the take's end is refused"
    );
    assert!(
        stderr(&out).contains("ends past the take"),
        "{}",
        stderr(&out)
    );
    assert_eq!(
        std::fs::read(&stream).unwrap(),
        before,
        "nothing is appended"
    );
}

/// `a-mark-says-what-it-points-at`: in a project, the stream's head names the take's digest and a
/// mark about a reading names that reading's digest; when the reading changes, and when the take
/// does, `duet marks` says so, and a new mark on a take that changed is refused naming both
/// digests.
#[test]
fn a_mark_names_its_take_and_reading_by_digest_and_a_reader_says_when_either_changed() {
    let dir = scratch("marks-digests");
    let root = project_with_a_reading(&dir);
    let reading_path = root.join("takes/turn/turn.hmm.capture.duet");
    let project_doc = std::fs::read_to_string(root.join(".duet/project.duet")).unwrap();
    let project = Document::<Project>::read(&project_doc).unwrap().body;
    let digest = project.takes[0].take.digest;

    let mark = id_of(
        &claude(
            &root,
            &[
                "mark",
                "turn",
                "0.4",
                "1.3",
                "a split or one note?",
                "--note",
                "hmm:40:55",
            ],
        ),
        "mark a note of the reading",
    );
    let stream = root.join("takes/turn/turn.marks.duet.jsonl");
    let marks = read_marks(&stream);
    assert_eq!(marks.head.take, "turn");
    assert_eq!(
        marks.head.digest, digest,
        "the head names the take's digest"
    );
    let made = marks.marks().next().unwrap();
    assert_eq!(made.id.as_str(), mark);
    let reading = made
        .reading
        .as_ref()
        .expect("a mark about a note is about its reading");
    assert_eq!(reading.label, "hmm");
    let analysis: serde_json::Value =
        serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&reading_path).unwrap())
            .unwrap();
    let typed = Document::<Analysis>::read(&std::fs::read_to_string(&reading_path).unwrap())
        .unwrap()
        .body;
    let want = DocDigest::of(&serde_json::to_vec(&typed.reading).unwrap());
    assert_eq!(
        reading.digest, want,
        "the FNV-1a of the reading as compact JSON"
    );
    let listed = stdout(&owner(&root, &["marks", "turn"]));
    assert!(
        !listed.contains("changed"),
        "nothing has changed yet: {listed}"
    );

    // The reading changes: one of its notes is read on another key.
    let mut changed = analysis.clone();
    let key = &mut changed["body"]["reading"]["notes"][0]["key"];
    *key = serde_json::json!(key.as_u64().unwrap() + 1);
    std::fs::write(
        &reading_path,
        serde_json::to_string_pretty(&changed).unwrap() + "\n",
    )
    .unwrap();
    let listed = stdout(&owner(&root, &["marks", "turn"]));
    assert!(
        listed.contains(&format!(
            "the reading hmm has changed since this mark was made: it was made against {}",
            reading.digest
        )),
        "{listed}"
    );

    // The take changes: the name is given to other audio.
    ok(&duet(&root, &["take", "forget", "turn"]), "take forget");
    let other = tones(&dir, "other.wav", [62, 65, 69]);
    ok(
        &duet(&root, &["take", "add", s(&other), "--name", "turn"]),
        "take add again",
    );
    let listed = stdout(&owner(&root, &["marks", "turn"]));
    assert!(
        listed.contains(&format!(
            "the take has changed since these marks were made: they were made against {digest}"
        )),
        "{listed}"
    );
    let before = std::fs::read(&stream).unwrap();
    let out = owner(&root, &["mark", "turn", "0.4", "1.3"]);
    assert!(
        !out.status.success(),
        "a mark on a take that changed is refused"
    );
    let err = stderr(&out);
    assert!(
        err.contains(&digest.to_string()) && err.contains("is refused"),
        "{err}"
    );
    assert_eq!(std::fs::read(&stream).unwrap(), before);
}

/// `the-cli-stands-alone`, negative face: marks are made, read and answered on a bare stem with no
/// project and, in a project, by the take's name, with nothing running beside the one command and
/// no session, server or app named anywhere.
#[test]
fn marks_work_on_a_bare_stem_and_in_a_project_with_nothing_else_running() {
    let dir = scratch("marks-alone");
    let take = tones(&dir, "bare.wav", [60, 62, 64]);
    let out = owner(&dir, &["reply", s(&take), "01a2", "to nothing yet"]);
    assert!(
        !out.status.success(),
        "a reply on a take with no marks is refused"
    );
    assert!(stderr(&out).contains("has no marks"), "{}", stderr(&out));
    assert!(
        !dir.join("bare.marks.duet.jsonl").exists(),
        "and makes no stream"
    );
    let id = id_of(
        &owner(&dir, &["mark", s(&take), "0.2", "0.8", "bare"]),
        "mark a bare stem",
    );
    id_of(
        &owner(&dir, &["reply", s(&take), &id, "yes"]),
        "reply on a bare stem",
    );
    assert!(!dir.join(".duet").exists(), "no project is made");
    assert!(dir.join("bare.marks.duet.jsonl").is_file());
    // -o names the stem the take was captured to.
    let stem = dir.join("elsewhere/idea");
    std::fs::create_dir_all(stem.parent().unwrap()).unwrap();
    id_of(
        &owner(&dir, &["mark", s(&take), "0.2", "0.8", "-o", s(&stem)]),
        "mark with -o",
    );
    assert!(dir.join("elsewhere/idea.marks.duet.jsonl").is_file());

    ok(&duet(&dir, &["init", "porch"]), "init");
    let root = dir.join("porch");
    ok(
        &duet(&root, &["take", "add", s(&take), "--name", "bare"]),
        "take add",
    );
    id_of(
        &owner(&root, &["mark", "bare", "0.2", "0.8", "in a project"]),
        "mark by name",
    );
    // The take's own file names the same take.
    let copied = root.join("takes/bare/bare.wav");
    let listed = stdout(&owner(&root, &["marks", s(&copied)]));
    assert!(
        listed.contains("the take bare") && listed.contains("said: in a project"),
        "{listed}"
    );
}

/// In a project, a stream is never written through a symbolic link anywhere under the project's
/// root, as the journal's writer refuses one: a take's directory linked out of the project is
/// refused, and nothing is written where it leads.
#[cfg(unix)]
#[test]
fn in_a_project_a_stream_is_never_written_through_a_link() {
    let dir = scratch("marks-link");
    let take = tones(&dir, "idea.wav", [60, 62, 64]);
    ok(&duet(&dir, &["init", "porch"]), "init");
    let root = dir.join("porch");
    ok(
        &duet(&root, &["take", "add", s(&take), "--name", "idea"]),
        "take add",
    );
    let outside = dir.join("outside");
    std::fs::rename(root.join("takes/idea"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("takes/idea")).unwrap();
    let out = owner(&root, &["mark", "idea", "0.2", "0.8", "through a link"]);
    assert!(!out.status.success(), "a mark through a link is refused");
    assert!(
        stderr(&out).contains("is a symbolic link"),
        "{}",
        stderr(&out)
    );
    assert!(
        !outside.join("idea.marks.duet.jsonl").exists(),
        "nothing is written where the link leads"
    );
}

/// `no-mark-changes-the-material-unasked`, negative face: marking, replying, moving and reading
/// marks in a project changes no file but the take's marks stream: not the take, its reading, its
/// notes or score, the project's document, or the journal.
#[test]
fn marking_replying_and_moving_change_nothing_but_the_marks_stream() {
    let dir = scratch("marks-material");
    let root = project_with_a_reading(&dir);
    let before = files(&root);
    let id = id_of(
        &owner(
            &root,
            &["mark", "turn", "0.4", "1.3", "here", "--reading", "hmm"],
        ),
        "mark",
    );
    id_of(&claude(&root, &["reply", "turn", &id, "a split"]), "reply");
    id_of(&owner(&root, &["move", "turn", &id, "0.3", "1.3"]), "move");
    ok(&claude(&root, &["marks", "turn"]), "marks");
    let mut after = files(&root);
    let stream = PathBuf::from("takes/turn/turn.marks.duet.jsonl");
    assert!(
        after.remove(&stream).is_some(),
        "the stream is the one file written"
    );
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>(),
        "no other file is made or removed"
    );
    for (path, bytes) in &before {
        assert!(after[path] == *bytes, "{} is unchanged", path.display());
    }
}

/// An append cannot lose a line: sixteen `duet mark`s at once on a take with no stream yet each
/// land, under one head; and a torn last line, a write that never finished, is cut by the next
/// append and never read as a mark.
#[test]
fn writers_appending_at_once_lose_no_line_and_a_torn_line_is_cut() {
    let dir = scratch("marks-concurrent");
    let take = tones(&dir, "idea.wav", [57, 60, 64]);
    let n = 16;
    let children: Vec<_> = (0..n)
        .map(|i| {
            Command::new(bin())
                .args(["mark", s(&take), "0.1", "0.2", &format!("writer {i}")])
                .current_dir(&dir)
                .env("DUET_CONFIG_DIR", dir.join("no-config"))
                .env_remove("DUET_PROJECT")
                .env_remove("DUET_ACTOR")
                .env_remove("CLAUDECODE")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("run duet")
        })
        .collect();
    for child in children {
        ok(
            &child.wait_with_output().expect("duet output"),
            "a concurrent mark",
        );
    }
    let stream = dir.join("idea.marks.duet.jsonl");
    let text = std::fs::read_to_string(&stream).unwrap();
    assert_eq!(text.matches("\"head\"").count(), 1, "one head: {text}");
    let mut said: Vec<String> = read_marks(&stream)
        .marks()
        .map(|m| m.said.clone().unwrap())
        .collect();
    said.sort();
    let mut want: Vec<String> = (0..n).map(|i| format!("writer {i}")).collect();
    want.sort();
    assert_eq!(said, want, "every writer's line, once");

    let torn = r#"{"kind":"mark","id":"01a2"#;
    std::fs::write(&stream, format!("{text}{torn}")).unwrap();
    let listed = stdout(&owner(&dir, &["marks", s(&take)]));
    assert!(listed.contains("never finished"), "{listed}");
    let out = owner(&dir, &["mark", s(&take), "0.3", "0.4", "after the tear"]);
    ok(&out, "mark after a torn line");
    assert!(
        stderr(&out).contains("cut a last line that was never finished"),
        "{}",
        stderr(&out)
    );
    let after = std::fs::read_to_string(&stream).unwrap();
    let added = after
        .strip_prefix(&text)
        .expect("nothing before the torn line is changed");
    assert_eq!(added.lines().count(), 1, "the torn line is cut: {added}");
    assert!(
        added.contains(r#""said":"after the tear""#) && added.ends_with('\n'),
        "{added}"
    );
    assert_eq!(read_marks(&stream).marks().count(), n + 1);
}

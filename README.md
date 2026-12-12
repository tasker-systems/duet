# duet

Tooling for writing and editing music together with an LLM.

LLMs can't read MIDI, and the text formats that do exist either quantize (ABC) or speak
in ticks and note numbers (midicsv). **duet** is the tool for that. Its first format,
**notefmt**, turns a MIDI file into one readable note per line, in bars, beats and note
names, and turns it back into MIDI without losing a tick. Its second, the **drum grid**,
writes a drum part as one row per drum and one column per step. It also reads and writes
**ABC**, the shared score format, through the part of ABC a part can hold exactly, and
refuses the rest by name.

The workspace is split by domain:

| Crate | Holds |
|---|---|
| `duet-core` | the `Part` every format converts through, quantizing, and the notefmt text |
| `duet-midi` | reading and writing Standard MIDI Files |
| `duet-drums` | the drum grid, its lane maps, and grid ⇄ `Part` |
| `duet-abc` | a subset of ABC 2.1 ⇄ `Part`, and the corpus that checks it against abc2midi |
| `duet-play` | a `Part` as timed MIDI events, and a SoundFont synth that renders them |
| `duet-dsp` | audio analysis, samples to events: notes, hits, tempo, meter, key; no I/O |
| `duet-capture` | decoding a take, writing one as FLAC, and assembling `duet-dsp`'s events into a `Part` and score |
| `duet-schemas` | documents: the envelope, versioned kinds, `.duet` and `.duet.jsonl`, the version policy, the journal's kinds and events, the project document, the song and its composition, and a song's snapshots |
| `duet-bus` | the project's journal, an index over segments: appended under one lock, read from a cursor, replayed and checked |
| `duet-actions` | every command's work, as registered actions with typed inputs, each recording the documents it writes |
| `duet-cli` | the `duet` binary: clap over the actions, and inside a project their `doc.written` events appended to the journal |

## How the formats fit together

**ABC is a score, and notefmt is a performance.** They are different kinds of text, and the
`Part` sits between them. Every format converts through one in-memory `Part`: notes at
bar.beat.tick positions with exact tick lengths, velocities, channels, programs, controls,
and tempo, meter and key changes. notefmt is the text form that shows a `Part` exactly. The
drum grid and ABC are readable, grid-shaped views of part of one, for discussing it.

```mermaid
flowchart LR
    MIDI["MIDI (.mid)"] <-->|lossless| Part(("Part"))
    Part <-->|lossless| TXT["notefmt (.notes)<br/>a performance, exact"]
    Part <-->|lossless| DOC["a part document (.duet)<br/>the Part, versioned"]
    Part <-->|"a drum track on its grid"| DRUMS[".drums<br/>a drum part"]
    Part <-->|"a score-shaped part"| ABC[".abc<br/>a melodic score"]
    Q["duet part quantize<br/>(an explicit step)"] -.->|"makes a played take score-shaped"| Part
```

- **notefmt holds whatever MIDI holds that duet keeps.** A note can start 10 ticks late, last
  0.98 of a beat, have velocity 103, or overlap another note; a track can sit on channel 10,
  with sustain pedal and pitch bend. Nothing has to fit a grid. That is what a sung or tapped
  idea looks like after capture, and what a take from a DAW looks like. MIDI ⇄ notefmt never
  loses anything duet keeps.
- **ABC holds a score.** Lengths are fractions of a unit note, bars are full, pitches are
  spelled against a key, and velocity is one of eight dynamics. ABC also carries notation a
  performance has no use for: repeats, slurs, beaming, annotations. It is the format people
  and LLMs already read and talk about as music. ABC → `Part` → ABC keeps every note of the
  subset duet reads; notation-only marks are listed and dropped, and repeats come back written
  out.
- **Writing ABC works only for a part that is already score-shaped.** A played take is
  refused by name, naming the note, and never snapped quietly. Quantizing is a step you
  choose: `duet part quantize`, then `duet abc write`.
- **The drum grid is the same idea for drums**, which ABC refuses. ABC covers pitched lines.

| | notefmt `.notes` | `.drums` | `.abc` |
|---|---|---|---|
| What it is | a performance, exact | a drum part on a step grid | a melodic score |
| Unit | ticks | steps | fractions of a note |
| Velocity | any, 1 to 127 | three levels as text (any in a drum-grid `.duet`) | eight dynamics |
| Lossless with `Part` | yes | for what fits the grid | for the subset |
| For | capture, DAWs, exact edits, diffs | discussing a groove | discussing and sharing a tune |

notefmt is also where anything is checked exactly. The ABC tests compare in it: abc2midi's
reading of each corpus tune is committed as notefmt text. That is how abc2midi's
undocumented habit shows: every note one tick late and one tick short (`1.1.1  C4  0.998`),
which ABC itself could not express.

## notefmt

```
# notefmt v1: positions are bar.beat.tick, lengths are quarter notes
title "Sketch in D minor"
tpq 480
tempo 92
time 4/4
key D minor

[track "Piano" ch1 prog0]
1.1.0     cc64  127
1.1.0     D4    1      80
1.2.0     F4    0.5    72
1.2.240   A4    0.5    75
3.1.0     D4    0.333  80
3.1.160   E4    0.333  76

[track "Bass" ch2 prog33]
1.1.0     D2    2      90
1.3.0     A1    2      84
```

The full example is [samples/sketch.notes](samples/sketch.notes).

### Install and run

```sh
cargo install --path crates/duet-cli

duet convert take.mid take.duet                  # MIDI to a part document
duet convert take.duet take.mid                  # and back
duet view take.mid > take.notes                  # MIDI to notefmt text, a view
duet apply take.notes -o take.duet               # text to a document
duet part show take.duet                         # print as text
duet part quantize take.mid take-q.mid --grid 1/16   # a copy snapped to sixteenths
```

**A file's envelope means the same to every command.** A `.duet` file is a duet document,
read by its envelope: the kind it names decides what it is, never the file's name, so a
command that reads a part refuses a document of another kind, naming the kind. `.mid`
(`.midi`, `.smf`) and `.abc` are the outside formats, read and written by their names. No
other name means a format, and `--from` and `--to` name one (`duet`, `midi` or `abc`). notefmt
text and a drum grid's text are [views](#views-duet-view-and-duet-apply) of a document: only
`duet view` writes them and only `duet apply` reads them. Any other command refuses a `.notes`,
`.drums` or `.txt` name, or any name that is not a format's, pointing at `duet apply <file> -o
<new.duet>`. `.json`, `.toml`, `.drums.json` and `.drums.toml` are no longer read or written: a
part document's body is what a part's `.json` held. Use `-` for standard input or output.
Standard input is read by what it holds: a document when its first non-blank byte is `{`, MIDI
when it starts with `MThd`, and ABC with `--from abc`; text there is refused, pointing at
`duet apply - -o -`. Standard output is a document unless `--to` names another format (`abc
render` writes MIDI, and `part show` prints notefmt text), so one command pipes into the next:

```sh
duet apply sketch.notes -o - | duet play -       # play a view's text, no file in between
```

`convert` reads and writes [drum-grid documents](#drum-grids) too; writing one from a part needs
`--grid`.

**A part holds one voice, line or groove** (notes, or a drum track): `part` 1.0, as
[the documents design](docs/superpowers/specs/2026-11-15-duet-documents-design.md#part-10)
describes it. A part document's body is the part's `id`, its `source`, then the part itself.

- **The `id` is minted once, when the document is made, and never changes** (a UUIDv7). It
  follows the file: a document written over the one it was read from (`duet apply --onto`,
  `duet convert a.duet a.duet`) keeps it, and every other document written is a new part, a copy
  at most, with a new id.
- **The `source` says how the part was made, and follows the part**: `{"by": "hand"}` (written by
  the owner or by Claude, here or imported from MIDI or ABC), `{"by": "comped", "takes": [...]}`
  (read from takes, each by its digest and reader, and the comp when there is one: what `duet
  capture` writes), or `{"by": "generated", "operation": ..., "inputs": [...]}` (made by an
  operation, naming the digest of each document it read: `part quantize`, `drums render`). A
  part document without either is refused, naming the field.

**A document says where its part came from.** A part imported from ABC or MIDI records it in
the envelope's `from`: `{"format": "midi"}`, or for ABC the tune's `X:` number and every
notation-only construct the reader read but did not carry (a slur, an annotation), each at its
line and column, as `duet abc check` lists them. The provenance follows the part: a `.duet`
read and written again keeps its `from` unchanged, and so does `part quantize`. Going out to
ABC or MIDI and in again replaces it, since that import is the part's new provenance. A
document `duet apply -o` makes from a view has none.

### Projects: `duet init` and `duet project`

A project is a directory whose `.duet/` holds `project.duet`, a `project` 1.0 document: its
title, the date it was made, the duet that made it, its defaults and its takes. Its songs are
the folders in `songs/`. No command needs a project; inside one, each document an action writes
is recorded in the project's [journal](#the-journal).

```sh
duet init                    # the working directory becomes a project
duet init ~/Music/porch      # makes the directory if it is missing
duet init --title "Porch"    # the title is the directory's name otherwise
duet project path            # the project found here, and how it was found
duet project show            # its document, each take and where it was found, and every song
duet project adopt ~/scratch # scratch work brought in: a plan, then --apply copies it
```

- **`duet init` writes two files and prints each:** `.duet/project.duet`, with no defaults and
  no takes, and `.duet/duet.toml` if there is none, every line a comment. It writes nothing
  else: no song, no other directory, no journal, and no `.gitignore` or `.gitattributes`. Git
  is not duet's concern.
- **It refuses** a directory that holds a project already, naming its `.duet/project.duet`; a
  directory inside another project, naming that project, unless `--nested` is given; and the
  home directory itself. A `.duet/` that holds only config is adopted: it gains a project
  document and keeps its config byte for byte.
- **A command finds its project** as the nearest directory, from the working directory up,
  whose `.duet/` holds `project.duet`, or the one `DUET_PROJECT=<dir>` names, for scripts and
  tests. A `.duet/` without a `project.duet` is config only, as it has always been.

### Takes: `duet take`

A take is a recording in a project, named by the owner and identified by its digest: the SHA-256
of its decoded samples. Its entry in `.duet/project.duet` holds the digest, rate, channels and
frames, the file's own name, the date it was added, and what the owner gave it. A frame of a
file that the decoder refuses or its reader skips is read as silence, so what follows keeps its
time, and said on standard error at every read — the digest is then of the silence-filled
audio, and never silently of it.

```sh
duet take add ~/Downloads/idea.m4a --name idea              # copied into takes/idea/
duet take add "/Volumes/Phone/Blood Sport 3.m4a" --named    # left where it is
duet take locate blood-sport "/Volumes/Archive/Blood Sport 3.m4a"   # found again elsewhere
duet take list                                              # every take, and where it is found
duet take forget idea                                       # its entry goes; its files stay
duet record wayfaring                                       # into takes/wayfaring/wayfaring.flac
```

- **`take add` decodes the file once** for its digest. By default it copies the file byte for
  byte to `takes/<take>/<file>`, never transcoding it. With `--named` it copies nothing and
  keeps the file's absolute path in `.duet/takes.local.toml`, which is this machine's. Without
  `--name`, the take is named from the file (`Blood Sport 3.m4a` is `blood-sport-3`). A name the
  project has, or a recording it has under any name, is refused.
- **Finding a take:** `takes/<take>/<file>` first, then the path `takes.local.toml` names, checked
  against the digest. `take list` and `project show` say where each take was found, or that it
  is missing, changed or unreadable, and `take locate` refuses a file that is not the take,
  naming both digests. Nothing is ever a symlink.
- **`take forget`** drops the entry and its local path, and leaves every file in `takes/<take>/`
  for you to delete. A song part still comped from the take, and a song that still links it, are named.
- **What you give a take is remembered.** A capture of a project's take (`duet capture rhythm
  takes/beat/beat.wav --tempo 92`) stores the tempo, meter or key it was given on the take's
  `given`, and every later capture of it uses them, stated as given. A flag still wins, and is
  remembered in its place.
- **`duet record <take>`** in a project records straight into `takes/<take>/<take>.flac` and adds
  the take. Outside a project, `duet record` takes a `.flac` path, as below.

#### Commands that default into a project

```sh
duet capture melody wayfaring              # takes/wayfaring/wayfaring.hmm.duet, .abc, .capture.duet
duet capture melody wayfaring --reader rules   # takes/wayfaring/wayfaring.rules.*, beside it
duet capture compare wayfaring             # its one reading: takes/wayfaring/wayfaring.hmm.compare.*
duet capture review wayfaring --moments review/wayfaring.moments   # takes/wayfaring/review/
```

- **A take is given by its name.** `capture`, `compare` and `review` find it as above, checked
  against its digest, and say where they found it. A path still works: a path whose digest is a
  project take's is that take.
- **Readings go to the take's directory.** Without `-o`, a capture writes
  `takes/<take>/<take>.<reader>.*`: `hmm`, `rules` or `basic-pitch`, or `rhythm` for a rhythm
  capture. `compare` and `review` read the take's one reading there (with several, `-o` names
  which), `compare` writes beside it, and `review` writes `takes/<take>/review/`.
- **A capture of a path that is no take of the project is refused,** with the `duet take add`
  line to run. `-o` outside `takes/` still captures it there, and duet says it is not in the
  project.
- **Defaults are stated.** `duet song new` says where its tempo, meter and key came from: given,
  the project's `defaults`, or duet's own. `duet drums read` without `--grid` takes the defaults'
  `grid`, and says so.
- **Outside a project nothing changes,** nor in a `.duet/` that holds no `project.duet`, and a
  flag always wins.
- **The journal** records each write of `.duet/project.duet` as a `doc.written`, and each take
  added as a `take.added`, by its name and digest.

### Adopting scratch work: `duet project adopt`

Work made before projects, a directory of recordings and what duet wrote beside them, is brought
in with a plan first and an explicit `--apply`. It copies; it never moves.

```sh
duet project adopt ~/scratch/wayfaring --song wayfaring-stranger          # a plan; writes nothing
duet project adopt ~/scratch/wayfaring --song wayfaring-stranger --apply   # copies as planned
```

- **Each file directly in the directory is sorted:** a recording becomes a take, named from its
  stem (copied, or left where it is with `--named`); a `.duet` or `.duet.jsonl` by its kind, a
  capture or performance to the take whose digest it states, a part or grid beside a capture of
  its stem with that capture, any other to the song's `parts/`, and a comp to its `comps/`;
  `.notes`, `.drums` and `.abc` text as a part of its stem is; a `.moments` file to `review/`;
  and a `STEM.review/` sheet to `takes/<take>/review/`. Anything else is listed as left behind.
- **A reading from before the take digest** states none, so it is matched as `capture compare`
  matches, by its stem, rate and length, and the plan says so. A part from before the `part`
  rename states no source, and the plan says that too.
- **Without `--song`,** every part and comp is listed as needing a song. `--song` names the song,
  made when it does not exist.
- **`--apply` copies byte for byte,** so every digest a comp or view holds still matches. It
  refuses every destination that exists before writing anything, and the scratch directory is
  left as it was. Each take added is a `take.added` in the journal, as `take add` records one.

### Songs: `duet song`

A song is a folder in a project, `songs/<song>/`, named as a take is (lowercase words joined by
hyphens). It holds `song.duet`, a `song` 1.0 document of the song and its composition,
`parts/`, the song's parts, each a part or drum-grid document named by its stem, and
`snapshots/`, the checkpoints the owner chose to keep.

```sh
duet song new wayfaring-stranger --title "Wayfaring Stranger" --meter 3/4 --key "G minor"
duet song show wayfaring-stranger                 # its id, status, composition and parts
duet song status wayfaring-stranger sketch        # idea → sketch
duet song link wayfaring-stranger beat --for verse  # link a project take; a captured one is placed
duet song place wayfaring-stranger beat --bpm 90   # set a placement, keeping the values not given
duet song place wayfaring-stranger beat --click --bar 1.1.0 --at 2.5  # played to the song's click
duet record verse --song wayfaring-stranger       # recorded to the song's click, and placed by it
duet song snapshot wayfaring-stranger first-verse --said "the verse sits"
duet song restore wayfaring-stranger 2026-11-20-first-verse
duet play wayfaring-stranger                      # every placed part, on the song's bars
```

- **`song.duet` holds the song**: its `id` (minted by `duet song new`; renaming the folder or
  the title never changes it), `title`, `status` and `intent`, and its **composition**: the
  tempo, meter and key maps, the sections, and the placements, where each part (by its stem)
  sits on the song's bars. Every position is a `bar.beat.tick` on those bars, written as it
  falls. A meter change off a bar line, a map out of order or not from `1.1.0`, and a place the
  bars write another way (`3.4.0` in 3/4 is `4.1.0`) are refused by name.
- **The status is the owner's record of where the song stands**: idea → sketch → developing →
  arranged, and arranged → developing to reopen. `duet song status` refuses any other move,
  naming the song's state and the moves it allows, and leaves the song as it was. The status
  gates no other command.
- **`duet song show`** refuses a placement of a part the song does not have, two parts with one
  name (`bass.duet` and `bass.DUET`), and two parts with one id (a file copied by hand), each by
  name.
- **A snapshot is a folder of copies, made once and never written again**:
  `duet song snapshot` writes `snapshots/<date>-<name>/` with a byte-for-byte copy of
  `song.duet`, a copy of every part the composition places (a part placed nowhere is not
  copied), and `snapshot.duet`, a `snapshot` 1.0 document stating the name, the date, the
  owner's words, the SHA-256 of every file copied, and the takes the song links, by name and
  digest. It journals a `doc.written` for each file and a `snapshot.taken`, and leaves the
  song's status as it was. One of the same name the same day is refused.
- **`duet song link` and `duet song place` put a take on the song's bars.** `link` adds a take of
  the project to the song's `takes` by its name and digest, and `--for` (repeatable) names the
  parts it is for, written or not yet. A take already captured is placed `estimated` at once, at
  `60 × rate / beat_period_frames` bpm, from its latest capture in `takes/<take>/`, and duet names
  that analysis; one not captured is linked unplaced and the next capture places it. `link` again
  adds the `--for` parts given, and places the link from the latest capture if it was not placed
  and the take has one; it changes nothing else. `place --click --bar B --at S` says the
  take was played to the song's click; `place --bpm`, `--bar` and `--at`, without `--click`, set it
  (`by: set`), each value not given kept from the link, and a link with no value to keep is refused,
  naming each flag still needed. A `click` placement has no bpm to keep, so `--at` or `--bar` alone
  on one is refused, naming `--click --bar B --at S`, which keeps it a click placement. `--bar`
  reads a bare number as that bar's first beat (`--bar 9` is `9.1.0`). `--bpm` with `--click` is
  refused. A take not in the project is
  refused, naming `duet take add`. A refusal leaves `song.duet` as it was.
- **`duet song show` lists the takes** the song links, each with the parts it is for and its
  placement, and states a `for` that names no part the song has yet.
- **A capture of a linked take places it, and says where it disagrees with the song.**
  `duet capture melody|rhythm` of a take a song links places an unplaced link `estimated` and
  re-places an estimated one from the new capture, saying what moved; a `click` or `set` link is
  left as it is. For each song it states a tempo that differs from the song's at the placement's
  bar by more than 0.5 bpm (or is near half or double it), a meter or a key that differs, and for
  a `set` link a tempo that differs from the set `bpm`: "tempo estimated 88.6 bpm;
  wayfaring-stranger is 92 at bar 1". Agreement is not stated. The song and the capture's own
  estimate are never changed.
- **`duet song show` lists the snapshots**, and reports each file in one that differs from its
  stated digest, is missing, or is not stated, naming it.
- **`duet song restore`** first takes a snapshot of the working song
  (`before-restoring-<snapshot>`), then copies the snapshot's `song.duet` and parts back over the
  working ones, each journalled as a `doc.written` that replaced a file. The song keeps its
  working status: only `duet song status` moves it. A snapshot whose files differ from their
  digests is refused, naming them.
- **`duet play <song>`** plays the song as its composition places its parts, at the song's
  tempo, stating each part whose own tempo, meter or key disagrees ([Playing a part](#playing-a-part)).
- **A new song's composition** starts from `--tempo`, `--meter` and `--key`, or else the
  project's defaults in `.duet/project.duet`, or else 120 bpm in 4/4 with no key. `--project`
  names the project's root; it is the working directory by default.

### Views: `duet view` and `duet apply`

The text forms are **views** of a document, not files of their own. `duet view` renders one,
and `duet apply` reads an edited one back: a working surface a person or an agent edits until
it plays as intended.

```sh
duet view take.duet > take.notes                          # a part's notes view
duet view beat.duet -o beat.drums                         # a drum grid's grid view
duet view take.duet --as grid --grid 1/16 > kit.drums     # one drum track of a part, as a grid
duet apply take.notes --onto take.duet                    # read the edited view back
duet apply kit.drums --onto take.duet                     # only the drum track changes
duet apply old.notes -o old.duet                          # a lossless view into a new document
```

| View | Of | Drops |
|---|---|---|
| `notes` | a part | nothing: every field of part 1.0, normalized, with its end stated |
| `grid` | a drum grid | nothing, while every velocity is 0 or one of its three levels |
| `grid` | one drum track of a part, at a step | everything but that track's starts and velocities |

Every view drops the envelope's `tool` and `from`, and shows its `statements` as `# ` comments
under the header. Comments added to a view are not read back. A velocity off the levels is
refused, naming its lane, bar and step, unless `--snap-levels` shows it snapped.

**The header line** names the view and the document it came from, so a view reads back without
a file name: `# duet notes v1 of part 1.0 from 3f9a1c0d5e2b7a41`, or `# duet grid v1 of part 1.0
track "Drums" step 1/16 from …` for a partial view. The digest is a 64-bit FNV-1a of the source
document's body: `apply --onto` refuses a document changed since the view was rendered, naming
both digests, unless `--force`. A newer view version or a schema version this duet does not read
is refused by name. Today's `# notefmt v1` and `# notefmt drums v1` lines read as `notes v1 of
part 1.0` and `grid v1 of drum-grid 1.0`, so every `.notes` and `.drums` file applies. A view
with no header needs `--as notes` or `--as grid`.

**Applying onto the source** goes cell by cell, with no ids. A lossless view replaces the body
and keeps the source's envelope (`from` and `statements`). A grid view of a part changes only the
drum track it names: an unchanged cell keeps its note exactly, its length and velocity (a
velocity shown snapped included); a changed level sets that note's velocity; a new hit is a note
one step long; an emptied cell removes the note. A conductor line (tempo, meter, key, end), the
step or the channel changed in a partial view, and a lane or bar added or removed there, are
refused by name: change the conductor in the notes view, which shows the whole part. A lossy view
makes no document of its own: `-o` refuses it, naming `--onto`.

**`view` and `apply` are the one way to text.** `--from text`, `--to text`, `--from drums` and
`--to drums` were removed: clap refuses each, pointing here. A one-shot pipes instead:
`duet apply x.notes -o - | duet play -`. `duet part show` still prints a part as notefmt text,
with no header, for reading.

### The text format

**Header**, before the first track. Every line is optional; the defaults are 480 ticks
per quarter, 120 bpm and 4/4. A header line after a `[track]` line is an error: tempo, meter and
key are the whole part's, so they are never written inside a track.

| Line | Meaning |
| --- | --- |
| `title "Name"` | Part name: the MIDI sequence name (see below) |
| `tpq 480` | Ticks per quarter note: the file's resolution |
| `tempo 92` | Tempo at the start, in quarter notes per minute |
| `time 6/8` | Time signature at the start |
| `key D minor` | Key at the start (`Dm`, `Bb major`, `Bb` also work), or a mode: `key D dorian` |
| `tempo 96 at 9.1.0` | Tempo change |
| `time 3/4 at 17.1.0` | Time signature change |
| `key A minor at 33.1.0` | Key change |
| `end 41.1.0` | Where the part ends, when it says (see below) |

**Tracks** start with `[track "Name" ch1 prog0]`: a name, a MIDI channel from 1 to 16 and
optionally the General MIDI program (0 to 127) at the start. Then one event per line:

| Line | Meaning |
| --- | --- |
| `3.2.240  F#4  0.5  80` | Note: position, pitch, length, velocity (1 to 127) |
| `5.1.0  cc64  127` | Controller: number and value (64 is sustain, 1 the mod wheel) |
| `5.3.0  bend  -2048` | Pitch bend, -8192 to 8191, 0 is none |
| `9.1.0  prog  5` | Program change later in the track |

- **Positions** are `bar.beat.tick`, as a DAW shows them. Bars and beats count from 1. A
  beat is the time signature's denominator (a quarter in 4/4, an eighth in 6/8), and the
  tick is the offset into the beat in the file's own ticks: at 480 tpq, `1.2.240` is an
  eighth note after beat 2. `1.2` means `1.2.0`, and offsets past the end of a beat carry
  on (`1.1.960` in 4/4 is read as `1.3.0`).
- **Pitches** are scientific pitch names with middle C (MIDI 60) as `C4`. Sharps and flats
  both work (`F#3`, `Bb2`), up to two of either (`F##4`, `Bbb3`), and every spelling is kept:
  `Cb5` is MIDI 71, the octave being the letter's, and `F##4` is MIDI 67. When reading MIDI,
  notes are spelled the way the scale of the key in force where the note starts spells them,
  so D minor gives `Bb` and `C#`, Eb minor gives `Cb`, F# major and F# minor `E#`, D# minor's
  leading tone is `C##`, and after `key A major at 9.1.0` the same black keys are `A#` and
  `C#`.
- **Lengths** are in quarter notes, whatever the time signature: `1`, `0.5`, `1.5`, or a
  fraction like `1/3` for a triplet.
- Lines starting with `#` are comments, and so is anything after a word that starts with `#`.

### Where a part ends

A part names its end with `end`, a position like any other: `end 9.1.0` is the bar line
before bar 9, and `end 8.3.0` stops halfway through bar 8, for a pickup ending. Every format
keeps it: the header line in text and drum grids, `end` in a part document's body, and MIDI's
end of track, where every track ends.

**Every file `duet` writes states its end**, so a file shared between people means the same
on every machine, whatever defaults each has set.

- A note may end exactly on the end. Anything past it is refused, naming it and the end:
  `track 'Piano': the D4 at 8.4.0, which ends at 9.1.240, lies past the part's end at 9.1.0`.
  That goes for notes, controls and tempo, meter or key changes, when reading, writing MIDI
  and quantizing. Nothing is cut to fit.
- A part that names no end gets the default: the bar line after the last bar holding a
  note or control, and never before a tempo, meter or key change. `duet.toml` can change
  the default (see [Configuration](#configuration)). A file written from it states that
  end, so it reads the same wherever it goes.
- Reading MIDI, the file's end (its latest end of track) becomes the part's when some
  track's end of track comes after the event before it, or when it lies past every event
  kept. A file whose tracks each end exactly at their last event cannot say whether it means
  an end there or none, so it reads as naming none and the default applies; the music is
  the same either way.

### Exact round-trips

Reading a MIDI file and writing it back keeps every note to the tick: start, length, pitch,
channel and velocity. Lengths and tempos are written as the shortest decimal that converts
back to exactly the same ticks and microseconds (a triplet eighth at 480 tpq is 160 ticks,
written `0.333`), so nothing drifts however many times a file goes through text.

Kept: notes, tempo changes, time signature changes, key signatures, track names, program
changes, controllers, pitch bend, and the file's end (above). A key in a mode other than
major or minor (dorian, phrygian, lydian, mixolydian, locrian) is written as its key
signature plus a `duet:key D dorian` text event, which is read back; other programs see the
signature.

Dropped: aftertouch, SysEx, markers, lyrics and other text events, and note-off velocity.
A MIDI track that mixes channels (as format 0 files do) becomes one track per channel, and
files are always written as format 1, with the title, tempo, meter and key in the first track.

The title is the sequence name, which MIDI keeps as a track name: the name of a format 1
file's first track when that track holds no notes, or of the only track in a format 0 file.
A format 0 file's tracks have no names of their own, so they are named `Channel 1`,
`Channel 10` and so on.

Names are text. A track name or title whose bytes are not UTF-8 (an old file written in
Latin-1, say) is read with each invalid byte replaced by `�` (U+FFFD), so that name is not
written back byte for byte. Notes and everything else above are unaffected.

One thing MIDI cannot hold: a note that starts after another note of the same pitch and
channel and ends before it. MIDI has no note ids, so its note-off would end the outer note
instead. Converting such a part to MIDI is an error that names both notes. Notes that only
overlap, or that start together, are kept exactly.

Nothing is quantized unless you ask: played timing comes through as it was played.

### Quantizing

`duet part quantize` (or `Part::quantized` in the library) writes a copy with every note's
start and end moved to the nearest point of a grid. The input is never changed.

- The grid is written `1/16` for sixteenths or `1/8t` for triplet eighths. A grid whose step
  is not a whole number of the file's ticks is refused, naming the grid and the resolution.
- The grid restarts at every bar line, so bar lines are always on it. In a bar cut short by
  a time signature change, the last step before the bar line is short.
- A tick exactly halfway between two grid points goes to the later one.
- A note that would collapse to zero length gets one step instead, so no played note
  disappears. A note that was already zero length stays that way.
- Pitch, velocity, track and note order are kept. Controls, tempo, key and time signature
  changes are not moved.
- Two notes of the same pitch can end up one inside the other. Writing those to MIDI is
  refused by name, as above; quantize to text to see and fix them.

### As a library

```rust
use duet_core::Part;
use duet_midi::Midi; // adds Part::from_midi and Part::to_midi

let part = Part::from_midi(&std::fs::read("take.mid")?)?;
let text = part.to_text();
let back = Part::from_text(&text)?.to_midi()?;

// A part document (.duet), through duet-schemas: the part, its id and its source.
use duet_schemas::journal::Id;
use duet_schemas::{Document, PartBody, Source, Tool};
let id: Id = "0196f1a2-7b3c-7d4e-8f90-a1b2c3d4e5f6".parse()?; // mint a fresh UUIDv7
let doc = Document::new(Tool::new("my-tool", "1.0"), PartBody::new(id, Source::hand(), part));
let part = Document::<PartBody>::read(&doc.write()?)?.body.part;
```

`Part`, `Track`, `Note` and `Control` derive serde's `Serialize` and `Deserialize`, so any
serde format works. Positions, pitches, keys and time signatures serialize as the same
strings the text format uses.

## Drum grids

```
# notefmt drums v1: one row per lane, one column per step, | at bar lines
title "Groove in D"
tpq 480
tempo 96
time 4/4
grid 1/16
map gm

[bars 1-2]
#         1 . . . 2 . . . 3 . . . 4 . . .   1 . . . 2 . . . 3 . . . 4 . . .
crash   | X . . . . . . . . . . . . . . . | . . . . . . . . . . . . . . . . |
hh      | x . x . x . x . x . x . x . x . | x . x . x . x . x . x . x . . . |
hh-open | . . . . . . . . . . . . . . . . | . . . . . . . . . . . . . . x . |
snare   | . . . . X . . . . . . g X . . . | . . . . X . . . . . . . X . g . |
kick    | X . . . . . . X . . X . . . . . | X . . . . . . X . . X . . X . . |
```

That is [samples/groove.drums](samples/groove.drums). A drum grid is a matrix: one
velocity per lane and step over the whole grid, 0 for no hit, with each bar's step count.
That is its text, the drum grid's `grid` view. Its document is a drum-grid `.duet`, which holds
the matrix itself: `bar_steps` and one lanes × steps tensor, `vel`, so it keeps any velocity
from 1 to 127.

```sh
duet apply groove.drums -o groove.duet           # the grid's text to a drum-grid document
duet drums render groove.duet groove.mid         # to MIDI (or a part .duet)
duet drums read take.mid take.duet --grid 1/16   # a part's drum track to a drum-grid document
duet view take.duet --as grid > take.drums       # and its text, to read or edit
duet drums snap take.duet snapped.duet           # velocities snapped to g, x and X
duet drums lanes                                 # the lanes and their keys
```

The grid side of each `duet drums` command (`render`'s input, `read`'s output, `snap`'s both)
is a drum-grid document: a `.duet`, read by its envelope, or `-` for one on standard input or
output. Any other name is refused rather than misread: a grid's text (`.drums`, or any name that
is not a format's), pointing at `duet apply`; a part's (`.mid`, `.abc`); a stream
(`.duet.jsonl`); or `.json` and `.toml`. A part document there is refused, naming its kind. The
part side is a part's, as for every other command.

**`drums snap` stays.** `duet view --snap-levels` shows a grid snapped, but `duet apply --onto`
then keeps each velocity exact wherever its level is unchanged, by design, so snapping through
views needs `view --snap-levels -o - | apply - -o new.duet`, two commands and a pipe that drop
the count of what moved. `drums snap` is the one step that commits snapped velocities to a
document and says how many moved.

`duet convert` goes between grids and every other format as well, by the same code:
reading a grid it writes what `duet drums render` writes, and writing one from a part it
takes `duet drums read`'s `--grid`, `--track`, `--bars` and `--snap-levels`, and writes and
refuses what `duet drums read` does.

```sh
duet convert groove.duet groove.mid                            # the same as drums render
duet convert take.mid take.duet --grid 1/16                    # the same as drums read
duet convert groove.duet copy.duet                             # a straight copy
duet convert groove.duet sixteenths.duet --grid 1/16           # re-stepped
```

A `.duet` output keeps what was read: a drum-grid document read is written as one, and so is a
grid made from a part with `--grid`. A part is written as a part document; `duet drums render` makes a part of a grid.

Writing a grid from a part without `--grid` is refused, naming it: the step is never
guessed. From a grid to a grid, with no `--grid`, the grid is copied as it is, read and
written as `drums snap` does but without snapping: a lane with no hits, the grid's own
`vel` levels and any velocity survive; `--snap-levels` snaps them. With `--grid`, the grid goes through a
part at that step, as `drums render` then `drums read` would, so lanes with no hits are
dropped. A grid flag that would do nothing (`--track` or `--bars` without `--grid` from a
grid, or any grid flag for an output that is not a grid) is refused too, so no flag is
silently ignored.

**Header.** The notefmt header lines (title, tpq, tempo, time, key and their `at`
changes) mean what they mean in notefmt, plus:

| Line | Meaning |
| --- | --- |
| `grid 1/16` | One step (required): `1/16`, `1/8`, `1/8t` for triplet eighths, and so on |
| `map gm` | The lane map the rows are named from; `gm` is the default and the only one |
| `lane shaker-2 82` | Adds a lane, or moves a map lane to another key |
| `channel 10` | The MIDI channel, when it is not the map's (10) |
| `vel g 40 x 90 X 120` | The velocities the cells stand for, when they are not these |
| `end 3.1.0` | Where the grid stops: the bar line after its last bar, or a step inside that bar |

The writer always states the end. An `end` inside the last bar must be on a step, and the
cells from that step on must be rests. An `end` that contradicts the bars, before the last
bar or past it, is refused by name, and so is a tempo, meter or key change past the end.

**Blocks.** `[bars 1-4]` holds rows for those bars. Blocks cover every bar in order from
bar 1, so an empty bar is written as rests, and every block lists the same lanes in the
same order. A row is a lane name, then each bar's cells between `|`s. A cell is `.` (no
hit), `g` (ghost), `x` (hit) or `X` (accent), separated by single spaces. Each bar's cell
count is checked against its meter, and a wrong count names the line, lane and bar:
`line 14: snare, bar 2 has 15 steps; 4/4 at 1/16 needs 16`. The `#` row counting beats is
a comment, written to help find "the and of 3".

**Every bar must be a whole number of steps**, so 7/8 needs a grid of `1/8` or finer, and
a grid that does not fit is refused by name.

**Lanes.** The `gm` map has a lane for every General MIDI Level 1 percussion key, 35 to
81, on channel 10, with names that are never note names: `kick` 36, `sidestick` 37,
`snare` 38, `clap` 39, `rimshot` 40, `hh` 42, `hh-pedal` 44, `hh-open` 46, `crash` 49,
`ride` 51, the toms from `tom-high` 50 down to `tom-floor` 41, and so on. `duet drums
lanes` lists them all with their aliases (`bd` for `kick`, `oh` for `hh-open`); a file may
use an alias, and the grid then uses the lane's own name. Rows are written cymbals first,
then hats, toms, snare, kick and percussion. A user's or project's `duet.toml` can add lanes, move them and give them aliases (see
[Configuration](#configuration)).

**To and from a part.** Rendering gives one track named `Drums` on the grid's channel:
each hit is a note on its lane's key, one step long, with its velocity. Reading a part
takes its drum track (the one on channel 10, or the one `--track` names) and keeps only
note starts and velocities: lengths, controls and other tracks are left out, and `duet`
says how many. Nothing is moved to fit. A note off the grid (quantize it first, with
`duet part quantize`), on a key no lane plays, or on the same lane and step as another is
refused by name. The grid runs to `--bars` when it is given, or else to the part's end, the
one it names or its default (a mid-bar end, which must be on a step, becomes the grid's
`end`). `--bars` never cuts anything: a hit or a tempo, meter or key change past it is
refused by name.

Rendering gives the part the grid's end, so trailing empty bars and a mid-bar end survive.

Grid → part → grid gives back the same grid, through MIDI too, with no bar count asked for,
trailing empty bars and a mid-bar end included, when its lanes are in the map's row order
and each is played at least once, as the writer leaves them.

**Velocities.** The text holds three levels. A `grid` view of a velocity that is not one of
them is refused, naming the lane, bar and step, unless `--snap-levels` shows it snapped; a
drum-grid `.duet` keeps it, and `--snap-levels` on `duet drums read` (or `duet drums snap`)
snaps it to the nearest level for good. A velocity
exactly halfway between two levels goes to the louder one. Nothing snaps unless you ask.

## ABC

```sh
duet abc check tunes.abc                      # what each tune holds that a part does not carry
duet abc render tunes.abc tune.mid --tune 2   # one tune as MIDI (or .duet)
duet abc write take.duet take.abc --unit 1/4  # a part as ABC, X:1
duet convert tune.abc tune.mid                # .abc works both ways, for a file of one tune
```

`duet-abc` reads a subset of [ABC 2.1](https://abcnotation.com/wiki/abc:standard:v2.1):
header fields, notes, octaves, accidentals, lengths, rests and multi-bar rests, bar lines,
ties, broken rhythm, tuplets up to `(9`, chords, repeats and endings (unfolded), inline
`[M:]`, `[L:]`, `[Q:]` and `[K:]`, keys with a mode, voices, `%%MIDI program` and
`%%MIDI channel`, the dynamics `!ppp!` to `!fff!`, and several tunes per file. A pickup is
a short first bar of its own time signature, so its notes keep abc2midi's ticks exactly.

**Notation only.** Slurs, annotations, information fields such as `C:` and `N:`, voice
properties other than the name, other `%%` directives and the spacer `y` are read and not
carried into the part. `duet abc check` lists each with its line, and `render` says how many
there were. Beaming is notation too. The writer beams by the meter's groups: a beat, or
three in 6/8, 9/8 and 12/8 (a pickup's by its own meter). So a space is listed only where it
breaks a beam that grouping would not: between two notes or rests shorter than a quarter,
on one line, inside a group. ABC that duet wrote reads back with no beaming notice.

**Refused by name.** Everything else is refused with its line and column and the name of
the construct: grace notes, decorations other than dynamics, chord symbols, lyrics, parts,
`K:none`, clefs and transposition, `%%MIDI` commands other than program and channel, and
the rest of the table in `duet_abc::REFUSED`. Two constructs are refused because the
standard and abc2midi read them differently: a bare `Q:120`, which the standard reads as
unit lengths per minute and abc2midi as quarters (write `Q:1/4=120`), and a tune with no
`M:`, which is free meter in the standard and 4/4 in abc2midi. A bar of the wrong length is
an error naming the bar; abc2midi plays it as written, without a warning.

**One place duet parts from both.** A `:|` with no `|:` goes back to the start of the tune,
in the standard and in abc2midi, so a pickup is replayed there (abc2midi warns of the short
bar). A part cannot hold a short bar in its middle, so duet goes back to the first full bar
after the pickup instead. Write `|:` after the pickup and all three agree.

**Writing.** Nothing is quantized. A note off the 1/64-note grid that is not in a triplet
group (three equal slots filling whole beats, each note one or two of them) is refused,
naming its track and position (quantize it first with `duet part quantize`). So are a velocity that is not a dynamic's level
(`--dynamics nearest` snaps it, and the ABC says so in a comment), a tempo that is not a
whole bpm, a track on channel 10 (drums are the drum grid's), and notes that overlap
without starting and ending together. ABC needs a key, so a part with none is written in C
major. The ABC written is canonical: reading it and writing it again gives the same text.

**Where it comes from.** `duet-abc` was written from the ABC 2.1 standard and from
abcMIDI's documentation of how abc2midi plays what the standard leaves open. No abcMIDI
source file was opened, and none is copied. abc2midi is only ever run as a separate
program, on a developer's machine, to check this crate's reading (see Development).

## Playing a part

```sh
duet play take.duet                        # through the built-in synth, to the speakers
duet play take.mid --soundfont GM.sf2      # with a SoundFont of your choosing
duet play take.duet --port "IAC Driver"    # to a MIDI port: Logic, a synth, a DAW
duet apply take.notes -o - | duet play -   # a view's text, through apply
duet play porch                            # a song, by its name in a project
duet play songs/porch --port "IAC Driver"  # a song by its folder (or its song.duet), to a port
```

- **The built-in synth** sounds the part with a General MIDI SoundFont (`.sf2`): every note
  at its position, length, pitch, channel, program and velocity, with its controls and tempo
  changes. Channel 10 is drums. It needs nothing else running.
- **The SoundFont** is `--soundfont`, else `[play] soundfont` in duet.toml, else the one duet
  installs: `default.sf2` in the data directory (`~/.local/share/duet` on macOS and Linux, or
  `$XDG_DATA_HOME/duet`; `%APPDATA%\duet\data` on Windows; or whatever `DUET_DATA_DIR` names),
  or in `share/duet` beside the binary's directory. With none, `duet play` fails saying where
  it looked; it never plays silence.
- **`--port`** sends the same events, at the same times, to a MIDI port instead, with no
  SoundFont. Give the port's name, or a part only one port's name holds, in any case. On
  macOS a port exists only while the app that owns it runs, such as Logic, or the IAC Driver
  once it is enabled in Audio MIDI Setup. An unknown name lists the ports there are. If
  playing stops early, on Ctrl-C or a failed send, duet turns off every note it left
  sounding and the sustain pedal on each channel it used.
- **What plays is the part's MIDI file**, exactly as `duet convert take.duet take.mid` writes
  it, with every track merged. At one moment, notes ending come before programs and controls,
  and those before notes starting, so one track's note never cuts off another's. MIDI cannot
  say which of two overlapping notes on one key a note-off ends, so the key is held until the
  last of them ends: each note sounds at least to its own end. The synth renders in blocks of
  64 samples, so an event sounds within 1.5 ms of its time.
- **A song plays as its composition places its parts.** Each placed part (a drum grid as
  `duet drums render` makes a part of it) is read in bars and beats from its own `1.1.0` and
  put where its placement's `at` says, its `from` to its `to` or the whole part, `repeat`
  times back to back. The composition is the clock: its tempo, meter and key maps are the
  song's, and a part's own tempo is not applied. A note that runs past its stretch's `to` is
  cut there, so one repeat never sounds over the next; the song ends at `composition.end`, or
  else where the last placement ends. Each part's program is set again as each repeat starts.
- **Disagreements are stated, never fixed.** Before anything plays, standard error says each
  part whose own tempo, meter or key differs from the song's where it is placed ("kit is at
  120 bpm, and the song is at 90 bpm at 9.1.0: it plays at the song's tempo"), each part
  that changes its own tempo, meter or key, two parts that sound on one channel at once with
  different programs, and anything a stretch or the song's stated end leaves out. No part is
  rewritten. A song that places nothing, a placement of a part the song does not have, and a
  name the project has no song of, are refused by name.

## Recording a take

```sh
duet record idea.flac                           # from the default input, until Ctrl-C
duet record idea.flac --seconds 30              # stop after 30 seconds
duet record idea.flac --device scarlett         # an input by its name, or part of it
duet record idea.flac --channel 2               # that input's channel 2 alone, as a mono take
duet capture melody idea.flac                   # then capture it like any take
duet record verse --song wayfaring-stranger     # in a project: to the song's click, placed by it
duet record --calibrate                         # measure this input and output's offset, for --song
```

`duet record` keeps a take from the machine's microphone as a FLAC file, which `duet capture`
reads like any other recording. FLAC is lossless: the take is the samples the device
delivered, at its own rate and channels (or the one `--channel` names), stored at 24 bits from a
float or 32-bit device and 16 from a 16-bit one. Nothing is resampled, mixed or turned up. A 24-bit mono take is about 5 MB
a minute.

- **The file must be new and named `.flac`.** A take never replaces a file; a path that exists,
  another extension, or a directory that does not exist is refused before any device is
  opened.
- **`--device <name>`** picks an input by its name, or a part only one input's name holds,
  ignoring case. A name that matches none lists the inputs there are.
- **`--channel <n>`** records one channel of the input alone, counted from 1 as an interface
  labels its inputs: the take is mono, that channel's samples as they came. An interface records
  every input, so without it a voice on one input arrives as one channel of several (which
  `duet capture` reads from the channels that carry sound, and says so). A channel the input
  does not have is refused, with how many it has, before the file exists. With `--calibrate`,
  it is the channel the ticks are listened for on, else the first.
- **`--seconds <n>`** stops the take after that long. Without it, Ctrl-C stops it; either way
  the file is finished and kept.
- **What it says on standard error.** The device, rate, channels and depth as it starts; the
  file and its length when it ends; and anything the owner should know about the take: input
  lost (when, and how many milliseconds, written as silence so what follows keeps its time),
  overruns the device reported, samples at full scale (the take may be clipped), and a take
  silent throughout.
- **A take that ends early is kept.** The file is written a frame at a time, so a device that
  disconnects, or a process that is killed, leaves a file that reads up to its last whole
  frame.
- **On macOS**, the terminal app needs microphone access (System Settings, Privacy & Security,
  Microphone). Without it the system records silence rather than refusing, and `duet record`
  says the take is silent throughout.
- **`--song <song>`**, in a project, records the take to the song's click and places it on the
  song's bars. The click plays on the default output: one bar of count-in in the song's first
  meter, then from bar 1 through the song's tempo and meter maps, each downbeat higher. It is
  never written into the take, but from speakers it is heard in it; headphones keep it out, and
  `duet record` says so as it starts. When the take is written it is added to the project and
  linked to the song, `placed: { by: click, bar: 1.1.0, at_secs, clock_ppm }`: `at_secs` is where
  bar 1's tick played, less the take's first captured frame, a whole number of frames from the
  two streams' timestamps, and `clock_ppm` is how far the input's clock ran from the output's,
  always stated. **`--no-reconcile`** leaves `clock_ppm` out of the placement. `clock_ppm` is the
  drift the host's stamps show: on the owner's Mac mini about 25 ppm of the real drift goes
  unmeasured, so the placement holds within 2 ms for roughly the first 80 s of a take, and is
  about 4.5 ms off at 3 minutes. An input and an
  output that are different devices are named as it starts, since their clocks may drift, with
  the advice to record long takes through one device (an audio interface, a USB mic with a
  headphone jack, or on macOS an aggregate device with drift correction); on a
  system other than macOS, the offset is as it reports its streams' timing, unchecked there. A
  take that ends before bar 1 plays, as when Ctrl-C stops it during the count-in, is kept and
  linked unplaced. `--song` outside a project, with a file's path in place of a take's name, or
  naming a song the project does not have (its songs are listed) is refused before any device
  is opened.
- **`--calibrate`** measures where an input hears the output's click against where the streams'
  timestamps put it, since what an ordinary microphone reports about its own latency cannot be
  relied on. It plays 12 ticks at 60 bpm, each in the downbeat's sound, from the default output
  after a second's silence, with the speakers on, and records the input (the default, or
  `--device`) into memory; nothing is written to a take. Each tick is searched for within 400 ms of where the timestamps put it; the
  loudest sound there is the tick, when it rises past 8 times the floor of the input's first half
  second. The ticks heard are aligned to their mean response by cross-correlation, the mean is
  timed once, where it first rises past 8 times its own floor, and each tick is heard where that
  falls through its alignment, so an input that passes a tick on in two bursts does not move it
  from one to the other. When 10 or more
  are heard within 2 ms of each other, their median error is kept for the pair, by the
  input's and the output's names and rates, in `calibration.toml` in the user config directory
  (`DUET_CONFIG_DIR`, or the platform's, as for `duet.toml`), in place of an earlier one; it says
  the pair, the offset, the ticks heard, their spread and the file. An input that heard nothing,
  too few ticks (if the click goes to headphones, hold one against the microphone), or ticks
  spread wider than 2 ms (a noisy room, or the input's own noise suppression moving the sound)
  stores nothing, and says which. `record --song` applies the pair's
  calibration, a whole number of frames, and says which it applies, or that there is none and
  the placement is as the devices report their latency. `--calibrate` with a take, `--song`,
  `--seconds` or `--no-reconcile` is refused before any device is opened, as is a
  `calibration.toml` that does not read, naming its path.

## Capturing an idea

```sh
duet capture melody idea.m4a                    # idea.duet, idea.abc, idea.capture.duet
duet capture rhythm tap.wav --lane hh           # a tapped take: every hit in one lane
duet capture rhythm beatbox.flac --tempo 96     # a beatboxed take: kick, snare and hat
duet capture melody idea.m4a --key Eb --downbeat 0.4 -o scratch/idea
```

A recording of a sung, hummed or single-note played melody, or of a tapped or beatboxed
rhythm, becomes the text the rest of duet reads. Both commands take one recording and these
options; everything about the timing that is left out is estimated and stated.

- **`--tempo <bpm>`** is in quarter notes per minute, used exactly. A melody's must be a whole
  number, because its ABC states the tempo as `Q:1/4=<n>`; a fractional one is refused before
  analysis starts. A rhythm accepts any tempo.
- **`--meter <m>`** is the meter, such as `4/4` or `6/8`, used exactly.
- **`--downbeat <seconds>`** is where bar 1 starts, in seconds from the start of the recording.
- **`--tuning <a4>`** is a melody's tuning: A4 in Hz (`440`, `442`) or in cents from 440 Hz
  (`+44c`, `-12c`), used exactly, up to a key either way. A rhythm take's hits have no pitch,
  and `--tuning` is refused for one.
- **`--reader hmm|rules|basic-pitch`** is what chooses a melody's notes from its performance:
  `hmm`, the note HMM (the default); `rules`, the segmentation rules; or `basic-pitch`,
  Spotify's Basic Pitch. A reader other than the HMM is stated on standard error when chosen
  (`reader: the segmentation rules`). See *Readers* below. A rhythm take's hits are not
  read as notes, and `--reader` is refused for one.
- **`--onset-threshold <activation>`, `--frame-threshold <activation>`, `--min-note-ms <ms>`**
  are, with `--reader basic-pitch`, where Basic Pitch decodes a note: the onset activation at
  which it starts one (0.5), the note activation below which it ends one (0.3), and the length a
  note must exceed (127.7 ms). Each defaults to Basic Pitch's own. They are stated with the
  reader, written in the analysis, and refused for any other reader.
- **`--key <key>`** is a melody's key as ABC's `K:` names it (`Eb`, `Bm`, `F#m`), used exactly.
  A rhythm take has no key, and `--key` is refused for one.
- **`--grid <step>`** is the step the score is quantized to, such as `1/16` (the default) or
  `1/8t`. The `.duet` is never quantized.
- **`--lane <name>`** (rhythm) puts every hit in that lane, such as `hh` or `kick`. It is how a
  tapped take is read; without it a rhythm take is read as beatboxed. Lane names resolve
  through the configured lane map, so aliases from `duet.toml` apply. A melody's notes are
  pitched, not in lanes, and `--lane` is refused for one.
- **`-o`, `--output <stem>`** is the output files' stem. Without it, the input's name without
  its extension, beside the input.

**A take of several channels** is read from the channels that carry its sound, averaged, so a
voice sung into one input of an interface that records every input is read at that input's
level, as if recorded mono, never diluted by the silent ones. Before the analysis, capture reads
the take once and measures each channel over 50 ms blocks: its *level* is the 95th percentile of
their RMS, and the take's *noise floor* the 10th percentile of its quietest channel's, what an
input reads with nothing sung into it. A channel carries sound when its level stands at least
12 dB over the noise floor, and is read when that sound is within 10 dB of the loudest
channel's; averaging a channel 10 dB down lowers the loudest by at most 3.7 dB, against 12 dB
for a voice averaged with three silent inputs. When no channel carries sound, every channel is
read, as before. Which channels were read, and why each other one was not, is stated on
standard error as soon as they are measured, so a capture refused later still says it, and in
the files with the other statements, each channel counted from 1 as an interface labels its
inputs:

```text
channels: read 2 of 4, which carries the take's sound (-32.7 dBFS, over digital silence); not 1, 3 or 4, silent
channels: read 1 and 2 of 2, averaged, each carrying sound within 10 dB of the loudest (1 at -20.0 dBFS, 50.0 dB over the take's noise floor; 2 at -24.5 dBFS, 45.5 dB over the take's noise floor)
```

A channel left out is named with why: `its sound N dB under the loudest`, `nothing 12 dB over
the take's noise floor`, or `silent`. A mono take has nothing to choose and states nothing.
The take's digest is still of every channel, so the take is the same take. `duet capture
compare` hears the take from the same channels. To record one input alone in the first place,
use `duet record --channel`.

**Files written.** Three, and a melody's performance, all beside each other, and none ever
overwrites a file that exists (the whole capture is refused before anything is written). Once
the take is analysed, the `.duet` and the `.capture.duet` are always written; if the score then
cannot be, that is reported after them, and they stay:

- `STEM.duet`: the exact performance, unquantized, at the detected times, as a part document.
  Quantizing never replaces it. Every duet command reads it by its envelope: `duet part show
  STEM.duet` prints it as notefmt text.
- `STEM.abc` for a melody, or `STEM.grid.duet` for a rhythm: the score, the `.duet` quantized
  to `--grid`. A rhythm's score is a drum-grid document, which keeps every velocity exactly;
  `duet drums render STEM.grid.duet` reads it by its envelope.
- `STEM.capture.duet`: the analysis, a `capture-analysis` document that reads back. Every onset, note and hit, in sample frames at the
  stated rate (22 050 Hz; divide by it for seconds); the timing (tempo, its half and double,
  the measured beat period, meter, downbeat, each marked given or estimated, with a
  confidence); a melody's key, with its pitch-class histogram and every key's score; the tempo
  from each beat to the next, so drift is a series and not a feeling; and how far quantizing
  moved each note, in milliseconds and in grid steps; and a melody's `reading` (since
  `capture-analysis` 1.1): the tuning its notes were read on, and each note's key, `centre` and
  whether it is between keys; and since 1.2 its residual, what the notes leave of the
  performance: per note its centre, drift (cents a second), vibrato (rate and depth), the slide
  in and the fall off (cents and milliseconds) and the rest; per take the centres' histogram
  and their slope over the take, the voiced frames read and unread, and the **loss** as its
  terms (pitch, unread, notes), never as one number; since 1.3 its `reader`, which
  reader chose the notes (`rules` or `hmm`) and the cost per note the loss counts; and since
  1.4 the loss priced, in nats, as the note HMM decodes: a fourth term, `voicing` (what reading
  frames costs that their voicing says are not sung), `unread` costing each frame left out by
  its voicing (about 2 at 0.9, nothing for a breath), and `pitch` measuring a slide as slide,
  not as though held on the key it arrives at; and since 1.5 an estimated tuning's confidence
  measured above a flat spread: 0 when the take's held pitch spreads evenly across the hundred
  cents, 1 when all of it sits within 15 cents of the estimate. Below 0.5 the tuning is stated
  weak, and capture suggests giving it with `--tuning`. Since 1.6 a note's residual states its
  `excursions`, the ornaments inside it as measured: each a run of at least 3 frames (35 ms)
  held at least 50 cents from where the note is held, as its `start`, `end` and `cents` from
  the note's key. A held approach before the note's held pitch is one too. They are never
  named in the file: a grace, a turn or a trill is worked out from them when something is
  written. A note with none writes none. Since 1.7 the reading states its `rejoins`: where
  a reader split one note on one key around a dip, with no onset between the two, every
  frame between them voiced and the dip within a whole tone of the key, the two are read as
  one note, and the dip is one of its excursions. Each rejoin states the notes as the reader
  `decoded` them, each `dip` (where it starts and ends, and its furthest `cents` from the key)
  and the `loss_change` it made, in nats, above zero when it raised the loss; capture states
  how many it made. A split at an onset, a dip deeper than a whole tone, and two keys are never
  rejoined. A reading with none writes none. Since 1.8 the reader may be `basic-pitch`.
  Since 1.9 the reading states its `breathy` notes: where a reader ended a note and left the
  weakly voiced frames after it unread, the note is carried on over each frame whose pitch
  continues its line (no more than 30 cents from the frame before), whose level is within
  20 dB of the note's held level, and after which no onset falls before the next note. A
  breathy fall is then the note's, and a breath, whose pitch is no line or whose level is near
  the floor, stays unread. Each states the note as its reader `decoded` it, its new `end`, its
  quietest kept frame against the note's held level (`lowest_db`) and the `loss_change` it
  made, above zero since reading weakly voiced frames costs their voicing; capture states how
  many. It runs before the rejoin, so a note carried over a breathy dip meets its second half
  and is rejoined. A reading with none writes none.
  Since 1.10 a basic-pitch reader states the `thresholds` its notes were decoded with.
  Since 1.11 the reading states its `held` notes and its `suggestions`. A pitch the voice holds
  for at least the shortest note (0.05 s) before the note it reaches, at least 50 cents below
  where that note is held, is a note of its own: the note HMM takes such a pitch in as the
  note's attack, and Basic Pitch leaves it unread before the note, so the pass makes it a note,
  ending it where the voice is nearer the note it reaches. Each states the note reached as its
  reader `decoded` it, the `notes` made and the `loss_change`; capture states how many. A pitch
  held above the note (an overshoot, a lean, a turn at its start) and an ornament once the voice
  is on the note stay as their reader filed them. A note held before the next (at most 0.25 s,
  the next longer and within 0.05 s of it) is suggested a `likely-approach` only when the step
  to the next is a semitone and its last quarter drifts more than 30 cents toward it, measured
  up to where the voice moves 0.7 semitones toward the next note, as the rules end a held pitch;
  each states the `step`, the `drift_cents` and the `rule` (`semitone-with-drift`), and capture
  lists them. A suggestion changes no note: folding an approach into its note is a choice made
  per note. The pass runs after the rejoin, so the rejoin never joins a held pitch back into a
  note before it on its key, and a dip the rejoin settled stays inside one note. A reading with none writes none.
  Since 1.12 the key states the `profile` its scores were correlated with: `aarden-essen`, the
  default, or `krumhansl-kessler`. A document without one states no profile; duet wrote those
  with Krumhansl–Kessler.
  Since 1.13 the analysis states the `take` it was read from, and the reading the `passes` that
  ran. `take` is the SHA-256 of the file's decoded samples (`sha256:` and 64 hex digits), with
  their own `rate`, `channels` and length in `frames`: it is the same for the same samples
  written as FLAC or WAV, at 16 bits or re-encoded at 24, with or without tags, and different
  once one sample moves. So two readings of one take are known to be of it by their `take`,
  never by their names. `passes` lists `breathy`, `rejoin` and `held-pitch` in the order they
  ran, each one listed even when it changed no note. A document without them states neither.
  Since 1.14 the analysis states the decoder's `gaps`: each span of the take its reader left
  out (a frame Symphonia's FLAC reader skipped, or a packet it refused), its `start` and its
  length in `frames` at the take's own rate. Such a span is read as silence, so the take's
  digest is over the silence-filled audio and every frame after it keeps its time; the same is
  said on standard error when the take is read. A document without `gaps` states the take
  decoded whole.
- `STEM.performance.duet.jsonl`, for a melody: every pitch frame, before any note is read from
  it, as a `performance` stream. The first line is the envelope with its head (the rate, the hop,
  the first frame, the unit, and since `performance` 1.1 the `take`, as the analysis states it);
  each later line is about a second of frames as the columns
  `pitch` (absolute cents, `1200·log2(hz/440) + 6900`, so 6900.0 is A440, to 0.1 cent, `null`
  when unvoiced), `voicing` and `level`. Its file is created before the take is read, and its
  lines are written once the whole take has been read, since the head states the take's digest;
  it is kept with the `.duet` and `.capture.duet`. A three-minute take's is about 370 KB.

**Formats.** WAV, FLAC, MP3, Ogg Vorbis and AAC in M4A are read, a packet at a time, so a long
take is never held in memory whole. A damaged stretch that cannot be decoded is heard as silence
of its true length, so every note after it keeps its time. A file that is not audio, or uses a
codec duet cannot decode, is refused naming the file and the codec. HE-AAC is refused by name
when the file's header declares it. Known limit: HE-AAC signalled only inside the audio data, with a plain
AAC-LC header, decodes as AAC-LC at half bandwidth without a refusal. Catching it would mean
comparing the declared and decoded sample rates, which capture does not do.

**What is estimated, and how it is said.** The tempo, the meter, the downbeat and a melody's
tuning and key are each given or estimated. A given value is used exactly and never reported as an
estimate. An estimate is applied and stated, on standard error, in the `.duet`'s envelope as
its `statements`, and in the score: in a `.grid.duet`'s envelope, or as `%` comment lines in
ABC. Each says what you would reach for if it is wrong: the half and double tempo, the relative major or minor, and in a
compound meter the felt beat. A weak estimate is marked `weak`; a meter that cannot be told
apart is applied as 4/4 and says so. For the synthetic melody in the reference corpus:

```
$ duet capture melody synthetic-melody.flac
tempo: estimated 121 bpm (half 60.5, double 242), confidence 0.53
meter: estimated 4/4, confidence 0.14, weak
downbeat: estimated at 0.255 s, confidence 0.14, weak
tuning: estimated A4 = 440.2 Hz (+1 cent), spread 2 cents, confidence 1.00
notes: 8 read, 0 between keys
key: estimated C major (relative A minor), confidence 0.72
lead-in: none
velocities: 8 snapped to the nearest dynamic's level in the .abc; the .duet keeps them exact
```

The take was made at 120 bpm, so this estimate is a beat a minute fast. A tempo's
confidence is the lesser of how many onsets sit on its beat and how clearly it beat its half
and double, so a take that could as well be read at half the tempo is marked weak.

The tempo is in quarter notes per minute always. The estimate is rounded to a whole bpm for
the score, but **notes are placed by the beat period actually measured**, not by the rounded
tempo, so none drifts off its beat over a long take; playback runs a fraction of a percent off
the recording's real time. A given tempo is used exactly for both. The key changes how notes
are spelled and the signature, never a pitch.

**Tuning.** A melody's notes are read on its own tuning, not on A440, so a take sung 44 cents
sharp reads the keys it would in tune. The tuning is estimated from the performance: every
voiced frame whose pitch holds steady for 50 ms gives its distance from the nearest key, and the
30-cent window where most of the singing sits (weighted by how voiced each frame is) is where
A4 is. Its confidence is how far the share of the singing within 15 cents of it stands above
what a flat spread across the hundred cents would put there (0.31): 0 for a take whose held
pitch wanders evenly, 1 when all of it is that near. Below 0.5 it is stated weak, and capture
suggests giving the tuning with `--tuning`. Its spread is how widely the take strays from it. Each note is the key nearest its held pitch on that tuning; one
held more than 35 cents from its key is **between keys**, counted on the `notes:` line and
marked in the analysis's `reading`, with every note's `centre`, its distance from its key in
cents. The key is estimated after, from those notes, and never changes one: each note's
pitch class weighted by its length, correlated with the 24 major and minor keys of the
Aarden–Essen profile, which was counted from the Essen collection's folk melodies (Aarden,
2003). It reads a sung tune by its tonic and third, where Krumhansl–Kessler, duet's profile
before `capture-analysis` 1.12, can take the degree held longest for the tonic.

**Readers.** Three readers choose a melody's notes from its performance, on its tuning, and all
are judged by the same loss. The **rules** (`--reader rules`) segment the pitch where it leaves a
held note and holds somewhere new, or at an onset. The **note HMM** (the default) decodes,
frame by frame, whether the voice is sliding into a key (attack), holding it (stable) or silent,
by fixed-lag Viterbi a second behind. A note is a key's held frames with the slide into them; a
note may follow another with no breath (legato), and a dip that leaves a pitch and comes back
is two notes. A slide that never holds is no note, and its frames are left unread, which costs
what leaving singing out costs by its voicing; so a short note, or one held far from its key,
is read, while a breath is left out. Every note costs the same, `c` = 4 nats (the negative log probability of leaving a
held note): raising it merges notes, lowering it splits them. Vibrato of half a semitone either
way with a slow drift stays one note at `c` and at `c/2`; a semitone step held 0.5 s is two.
Known limits: a glide slower than about 8 semitones a second (15 at `c/2`) is read as a short
note on each key it passes, where the rules read a few fewer; the HMM leaves the last, weakly
voiced frames of a decaying note unread, where the rules read them. The breathy pass (above)
reads those whose pitch goes on and whose level holds; the rest stay unread, and the loss
charges nothing for them, since their voicing says they are not sung.

**Basic Pitch** (`--reader basic-pitch`) is an outside reader: Spotify's
[Basic Pitch](https://github.com/spotify/basic-pitch) note model, run in Rust through
[basic-pitch-rs](https://github.com/AThevon/basic-pitch-rs), an unofficial port, on the take's
own samples. It says where each note starts and ends; the performance then gives each note its
key, centre and residual on the take's tuning, as for the other readers, so Basic Pitch's own
A440 keys are only counted, never used. It is polyphonic and a reading is not: where its notes
overlap, the louder is kept whole and a quieter one cut back to where it no longer overlaps, or
dropped when less than half of it would be left. A note starts at the take's onset nearest its
start when one is within 50 ms, as the note HMM starts its notes, since Basic Pitch's frames fall
a hop or so either side of the onset the performance hears. Capture states how many notes it
found, cut back, dropped and keyed differently (`basic-pitch: …`). The breathy pass, the
same-key rejoin and the held pitch then run over its notes, as over the other readers'. Its thresholds are Basic
Pitch's own unless `--onset-threshold`, `--frame-threshold` or `--min-note-ms` gives one; on
"Wayfaring Stranger", of 45 settings of the three around them, none reads both of the owner's
moments (9.54 s, 16.39 s) with a lower total loss. Its model, Spotify's `nmp.onnx` from
basic-pitch v0.4.0 (230 kB, Apache-2.0), is built into duet and its SHA-256 checked by the
tests; its licence and Spotify's NOTICE are in `crates/duet-dsp/models/basic-pitch/`. Nothing is
downloaded. The reader is the `basic-pitch` feature, on by default; `--no-default-features`
builds duet without it. Known limits: Basic Pitch takes no tuning and knows nothing of where a
note settles, so a whole note is taken as held, its scoop in read as drift; and its notes reach
into frames the performance hears as unvoiced, which the loss's `voicing` term charges.

**Rhythm.** Without `--lane`, each hit is sorted by sound into `kick`, `snare` or `hh` (a closed
hat). A kick can be a plosive "b" or a sung "un": a voiced, nasal hum low in the voice's range
reads as a kick, so a trance-style "unce" is two hits, the "un" a kick and the "ce" a hat just
after it. With `--lane`, every hit goes to that lane. Known limit: a hit has one lane. A kick and a
hat sounded together, or within about 50 ms of each other, are heard as one hit and get one
lane. Takes of different lanes are meant to be put together later; for that, give each the same
`--tempo`, `--meter` and `--downbeat` so they line up.

**Before the downbeat.** A take rarely starts on its first bar line, and no note is dropped
from the score for coming before it. Notes before the downbeat that fit a short bar become a
pickup bar, followed by a change of meter at bar 2. Otherwise bar 1 (or more) is whole bars of
rests holding them. A drum grid always gets the rest bars, because grids number bars from 1
with no gaps. When quantizing leaves nothing in that lead-in, it is removed from the score and
the score says so. Each case is stated (`lead-in: none`, `a pickup of 1/4`,
`1 bar of rests`, `removed from the score`). The `.duet` always keeps the true time.

**Notes that share a step.** A quick run or a flam can put two notes, or two hits on one lane,
on the same step of the grid. The score cannot hold both, so the grid's step is halved (1/16,
then 1/32, then 1/64) until none do, and the grid used is stated:
`grid: 1/16 refined to 1/32, so no two notes share a step`. A `--grid` you give is refined the
same way. What a 1/64 still cannot part is merged into one, each merge stated: a melody keeps
the longest note's pitch, and a rhythm the strongest hit. The `.duet` keeps every note, and the
analysis gives the grid used, which the quantize offsets are counted in.

**Velocity.** A hit's or note's velocity is its strength relative to the take's strongest
(20 to 127). ABC holds only its dynamics' levels, so a melody's score snaps each velocity to
the nearest and states the count snapped. A rhythm's `.grid.duet` holds any velocity, so
nothing is snapped. The `.duet` keeps the raw values.

**Comparing a reading with the singing.** `duet capture compare` plots and plays a melody's
reading against its performance, so you can see and hear where the notes read depart from what
was sung. It reads the recording and what `duet capture melody` wrote at its stem:

```sh
duet capture compare idea.m4a                       # idea.compare.svg and idea.compare.wav
duet capture compare idea.m4a --from 33 --to 38     # five seconds of it: idea.compare.33.0-38.0.svg, .wav
duet capture compare idea.m4a -o scratch/idea       # the stem it was captured to
duet capture compare idea.m4a --reading hmm.capture.duet   # another reading of the take
duet capture compare idea.m4a --render steps        # the ornaments as steps: idea.compare.steps.svg, .wav
```

- `STEM.compare.svg`: the performance's pitch in cents over time; the reading's notes as bars
  at their keys on the take's tuning (orange when between keys); the residual, the gap between
  them, shaded; each excursion (an ornament the residual measured) as an amber bar where it is
  held; the sine's pitch, dotted, as the WAV plays it; and the onsets as ticks under it.
- `STEM.compare.wav`: the take in the left channel, as the analysis heard it (one channel at
  22 050 Hz, so it lines up with the reading sample for sample), and the reading in the right as
  a sine at the take's own tuning, gliding only through each note's slide in (its scoop, where
  the residual measured one). 32-bit float. The sine holds the note before through a gap shorter
  than 0.2 s, about a consonant or a catch-breath, so a phrase plays as one tone. It is silent
  through a gap of 0.2 s or more, a breath or a rest, so a note the reading drops is heard as
  silence, not as the note before held on. `--legato` holds it through every gap; `--gapped`
  silences it in every gap. `--render` chooses what the sine plays inside a note, with any of
  those: `melody`, the keys only (the default); `steps`, the keys with each excursion held at its
  key plus its offset over its frames, so an ornament is heard as the reading states it; `bends`,
  the keys plus the whole residual, so the sine follows the performance's own pitch.
- On standard output, one line per note: when it starts, its key, its `centre` in cents, its
  residual's parts (where it is held, its drift in cents a second, its vibrato, scoop and fall,
  the rest, and its excursions, each its offset, length and start, `+200c 60 ms @ 0.290 s`), and
  whether it is between keys; then the take's loss as its three terms (pitch,
  unread and notes). A reading written before `capture-analysis` 1.2 has no residual, and the
  output says so.

`--from` and `--to` (seconds) window all three, and name the files after the window
(`STEM.compare.FROM-TO.svg`, with `0.0` or `end` for a side not given), so a window never
collides with the whole take's files. A `steps` or `bends` rendering adds its name after the
window's (`STEM.compare.33.0-38.0.steps.wav`), so the three renderings sit side by side.
`--reading` compares another analysis of the same
take: its reading is the bars and the sine, the stem's own is drawn beside it dashed, and the
outputs are named after it (`hmm.compare.svg`). Nothing is overwritten. Neither file the stem
holds names the recording it was read from, so the recording is checked only by its length
against the performance's.

**Reviewing a take moment by moment.** `duet capture review` puts named moments of a take on one
page, every reading side by side, to listen to and rule on:

```sh
duet capture review idea.m4a --moments idea.moments                         # idea.review/index.html
duet capture review idea.m4a --moments idea.moments --reading rules=idea-rules.capture.duet
duet capture review idea.m4a --moments idea.moments -o scratch/idea --dir scratch/idea-review
```

- **The moments file** is plain text, one moment per line: `FROM TO LABEL`, in seconds from the
  start of the take, the label free text. A line starting with `#` is a comment.
  `crates/duet-capture/corpus/wayfaring-stranger.moments` names the 14 moments of "Wayfaring
  Stranger" the owner ruled on by ear. A moment that ends past the take is refused, before
  anything is written.
- **The page,** `STEM.review/index.html`, shows the stem's reading (named after its reader) and
  each `--reading NAME=ANALYSIS` side by side for each moment:
  - the notes each reads in the window;
  - `compare`'s plot of it, inline, so hovering an excursion shows its cents and length;
  - players for its five renderings, each `compare`'s WAV: melody (gaps under 0.2 s bridged),
    steps and bends, with legato and gapped folded away. A toggle repeats each clip, and one
    clip plays at a time;
  - a note when every reading reads the same notes there, so their melody clips sound alike;
  - a box for a verdict. One button copies every verdict as text.

  The whole take's melody is at the top, per reading, and the page explains its plot, its
  renderings, how a short gap plays, and what an excursion is.
- **The clips,** in `STEM.review/clips/`, are copies of the recording. When a licence notice sits
  beside the take (`TAKE.license`, as the corpus keeps them), review states it, and the page
  carries it. Otherwise review says so, and to keep the sheet out of git. Either way, keep a
  licence-restricted take's sheet out of git.
- **Nothing is overwritten:** a directory that exists is refused.

**Finding where two readings disagree.** `duet capture disagree` lists the places two readings
of one take read different notes, so they can be listened to without listening through. It reads
two readings that exist; it makes none, so a capture run without it is unchanged:

```sh
duet capture melody idea.m4a --reader rules -o idea-rules      # the second reading, when asked
duet capture disagree idea.m4a --reading rules=idea-rules.capture.duet   # idea.disagree.moments
duet capture review idea.m4a --moments idea.disagree.moments --reading rules=idea-rules.capture.duet
```

In a project, `duet capture melody TAKE --reader rules` makes the second reading beside the
first in `takes/TAKE/`, and `duet capture disagree TAKE` compares the take's two readings, writing
`takes/TAKE/TAKE.disagree.moments`.

- **A place** is a stretch between the readings' seams (frames where no note of either is
  sounding across) whose keys differ. Two notes sound together when at least half of the shorter
  overlaps the longer. Each note of a place is one kind, the first word of its label:
  - `split`: the other reader read it as several notes, a candidate ornament or a slide read as
    notes. The label says whether the note's own key is among its pieces;
  - `key`: one note against one, on another key;
  - `only`: one reader reads a note where the other reads none;
  - `other`: anything else, listed so nothing is dropped.
- **Stretches of the same keys are no place,** whatever their boundaries; standard output counts
  those whose boundaries differ by more than 30 ms, and by how much at most.
- **The moments file** is `review`'s: each place's stretch with 0.15 s either side, under a
  comment holding both readings' notes there. When nothing is found, nothing is written.
- **Refused before anything is written:** readings of different takes (by `take.digest`), a
  reading that states no take, readings on different tunings, a name given twice, and a moments
  file that exists.

**Correcting a capture.** Edit the ABC text, which is what it is for, or a rhythm's grid with
the `duet drums` commands, which read the `.grid.duet` by its envelope. To fix an
estimate, run again with `--tempo`, `--meter`, `--downbeat` or `--key` (add `-o` to keep the
first). Do not fix a wrong key by editing `K:` in the ABC: that changes every pitch written, not
only the spelling. Re-run with `--key`, which changes spelling alone.

**Not in this version.** Chords and polyphony, live input, telling tap timbres apart, and a
tempo that changes within a take (drift is reported in the analysis, not corrected).

**The reference corpus.** `crates/duet-capture/corpus` holds the recordings the capture
tests are measured against, each with a hand-checked transcription. Its
[README](crates/duet-capture/corpus/README.md) says how to add a take.

## Marks: `duet mark`, `duet marks`, `duet reply` and `duet move`

A mark points at a span of a take and says something about it, so the other party, the owner or
Claude, finds it in the same place and answers there. The command names are working names.

```sh
duet mark wayfaring 8.80 9.45 "the HMM hears only a scoop here"   # prints the mark's id
duet mark wayfaring 8.80 9.45 "C3?" --note hmm:328876:54 --to owner --option C3 --option scoop
duet marks wayfaring                                               # every mark, with its thread
duet reply wayfaring 01a24d2a-239a "a C3, sung low"                # an id, or enough of its start
duet move wayfaring 01a24d2a-239a 8.70 9.45 "it starts earlier"
duet mark take.flac 0.5 1.25 "outside a project"                   # beside the take: take.marks.duet.jsonl
```

- **The marks live in a stream beside the take,** a `marks` 1.0 `.duet.jsonl`:
  `takes/<take>/<take>.marks.duet.jsonl` in a project, `STEM.marks.duet.jsonl` outside one (`-o
  STEM` names the stem a take was captured to). Each line is a `mark`, a `reply` or a `move`,
  with its id, when it was written and who wrote it (`owner`, `claude` when `CLAUDECODE=1`, or
  what `DUET_ACTOR` names). Nothing in it is ever rewritten, so a move keeps the span it
  replaced, and a line of a kind this duet does not know is kept and stated.
- **A mark says what it points at.** The stream's first line names the take's digest. A mark about
  a reading (`--reading LABEL`, or the reading a `--note` is in) names that reading's digest, the
  FNV-1a of its `reading` as a comp names a variant's. `duet marks` says when the take or a
  reading has changed since a mark was made, and a new mark or move on a take that has changed is
  refused, naming both digests.
- **Two writers at once lose nothing.** Each append takes a lock on the stream's file, as the
  journal's writer does, and a line left half-written by a crash is cut by the next one.
- **A mark never changes the material.** Nothing reads a mark into a take, a reading or the notes,
  and marks are not journal events: a mark changes the take's marks stream and no other file.
- **Not in this version:** hearing a marked span (`play` and `compare` do not take a mark's id
  yet), and `capture disagree` and `capture review`, which still write and read moments files.

## The journal

A project's journal is the shared, ordered account of what the owner and Claude did and asked of
each other. Its entries are events (`ask.asked`, `ask.answered`, `doc.written`, …), one per line.
It is an **index**, `journal.duet.jsonl`, over **segments**, `journal.<stamp>.duet.jsonl`:
- each index line opens a segment and closes the one before it;
- a new segment starts when the current one reaches 1 MiB. The size is `[journal] segment-size`
  in `duet.toml`, read once a command writes the journal; nothing writes one yet.
- a closing line lists the songs and parts its segment concerns, each by its id with its name
  beside it, so a song renamed since is still found by its id.

A song's status lives in its `song.duet`, and the journal records each change: `duet song status`
journals a `song.status-set`, and `duet song snapshot` a `snapshot.taken`. Replay folds the moves through the same state machine, leniently:
after a merge, the first move in order stands and the check lists the other.

Each event kind versions on its own, so an entry this duet does not read, of a newer duet's event,
is kept as it is and stated, never refused. The design is
[`docs/superpowers/specs/2026-11-17-bus-design.md`](docs/superpowers/specs/2026-11-17-bus-design.md),
"The journal's index and segments".

```sh
duet journal show    # every entry: its segment and seq, when, who, the event and its body
duet journal check   # what this duet keeps unread, what replay skips, and every song whose
                     # song.duet disagrees with the journal on its status, naming both and
                     # changing neither; exits 1 if anything is wrong
```

Both read the project in the working directory, or the root or `journal.duet.jsonl` given.
Neither writes.

## Configuration

`duet` reads `duet.toml` and `duet.local.toml` from two places, each file over the ones
before it:

1. the user config directory: `~/.config/duet` on macOS and Linux (or `$XDG_CONFIG_HOME/duet`),
   `%APPDATA%\duet\config` on Windows, or whatever `DUET_CONFIG_DIR` names
2. a project's `.duet/` directory: the nearest one from the working directory up

```toml
[part]
end = { round-up = 4 }   # or "last-bar", the built-in

[play]
soundfont = "GeneralUser.sf2"   # for duet play; a relative path is this file's directory's

[lanes.shaker-2]         # a new lane: it needs a key; it goes in the "other" group
key = 82
aliases = ["sh2"]

[lanes.kick]             # a gm lane: only the fields given change
aliases = ["bd", "boom"]
```

- **`[part] end`** is the end a part that names none gets when a file is written.
  `"last-bar"` is the bar line after the last bar holding a note or control. `{ round-up = 4 }`
  carries that on to the next multiple of 4 bars. The end is always written into the file, so
  someone with other defaults reads the same part.
- **`[play] soundfont`** is the SoundFont `duet play` sounds parts with, over the installed
  one. `--soundfont` is over both.
- **`[lanes.<name>]`** adds a lane to the `gm` map, or changes one. The fields are `key`,
  `group` (one of the map's groups, or `other`) and `aliases`. A file never removes a
  built-in lane, so one that would put two lanes on one key is refused: move the other lane
  too. Each file must leave a valid map.
- **Config lanes are for reading.** A `.drums` row may use a lane or alias config adds, and
  `duet drums read` names notes by the configured keys. Written `.drums` files never depend on
  config: they say `map gm` and carry a `lane` line for every lane the built-in map does not
  name on that key, so they read the same with no config at all.
- **`map gm` is General MIDI on every machine.** When reading `.drums` text, a config that
  moves a gm lane's key or group does not apply: `kick` is still 36 there. The move still
  applies to `duet drums read`, where it describes your kit. `duet` says on standard error
  when a moved key doesn't apply, and `duet config show` lists it. A file's own `lane` line
  still moves a lane.
- A file that breaks a rule (bad TOML, a field `duet` does not know, two lanes on one key)
  is refused, naming the file and the rule.

```sh
duet config path   # the directories, and each file in the order it is read
duet config show   # the merged config as a duet.toml, each value with where it came from
```

## Development

Builds on the latest stable Rust (1.100 or later, edition 2024). On Linux, `duet play`'s
audio and MIDI crates need the ALSA headers: `apt install libasound2-dev pkg-config` (or your
distribution's package).

The tests run under [cargo-nextest](https://nexte.st) (`cargo install cargo-nextest --locked`,
or `mise use cargo:cargo-nextest`), configured in `.config/nextest.toml`. nextest does not run
doctests, so `cargo test --doc` runs them:

```sh
cargo nextest run --locked
cargo test --locked --doc
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all --check
```

`cargo test --locked` still runs everything, one test binary at a time.

Releasing (crates.io, the tag and the GitHub Release) runs through `cargo make` and is described
in [RELEASING.md](RELEASING.md).

Beyond cargo, a developer's machine wants a few things CI does not. mise cannot install
abcmidi or FluidSynth (neither has a registry entry), so they are in the `Brewfile`:

```sh
scripts/dev-setup.sh                 # brew bundle, then fetch the pinned SoundFont
scripts/fetch-soundfont.sh           # just the SoundFont, to duet's data directory
scripts/port-check.sh                # duet play --port to FluidSynth, then check what arrived
scripts/port-check.sh --interrupt 4  # the same, with Ctrl-C after 4 seconds
scripts/capture-fixtures.sh [fixtures|corpus|all]   # regenerate duet-capture's audio (macOS)
```

- **The SoundFont** is the one duet's installer will fetch, pinned in `scripts/soundfont.env`
  by commit and sha256: GeneralUser GS 2.0.3. It is never committed. `fetch-soundfont.sh` puts
  it at `default.sf2` in the data directory, so `duet play` sounds with no flags. It keeps a
  file already there with that sha256, and refuses to overwrite any other.
- **`port-check.sh`** (macOS) starts FluidSynth as a CoreMIDI port, sounding what it receives
  through the speakers and logging every event, then plays a part to it with `--port`.
  Played to the end, it passes when every note arrived and no key is left on. Interrupted, it
  passes when duet says it stopped, its last messages reset every channel it used (sustain
  off, all notes off), and no key is left on. This is the only check of `--port` against a
  real port; CI can't open one.
- **`capture-fixtures.sh`** regenerates the generated audio duet-capture's tests use: `fixtures`
  is the decode tests' one-second tones in each format, `corpus` the reference corpus's
  synthetic takes (the default), `all` both. Its encoders (`lame`, `flac`, `vorbis-tools`) are
  in the `Brewfile`; the AAC and HE-AAC files use macOS's own `afconvert`. CI uses the committed
  files, so run it only to change them. It deletes only the files it generates (its
  `generated_fixtures` list), so a fixture committed by hand survives a regeneration;
  `scripts/test-capture-fixtures.sh` shows it, with fake encoders, in CI's gate.
- **`ffmpeg`**, also in the `Brewfile`, is for converting recordings to a format capture reads.
- The Brewfile installs each tool's current version. The abc2midi oracle checks its own
  version against the corpus manifest.

CI also runs `cargo deny`, `cargo audit`, rustdoc with `-D warnings`, a build on the declared
`rust-version`, and the checks for the tasker-systems
[conventions](https://github.com/tasker-systems/conventions) baseline this repository is pinned to
(see [CLAUDE.md](CLAUDE.md) and `.conventions/`).

The round-trip tests in `crates/duet-midi/tests` generate MIDI files with humanized timing,
sustain pedal, pitch bend, tempo and meter changes (including one in the middle of a bar),
overlapping notes, and a format 0 file with several channels, at 96, 384, 480 and 960 ticks
per quarter, and check every kept event survives MIDI to text to MIDI unchanged. Those in
`crates/duet-drums/tests` generate drum grids in several meters (with a change of meter),
grids and resolutions, with any velocity, ending in empty bars or inside a bar, and check
grid → part → grid, through MIDI and drum-grid documents, and the text form all round-trip
unchanged. Every part the MIDI tests build also round-trips through a part document.
`crates/duet-schemas/tests/schemas.rs` is the schema gate. Each kind's JSON Schema, and the
envelope's, is generated from the Rust types and committed under `crates/duet-schemas/schemas/`,
with an example document beside it. The gate fails when a committed schema's shape differs from
the code at the same version (bump the kind's version), and asks only to regenerate when its
descriptions alone changed. Every committed example must still read, and validate against its
schema. The journal's events are gated the same way, each under
`schemas/journal/events/<event>/`, at its own version. To write a new or regenerated schema:

```sh
DUET_BLESS_SCHEMAS=1 cargo test -p duet-schemas
```

`crates/duet-dsp` is the analysis behind `duet capture`, tested on synthesized signals and on
a committed pYIN reading. `crates/duet-capture` decodes and assembles around it; its tests
decode a one-second tone in every format it reads and run the reference corpus through the
pipeline.
`crates/duet-abc/corpus` holds our own ABC tunes, MIT, one per construct the subset reads
plus six whole tunes, each with committed recordings of abc2midi's reading of it and of the
ABC our writer makes from it. CI compares our reading with those recordings
(`crates/duet-abc/tests/oracle.rs`). It never runs abc2midi. On a developer's machine, the
`oracle` feature also runs abc2midi and checks the recordings still match it:

```sh
brew install abcmidi                               # the version in corpus/manifest.toml
cargo test -p duet-abc --features oracle           # fails on any other abc2midi version
DUET_ABC_RECORD=1 cargo test -p duet-abc --features oracle recordings_match_live_abc2midi
```

The last line re-records, for a new corpus tune or a writer change; review its diff. When
our reading disagrees with a recording, re-recording is not the fix: either our reading of
the standard is wrong and is fixed, or abc2midi differs from the standard and the
difference is listed in the manifest with its reason. mise cannot pin abcmidi (no registry
entry, and the project publishes no release binaries), so Homebrew installs it and the
oracle checks its version against the manifest.

`crates/duet-e2e` holds the tests that drive the `duet` binary end to end. It is never
published. Each test run builds the binary with `cargo build -p duet-cli --bin duet` and runs
what that build reports, so a test never runs a stale binary (set `DUET_E2E_BIN` to run
another, such as one built from `main`). Under nextest the build runs once, before the tests,
in `scripts/nextest-duet-bin.sh`. Its `golden/` holds what `duet` wrote from the
samples before a part could name an end, and a test checks that every file written now holds
the same music, event for event, and differs only by stating its end. CI runs it again, with
duet-cli's tests, under the hostile config in `crates/duet-e2e/hostile`, so no test reads a
developer's own config.

### The roadmap snapshot

`tools/roadmap/snapshot.sh` draws duet's roadmap from the Temper records. It is a tool for this
repository's own work, and touches no music code. It reads through the `temper` CLI on your
`PATH`, so it needs `jq` and a `temper` login that can read `+making-music/duet-dev` and
`+making-music/duet-dev-workflows`:

```bash
tools/roadmap/snapshot.sh --dry-run
```

`--dry-run` prints the snapshot. Without it, the script creates a new `research` resource in
`+making-music/duet-dev`, tagged `roadmap-snapshot`, and writes nothing else: it never updates an
older snapshot. Each snapshot places every open goal in Now, Next or Later by its unfinished
work, counts that work, groups goals by workstream, says what it leaves out, and ends with the
recipe it was drawn by (`tools/roadmap/recipe.md`: the baseline's ROAD rules, read through the
term mapping in `CLAUDE.md`). The rule itself is a jq filter, `tools/roadmap/roadmap.jq`. If any
read fails or comes back truncated, the script says which, exits non-zero and writes nothing.
`tools/roadmap/test.sh` checks it against fixed records in `tools/roadmap/fixture`, with no
network; CI runs it in the `gate` job.

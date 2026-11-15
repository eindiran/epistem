# epistem design

epistem is a store of project knowledge written by and for coding agents. It lives in
the repository next to the code and is separate from human documentation. Each record
states one claim, the evidence for it, where each piece of evidence came from, and how
sure the writer is, so that a later agent can tell what to rely on and how to recheck
it.

Implemented as `epistem` 0.1.0 in this repository. `README.md` covers installation and
use, and `documentation/hooks.md` covers running the check from hooks and CI. Each item
is marked:

- `Decided`: settled
- `Proposed`: a default that has not been reviewed. It is built as written here

Background and measurements are in the `agent-docs` repository: `research/prior-art.md`
and `eval/README.md`.

## Terms

| Term | Meaning |
| --- | --- |
| Store | The records and artifacts of one repository |
| Record | One file holding one claim, its stems, and a confidence |
| Stem | One piece of evidence for a claim |
| Provenance | Where a stem came from. Each stem has exactly one |
| Confidence | The writer's judgment of how sure the claim is |
| Artifact | Evidence that cannot be kept as text, stored with git-annex |

## Overview

```mermaid
flowchart LR
    subgraph repo["Repository (git)"]
        block["AGENTS.md: epistem block"]
        records["epistem/*.md records"]
        links["epistem/.artifacts/ (annex symlinks)"]
        code["Code and data"]
    end
    remotes[("git-annex remotes")]
    agent["Coding agent"]
    cli["epistem CLI"]
    hook["pre-commit and CI"]

    block -->|"index lists"| records
    records -->|"source stems quote"| code
    records -->|"stems cite path and key"| links
    links -->|"git annex get"| remotes
    agent -->|"reads"| block
    agent -->|"reads and edits"| records
    agent -->|"new, artifact add, artifact get"| cli
    cli -->|"wraps git-annex"| links
    cli -->|"regenerates index"| block
    hook -->|"epistem check"| records
```

| Part | Role | Status |
| --- | --- | --- |
| Records | Text files in git, changed in the same commit as the code they describe | Decided |
| Artifacts | Binary evidence in git-annex under `.artifacts/` | Decided |
| `AGENTS.md` block | Always-loaded text: precedence sentence, write gate, index of records | Proposed |
| `epistem` CLI | Lints the store and adds and fetches artifacts. Written in Rust 1.100 | Decided |
| Reading without the CLI | A record is readable with file tools alone, so a harness without the binary can still use the store | Proposed |

## Layout

```
<repo>/
├── AGENTS.md                      holds the generated epistem block
└── epistem/
    ├── <record-id>.md             one record per file
    └── .artifacts/
        └── <record-id>/<file>     annexed, locked
```

| Choice | Reason | Status |
| --- | --- | --- |
| Artifacts in a dot directory, `.artifacts/` | `rg` and `fd` skip it by default, so searches return records and not binaries | Decided |
| Records in a visible directory | The same tools find them by default | Decided |
| Directory named `epistem/` at the repository root | Matches the tool | Proposed |
| Artifacts grouped by record id | A record's evidence is found without reading its stems | Proposed |
| One store per repository | Loading of nested `AGENTS.md` files is not measured | Proposed |

## Record

A record is a Markdown file with TOML front matter between `+++` lines. The body states
the claim in its first paragraph, then the reason for the confidence, then anything a
reader needs to interpret the stems. A record states one claim. A second finding gets a
second record, so that each claim has its own evidence, confidence, and recheck.

```markdown
+++
id = "sleep-current-rev-b"
topic = "sleep current of the rev B board"
confidence = "medium"
recheck = "Measure VBAT current in System OFF with the power profiler, 60 s average."

[[stem]]
provenance = "document"
title = "XYZ1234 product specification"
revision = "1.8"
locator = "section 5.2.1"
quote = "System OFF current, no RAM retention: 0.4 uA (typ)"
observed = "2026-11-14"

[[stem]]
provenance = "measurement"
instrument = "PPK2, source meter mode, 3.0 V"
method = "Board in System OFF, debugger detached, 60 s average"
value = "1.9 uA"
uncertainty = "+/- 0.2 uA, instrument resolution"
samples = 1
by = "human"
observed = "2026-11-14"
artifact = ".artifacts/sleep-current-rev-b/system-off.ppk2"
key = "SHA256E-s48213--<sha256>.ppk2"
+++

The rev B board draws about 1.9 uA in System OFF, 1.5 uA above the SoC's typical figure.

Confidence is medium: one board and one run, and the regulator's quiescent current was
not measured separately.
```

The part number and values in the example are invented.

| Field | Meaning | Status |
| --- | --- | --- |
| `id` | Slug, equal to the file name without `.md`: lowercase letters and digits in groups joined by single hyphens | Proposed |
| `topic` | What the record is about, in one line. It is the record's line in the index | Proposed |
| `confidence` | See [Confidence](#confidence) | Decided |
| `assessed` | Optional. The day the writer last judged `confidence` against the stems, as `YYYY-MM-DD`. See [Confidence](#confidence) | Proposed. That it is optional is Decided |
| `recheck` | A command or procedure that would confirm or refute the claim | Proposed |
| `[[stem]]` | Zero or more stems | Decided |

`id`, `topic`, `confidence`, and `recheck` are required and may not be empty. The body
is required. `assessed` may be left out. A field name that is not in this table is an
error. `Proposed`.

TOML is used because the `toml` crate is maintained and strict. One file per record keeps
concurrent writers on different branches from conflicting unless they edit the same
record. Both are `Proposed`.

## Stems and provenance

Each stem has one provenance. A record with several stems can rest on several
provenances. `Decided`.

The provenances are decided. The value names, required fields, and staleness rules below
are `Proposed`.

| `provenance` | Source | Required fields | Goes stale when |
| --- | --- | --- | --- |
| `message` | Slack, email, IRC, or something a person said in the session | `who`, `where`, `quote`, `observed`, `expires` | The person or policy changes |
| `post` | A bug report, forum thread, or blog post found by search | `url`, `quote`, `observed`, `expires` | An upstream fix or a new version |
| `document` | Documentation, a spec, a datasheet, a safety data sheet, a paper | `title`, `revision`, `locator`, `quote`, `observed` | A new revision |
| `source` | A direct read of code or data in the repository | `path`, and `quote` or `sha256` | The quote leaves the file, or the hash changes |
| `command` | Output of a command, tool, or script | `run`, `output`, `observed`, `expires` | The expiry date passes, or the environment changes |
| `measurement` | A measurement by an agent or a person | `instrument`, `method`, `value`, `uncertainty`, `samples`, `by`, `observed` | The hardware or firmware revision changes |
| `record` | An inference from another record | `id` of the premise | The premise changes |

- A hypothesis is a record with no stems. The tool can then compute that a record is a
  hypothesis, and a guess cannot be given another label without evidence being added.
  The alternative is a stem whose provenance is `hypothesis`. `Proposed`.
- A record is supported only when it is grounded: it has at least one stem, and every
  record that its `record` stems name is grounded. A record that is not grounded is a
  hypothesis. So a record inferred from a hypothesis is a hypothesis, and so are records
  that cite only each other or themselves. Otherwise a second record citing a guess
  would make the guess count as support. `Proposed`.
- Any stem may also carry `artifact` and `key`, which are given together. See
  [Artifacts](#artifacts).
- A `quote` is verbatim. A `source` stem uses `sha256` in place of `quote` for a file
  that cannot be quoted, such as a binary or a CAD export. A stem with both is checked
  against both.
- `epistem check` compares a `source` quote with its file after collapsing each run of
  whitespace to one space, so reindenting or rewrapping the file does not break the
  quote. `Proposed`.
- `output` is an excerpt with a line limit. The command in `run` regenerates the rest.
  No number is set for the limit and it is not enforced. The record size limit in
  [Budget](#budget) bounds it.
- `run` is one command: the exact command line that printed `output`, written so that
  it can be run again. Nothing in it is shortened, and a description does not stand in
  for it, since a `run` that cannot be run again cannot be rechecked. A method with
  several steps, or a command too long for one line, goes in a script committed to the
  repository, and `run` is the command that runs it. The script prints the lines that
  `output` quotes, with values that differ between runs masked, so a recheck is one
  command and a comparison. A sequence of steps described in prose cannot be rerun as
  written. `Proposed`.
- epistem never runs the command in `run`. The writer runs it and gives epistem the
  output on standard input, both when the stem is added and when it is rechecked. An
  agent's harness shows the commands the agent runs and can refuse them. A tool that
  ran whatever a record's `run` field holds would run those commands under its own
  name, where the harness does not see them. `Proposed`.
- There is no ordering of provenances. A datasheet outranks a measurement for a rated
  limit, and a measurement outranks a datasheet for what one board does.
- A one-step inference is not worth a record. A `record` stem is for a conclusion that
  rests on several findings, such as a root cause.

Field values. `Proposed`.

| Field | Value |
| --- | --- |
| `observed`, `expires` | A date as `YYYY-MM-DD`, in a string or as a bare TOML date. A stem is valid through its `expires` date. `expires` may not be before the stem's `observed`. `epistem check` rejects an `observed` more than one day after today |
| `assessed`, on the record | When present, a date in the same form. `epistem check` rejects one more than one day after today, and one that is before the `observed` of a stem |
| `samples` | An integer of at least 1 |
| `sha256` | 64 hexadecimal characters, in either case |
| `path` | Relative to the repository root, with no `..` component, and not inside the store directory. `epistem check` also rejects a path inside `.git/`, a path that git ignores, and a path behind a symbolic link that leaves the repository, since no commit can hold those. It rejects a path that differs from the file's name in letter case, which opens the file on macOS and names no file on Linux. The finding gives the name from the directory listing, and the file is not read under the cited one |
| `artifact` | Relative to the store directory, under `.artifacts/` |
| Every other field | A string that is not empty |

- A stem may also carry a field that the provenance table lists for another provenance,
  so any stem can have `expires`. Any other field name is an error, so a misspelled
  `expires` is reported.
- `epistem new` writes an `expires` date 30 days after `observed` for the provenances
  that require one. 30 days is the period the eval used for command output.
- A `source` stem may not cite a file in the store. A stem that quotes its own record
  always finds the quote, so it would never go stale. A record is cited with a `record`
  stem and an artifact with `artifact` and `key`.
- The one day allowed on `observed` covers a writer whose time zone is a day ahead of
  the machine that runs the check.

## Confidence

Every record carries a writer-assigned `confidence`, updated when the record is
promoted. `Decided`.

| Detail | Status |
| --- | --- |
| Values `low`, `medium`, `high` | Proposed |
| Described to the writer as "how sure you are that the claim is true today" | Proposed |
| No rule ties the value to the provenances of the stems | Proposed |
| The body states the reason for the value, at every level | Proposed |
| `assessed` is optional | Decided |
| `assessed` is the day the writer last judged the value against the stems. `epistem new` does not write it | Proposed |
| `epistem check` fails a record that has `assessed` when it is before the `observed` of one of its stems. A stem dated after today is left out of this, since it is an error of its own | Proposed |
| A record whose stems differ from the record at `--base`, by default `HEAD`, while `confidence` and `assessed` are both as they were is an error in `epistem check` | Decided |
| Adding `assessed` to a record that had none is a change. Reordering stems is not. A record that is not in the base has nothing to compare with | Proposed |
| A stem that differs from the base only in `observed` and `expires` has not changed. A recheck that finds the same output or quote moves those dates and confirms what the stem said | Proposed |
| `epistem stem refresh` sets `assessed` to today when it finds the evidence unchanged and the record has the field. The tool then writes a judgment date, on the ground that the same evidence supports the same judgment | Proposed |
| `epistem new` writes no default value. `confidence` stays empty, and fails the check, until the writer sets it | Proposed |

The first three match the wording the eval used, which produced labels that tracked the
evidence on both models tested. Requiring a reason only below `high` would make `high`
the cheapest value to write. The comparison with the base exists because agents that
rewrote a stale record in the eval left its `confidence` untouched in 9 of 9 cases. It
is an error because a warning does not stop a commit and is not given to an agent by a
hook, which left the rule that confidence follows the evidence advisory.

A recheck that confirms a record replaces its stems and leaves the value as it is.
`assessed` is how the writer says that the value was judged again: adding the field, or
setting it to a new day, clears the error. A record that never needed that has no
reason to carry the field, so it is optional. For a record that has it,
`confidence-outdated` needs no comparison with another revision, so it also works where
there is no base to compare with. A `source` or `record` stem has no `observed`, so for
those only the comparison with the base applies.

A measurement states its uncertainty in the stem (`uncertainty`, `samples`,
`instrument`). `confidence` does not replace that.

## Lifecycle

```mermaid
flowchart TD
    start(["Finding passes the write gate"])
    hyp["Hypothesis: no stems, or not grounded"]
    sup["Supported: grounded, with current stems"]
    stale["Needs recheck"]
    gone(["Deleted"])

    start -->|"written without evidence"| hyp
    start -->|"written with stems"| sup
    hyp -->|"stem added (promotion)"| sup
    hyp -->|"refuted"| gone
    sup -->|"quote gone, stem expired, or premise changed"| stale
    stale -->|"rechecked, stems and confidence rewritten"| sup
    stale -->|"no longer true or needed"| gone
```

| Rule | Status |
| --- | --- |
| A record can be promoted from one provenance to another, and its confidence is updated then | Decided |
| Promotion is adding or replacing stems | Proposed |
| No status is stored. "Needs recheck" is computed by `epistem check` from the stems | Proposed |
| A record that is no longer true is rewritten in place or deleted. Git history is the archive | Proposed |
| A dead end worth keeping is written as a current fact about what fails | Proposed |
| An agent that rechecks a record and finds it wrong corrects it in the same change | Proposed |

`epistem list` and `epistem show` print the computed state. `Proposed`.

| State | Computed when |
| --- | --- |
| `needs-recheck` | A `source` stem's quote is gone or its hash differs, a stem is past `expires`, or a `record` stem's premise is missing, invalid, or `needs-recheck` |
| `hypothesis` | The record does not need a recheck and is not grounded: it has no stems, or a `record` stem names a hypothesis or leads back to the record itself |
| `supported` | The record is grounded and no stem is stale |
| `invalid` | The file is not a well-formed record |

- Grounded is defined under [Stems and provenance](#stems-and-provenance). It is
  computed as a least fixed point: no record starts grounded, and records are added
  until none qualifies. Records that cite only each other never qualify.
- `epistem show` gives the reason, such as "record `guess` is a hypothesis" or "the
  record cites itself".
- A premise whose text changed while it stayed `supported` is not detected. A `record`
  stem holds only the premise's id, so there is nothing to compare the premise against.

## Artifacts

Evidence that cannot be kept as text is stored with git-annex. Its path and key are in
git with the records, and the bytes are in annex remotes. All of this section is
`Decided` unless marked.

- Artifacts stay locked. A locked file whose content is absent is a dangling symlink and
  fails to open. An unlocked one becomes pointer text that reads like content.
- A stem cites the artifact's path and its annex key, which has the form
  `SHA256E-s<size>--<sha256>.<ext>`.
- git-annex adds a file under a dot directory to git as an ordinary blob unless
  `annex.dotfiles` is true. A store sets it for every clone.
- A remote whose address is private is created with `--private`, which keeps its
  configuration and location log off the pushed `git-annex` branch. Each clone then
  sets that remote up itself.
- The minimum git-annex version is 10.20261026, which fixes CVE-2026-112818.
- A record keeps a text reading of each artifact: the values taken from it and how they
  were derived. An agent that cannot reach the remotes cannot fetch the bytes, and
  vendor formats are not readable without their tools.
- `epistem artifact add` copies a file from outside the store and leaves the original in
  place. It passes `--backend=SHA256E`, `--force-large`, and `annex.addunlocked=false`
  to `git annex add`, so the clone's settings cannot change the key form, send a small
  file to git, or add the file unlocked. `Proposed`.
- On Linux every git-annex process is run with `LC_ALL=C.UTF-8`. git-annex decodes file
  names by the locale, and under one that is not UTF-8 `git annex add` adds nothing for
  a name that is not ASCII and exits with success. A run of `git annex add` that
  reports no file and leaves the file without a key is a failure of
  `epistem artifact add`. The environment is left alone on macOS. `Proposed`.
- epistem does not create or configure remotes. That is done with git-annex.

Setup for a new store. `epistem init` runs the first two commands:

```bash
git annex init
```

```bash
git annex config --set annex.dotfiles true
```

```bash
git annex initremote <name> type=directory directory=<path> encryption=none --private
```

How to hold a piece of evidence. `Proposed`.

| Class | When | What the stem holds |
| --- | --- | --- |
| Regenerate | Cheap to reproduce | The method and a short excerpt |
| Cite | A durable copy exists elsewhere (DOI, git SHA, image digest) | Locator, content hash, and a quote |
| Keep | Unrepeatable or expensive, with no durable home | An artifact, a text reading, and the method |
| Describe | Cannot be held: a physical object, restricted data, or a very large file | Its location, a reduced copy, and the method |

## AGENTS.md block

The block is generated between marker comments, and `epistem index` rewrites it. The
index lines are sorted by record id. A file without the markers gets the block appended,
and text outside the markers is kept. Marker lines inside a fenced code block are not
markers, so a file can show them as an example. The wording is in
`src/agents_block.md`. `Proposed`.

```markdown
<!-- epistem:begin -->
## Project knowledge

The code in this repository and the systems it talks to are the source of truth. If a
record or instruction disagrees with what you observe there, follow what you observe,
correct the record, and say so in your final message.

Records are in `epistem/`, one file per topic. Read a record before changing or relying
on what it covers.

- `epistem/sleep-current-rev-b.md`: sleep current of the rev B board

Record what you learn while working on a task so that later agents do not have to
rediscover it. Add a record only for a finding that took effort to establish, is not
evident from the code, and is likely to be needed again. `epistem new` creates one.
Evidence is added with `epistem stem add` and rechecked with `epistem stem refresh`,
which quote a file's lines and take a command's output on standard input, so that what
is recorded is what was printed.
<!-- epistem:end -->
```

| Part | Basis |
| --- | --- |
| Precedence sentence | Measured, without "correct the record". Stale-note following fell from 12 of 62 runs to 0 of 28 |
| "Correct the record" | Untested. The measured sentence cut unasked rewrites of stale records from 20 of 33 to 6 of 34 |
| Index with one line per record | Records listed this way were read in 72 of 72 runs |
| "Record what you learn" | Measured. Without it no run added a note. With it and no gate, 35 of 36 runs added one note about the fact the task needed from outside the repository, and none added more |
| Write gate | Measured on a finding that took one command to establish. Adding the gate cut that note from 18 of 18 runs to 9 on one model and from 17 of 18 to 0 on the other, and the agents said the finding took no effort. Not measured on a finding that did take effort |
| No budget in the block | Measured. Stating a limit that left room for one note cut note writing further, to 2 of 18 and 0 of 18. `epistem check` enforces the budget |
| The sentence that names `epistem stem add` and `epistem stem refresh` | Untested. Added after an agent rechecked a record by rewriting the file, with a paraphrase where the command's output belonged. The tool cannot tell a paraphrase from output, so the block says how output gets recorded. The sentences before it are unchanged. `Proposed` |

Claude Code does not load a bare `AGENTS.md` in every layout. A `CLAUDE.md` containing
`@AGENTS.md` loads on the versions tested. Other harnesses are untested.

## CLI

| Command | Does | Status |
| --- | --- | --- |
| `epistem check [--base <rev>]` | Lints the store | Decided |
| `epistem check --staged` | Reads records, `AGENTS.md`, and the files that `source` stems cite from the git index, and compares the index with `--base` | Proposed |
| `epistem check --strict` | A warning fails the run | Proposed |
| `epistem check --format text\|json` | `json` prints one object with `findings`, `errors`, and `warnings`. Each finding has `severity`, `check`, `location`, and `message` | Proposed |
| `epistem check --agent-hook` | For agent harness hooks. A failing run prints on standard error and exits with 2, and a passing run prints nothing | Proposed |
| `epistem hook install`, `epistem hook remove` | Adds a marked block that runs `epistem check --staged` to the git pre-commit hook, or removes it | Proposed |
| `epistem artifact add <file> [--record <id>]` | Annexes a file under `.artifacts/<id>/` and prints its path and key as the `artifact` and `key` lines of a stem. `--record` is not needed for a file already at that path | Decided |
| `epistem artifact add --stem <n>` | Also writes the two lines into that stem of the record. Adding content that is already annexed at that path succeeds and prints the same lines | Proposed |
| `epistem artifact get <path>` | Fetches an artifact's content from a remote and prints the file's absolute path | Decided |
| `epistem index` | Regenerates the `AGENTS.md` block | Proposed |
| `epistem init` | Creates the directory, initializes git-annex, sets `annex.dotfiles`, writes the `AGENTS.md` block | Proposed |
| `epistem new <id> --topic <text> --confidence <value> --recheck <text> --claim <text> [--reason <text>]` | Creates a record and regenerates the `AGENTS.md` block. `--claim` and `--reason` write the body. The three options are required, and one that is missing is a usage error before any file exists | Proposed |
| `epistem new <id> --topic <text> --draft [--stem <provenance>]...` | Writes a skeleton: what was not given is left empty for the writer, and `--stem` adds a stem with its required fields empty | Proposed |
| `epistem stem add <id> <provenance> [name=value]...` | Adds a stem with those fields. For a `source` stem, `lines=<n>-<m>` quotes lines of the file and `sha256=auto` computes its digest. A `command` stem reads its output from standard input | Proposed |
| `epistem stem refresh <id> [<n>] [lines=<n>-<m>] [--accept]` | Rechecks a `command` stem against the output on standard input, or a `source` stem against its file | Proposed |
| `epistem assess <id> [--confidence <value>]` | Sets `assessed` to today, and `confidence` when given | Proposed |
| `epistem show <id>`, `epistem list [--state <state>] [--cites <path>]` | Prints records with their computed state. `list` is in record id order. `--state` limits it to one state. `--cites` limits it to records with a `source` stem on that file or an artifact at that path. Nothing is printed when no record passes | Proposed |

Exit codes: 0 on success, 1 when `epistem check` found an error, 2 when a command could
not be carried out. A warning does not change the exit code unless `--strict` is given.
`Proposed`.

The commands that write a record. `Proposed`.

- Writing evidence by hand is where records go wrong: a quote of code needs escapes in
  a TOML basic string, and a missed one makes the file unreadable. `stem add` takes
  `name=value` fields and writes the TOML. Text with a quote or a backslash is written
  as a literal string, and text of several lines as a multi-line literal string.
- `stem add` writes a whole stem or nothing. A stem with a missing or invalid field is
  refused, and the error lists every problem in the words `epistem check` uses.
  `observed` defaults to today, and `expires` to 30 days after `observed` where the
  provenance requires one.
- `stem refresh` compares a `command` stem with the output on standard input, without
  regard to whitespace at the end. The same output moves `observed` to today and
  `expires` to keep the period the stem had. Different output is shown as a diff and
  changes nothing unless `--accept` is given. For a `source` stem, `lines=` quotes the
  file again, and without it the command reports whether the quote or digest still
  matches. `--accept` records a new digest. The exit code is 1 when the evidence
  differs and nothing was recorded. Stems of the other provenances are rechecked by the
  writer.
- A recheck that confirms a record passes `epistem check` with no further edit, since
  dates are not evidence. A recheck that changes the evidence leaves the judgment to
  the writer, and `epistem assess` records it.
- A command that writes a record runs the checks on what it is about to write and
  refuses, with exit code 2 and nothing written, when the store would have an error it
  does not have now: a missing or invalid field, a quote that is not in its file, a
  premise that does not exist, a secret, a record or a store over budget. The message
  lists the findings as `epistem check` prints them, and a secret is named by its line
  and kind only. An error that was there before does not block an unrelated edit.
  `confidence-outdated` does not block either: new evidence is newer than the judgment
  by its nature, and the command says to judge the confidence again. `epistem new
  --draft` skips this, since a draft is unfinished by intent. `epistem new` also reads
  back what it is about to write and refuses a record that does not hold what was given.
- A record id is checked in every command that takes one. An id comes from the command
  line, and one such as `../notes/post` would otherwise be joined into a path outside
  the store. An id with an uppercase letter would open the lowercase record on a file
  system that ignores case.
- Commands that change a record or the block take one lock for the whole store, a file
  in the git directory, and hold it from before they read until after they write. Two
  commands at once would otherwise each write back their own change and lose the
  other's. Output for a `command` stem is read from standard input before the lock is
  taken, since the command that prints it can run for a long time. A file is replaced by
  writing a temporary file beside it and renaming that over it.
- A command that waits for the lock says so on standard error after 2 seconds and names
  the lock file. After 30 seconds, or the number of seconds in `EPISTEM_LOCK_TIMEOUT`,
  it exits with 2. A wait with no message and no limit looks like a hung command to
  whatever started it. `epistem artifact add` takes the lock only to write the stem,
  after git-annex has finished, and reads the record again under it: git-annex can take
  minutes over a large file.
- A rename needs write permission on the directory alone, so a command first tests that
  the file it replaces can be written. A file without write permission is left as it
  is, and the command fails with `cannot write <path>`. `epistem new` tests `AGENTS.md`
  before it creates the record, so that it does not leave a record that the block
  cannot list. The rename breaks a hard link: another name of the file keeps the old
  content.
- A value with a line that is exactly the front matter fence is written on one line
  with `\n` escapes, so that no line of the file ends the front matter early. A file
  with Windows line endings keeps them: every line a command adds ends the same way,
  and text of several lines is written on one line there as well.
- `epistem artifact add` requires the record to exist. An artifact is evidence for a
  record, and without one it would sit in the store with nothing to say what it shows.
- A stem that cites its file by `sha256` alone is rechecked with `--accept`, which
  records the new digest, and `lines=` is refused for it: the writer chose not to quote
  the file, which may not be text.
- These commands change the front matter in place: a value is replaced where it stands
  and a new field or stem is added as new lines. Comments, field order, and the rest of
  the file stay. The result is parsed before it is saved, and a layout the edit did not
  handle, such as stems written as inline tables, is refused with a message to edit the
  file by hand.
- A finding names the command that deals with it: `stem refresh` for an expired
  `command` stem and for a `source` stem that no longer matches, and `assess` for the
  two confidence checks. A front matter that does not parse says to use a literal
  string or `stem add`.
- `epistem new` regenerates the block, so a new record does not start with an
  `index-block` error. `epistem index` is still needed after a record is deleted or its
  `topic` is edited.
- `epistem new` requires `--confidence`, `--recheck`, and `--claim`. A record created
  with one of them missing has an empty field, and the writer then opens the file to
  fill it in, which is the hand editing these commands exist to avoid. `--draft` asks
  for the skeleton.
- An agent meets a stale record in the listing of a session-start hook or in
  `epistem show`, before it has run `epistem check`. The listing for
  `--state needs-recheck` ends with a line that points to `epistem show`, and
  `epistem show` gives each stale stem with the `stem refresh` command for it, in the
  words of the finding.
- When `stem refresh` records evidence that differs, it says that the claim in the body
  was written for the old evidence and has to be read again. `epistem check` passes
  once the confidence is judged, whatever the body says.
- Two rules are stated in the help that an agent reads before it writes, and no check
  enforces them. The help of `epistem new` and of `--claim` says that a record states
  one claim. The help of `epistem stem add` says that `run` is the exact command line,
  not shortened and not described, and that a command too long for one line goes in a
  committed script. In a live run an agent put two findings in one record and wrote a
  `run` with an ellipsis in it.

How `epistem check` behaves where hooks run it. `Proposed`.

- In a staged run, a `source` stem whose file is in the work tree and not in the index
  is reported with the fix, `git add <path>`. A path whose merge is not resolved has no
  staged version to read, so the run stops with exit code 2 and names each such path
  once. A path added with `git add --intent-to-add` is left out, as the commit leaves it
  out. When the store is in the work tree and none of it is staged, the run says so,
  names `git add epistem AGENTS.md`, and exits with 0.
- In a staged run, the block and the records can differ because one was staged without
  the other. `epistem index` then writes nothing, since the block in the work tree is
  current, so the `index-block` finding names what to stage. A record that the staged
  block lists and that is in the work tree and not in the index, as after
  `git add --intent-to-add`, gets `git add epistem/<id>.md`. A block in the work tree
  that matches the staged records gets `git add AGENTS.md`. In every other case the
  finding says to run `epistem index`.
- A staged file of the store whose name is not UTF-8 is not exported, since the name
  cannot be given back to git as text and not every file system can hold it. A record
  file with such a name is a `record-format` finding in both modes.

- A commit records the git index. `--staged` checks that, so an unstaged fix does not
  hide a broken record that is staged, and an untracked draft does not fail a commit it
  is not part of. The files are exported from the index to a temporary directory and
  read there. Only the records, `AGENTS.md`, and the cited files are exported. The
  artifact checks still ask git and git-annex about the repository.
- A repository has no store when it has no `epistem/` directory and no epistem block in
  `AGENTS.md`. `epistem check` says so and exits with 0, so a hook set up for every
  repository passes there.
- `--agent-hook` exits with 2 on a failing run because that is the exit code on which
  the harnesses looked at give a hook's standard error to the model. It reads the
  hook's input from standard input, and when that has `stop_hook_active` set to true a
  failing run exits with 0. The agent was already sent back once, and a store it cannot
  fix must not hold the session open. A directory that is not in a repository passes
  silently. A check that could not run is reported the same way as a failing one. That
  includes a repository that git refuses to use, such as one owned by another user:
  git's own message is printed, and only a directory that is in no repository is taken
  as having no store.
  Because the agent is held only once, the findings of a run that holds it end with a
  line telling it to run `epistem check` again after its fix, since correcting a stem
  raises `confidence-unchanged`. The line is left out when `annex-version` is the only
  failing finding. That finding asks the agent to tell the user, and a line telling it
  to fix the findings would ask it to install packages.
- `epistem hook install` writes its block directly after the hook's interpreter line,
  so an `exit` further down cannot skip it. It refuses a hook file generated by the
  pre-commit framework, which would overwrite the block, and a file that is not an
  executable shell script.

Records are ordered by id wherever several are shown: in `list`, in the index, and in
the findings of `check`. Ordering by file name would put `a.md` after `a-b.md`, because
`.` sorts after `-`. `Proposed`.

Checks made by `epistem check`. The name is printed with each finding.

| Check | Name | Result | Status |
| --- | --- | --- | --- |
| A cited key does not match its file, or the cited file is not an annexed artifact | `artifact-key` | Error | Decided |
| git-annex is older than 10.20261026, or missing, in a store that has artifacts | `annex-version` | Error | Decided |
| An artifact has no known copy | `artifact-copies` | Warning | Decided |
| No stem cites an artifact | `artifact-uncited` | Warning | Proposed |
| A file under `.artifacts/` is tracked as an ordinary blob, or as anything other than a locked annexed file | `artifact-blob` | Error | Proposed |
| A required field for a stem's provenance is missing, or a stem field is invalid, or a `source` stem cites a path that no commit can hold under that name | `stem-field` | Error | Proposed |
| A `source` stem's quote is not in its file, or its hash differs | `source-drift` | Error | Proposed |
| A `record` stem names a record that does not exist | `premise-missing` | Error | Proposed |
| The `AGENTS.md` block differs from what `epistem index` would write | `index-block` | Error | Proposed |
| The store is over budget | `budget` | Error | Proposed |
| A stem is past its `expires` date | `stem-expired` | Warning | Proposed |
| A record's stems changed and neither its `confidence` nor its `assessed` did | `confidence-unchanged` | Error | Decided |
| A record has `assessed`, and it is before the `observed` of one of its stems | `confidence-outdated` | Error | Proposed |
| A record contains something that looks like a secret | `secret` | Error | Proposed |
| A record file is malformed: no front matter, invalid TOML, a missing or invalid record field, an empty body, or a file name that is not UTF-8 | `record-format` | Error | Proposed |
| A Markdown file is in a subdirectory of the store other than `.artifacts/`. Records are read only from the store directory itself | `record-location` | Error | Proposed |
| A temporary file of a command, `.epistem-*.tmp`, is beside `AGENTS.md` or in the store directory | `temporary-file` | Warning in the work tree, error when staged | Proposed |

- git-annex is required only when the store has artifacts: a tracked file under
  `.artifacts/` or a stem that cites one. Such a store fails `annex-version` when
  git-annex is missing or older than the minimum, and an old one is not run on the
  repository. A store without artifacts is checked without asking for git-annex, so the
  older package of a distribution does not fail it. The finding says that installing or
  upgrading is for the person who runs the machine, since its reader may be an agent in
  a hook. That an old git-annex passes a store without artifacts is `Proposed`.
- A command stopped between writing a temporary file and renaming it leaves the file
  behind. In the work tree it is a warning, since a command that is running has one for
  a moment. Staged, it would be committed, so it is an error with
  `git rm --cached <path>` as the fix.
- The secret scan is built in. It matches private key blocks, passwords inside URLs,
  and the token formats of AWS, GitHub, Slack, Google, JSON Web Tokens, and keys with
  an `sk-` prefix. It has no rule for a generic `password = ...` assignment, which a
  `source` quote of configuration code would match, and no way to suppress a finding.
- A URL is not reported when its password part is a placeholder: uppercase letters and
  underscores (`PASSWORD`, `DB_PASSWORD`), text in angle brackets (`<password>`), a
  shell variable (`$NAME` or `${...}`), or only `x` or only `*`. Only the password part
  is looked at, so `USER:hunter2` is still reported.
- `stem-field` also covers stem dates that cannot be right: an `expires` before
  `observed`, and an `observed` more than one day after today. `record-format` covers
  an `assessed` more than one day after today.
- When git-annex fails, the error gives the first line it printed on standard error.
  The lines after it are an exception report of the same failure.
- `index-block` is not evaluated while a record has no usable `topic`. That record
  already fails `record-format`.

A quote that is gone fails the commit so that the agent making the change rechecks the
record in that change. An expired stem only warns, because a date passing is unrelated
to the commit being checked.

## Budget

`Proposed`. The numbers are placeholders. `epistem check` enforces them, and the
`AGENTS.md` block does not state them.

- At most 40 records in a store
- At most 4 KB (4096 bytes) per record file
- At most 80 characters in a record's `topic`. The limit is on the topic alone. The
  rest of an index line is the record's path, so a limit on the whole line would leave
  a record with a long id a short topic

The survey found that large always-loaded context and high-volume note stores do
worse than small curated ones.

## Limits

- Site-specific facts are out of scope. The store holds only what can be committed to
  its repository. A fact that cannot be, such as a private host or a site's setup, has
  no place in it. `Decided`.
- Whether the write gate keeps a finding that took effort to establish is not measured.
  The runs that tested it had only a finding that took one command.
- Over-documentation did not appear in the runs. The tasks were small, with one fact
  from outside the repository each.
- The measurements cover two models of one family on one harness and a synthetic
  project.
- No run covered a record the reader cannot recheck, a record rewritten or merged by a
  later agent, or a belief whose origin had left the writer's context.
- git-annex replaces a linked worktree's `.git` file with a symlink. That works with
  git, and `epistem check` and `epistem artifact get` are tested in a linked worktree.
  It is untested with tools that manage worktrees.
- `git annex init` records a description of the clone on the `git-annex` branch,
  `user@host:path` by default. `epistem init` runs it without a description. A user who
  does not want a host name published runs `git annex init <description>` first.
  `Decided`: left as it is for now.
- git-annex also initializes a clone by itself, with the default description, the first
  time `epistem check` or `epistem artifact get` needs the annex there. Running
  `git annex init <description>` in the clone first sets the description. The triggers,
  what initialization writes, and the switches that prevent it are in the records of
  this repository's own store: `epistem/annex-auto-init.md` and the records that cite
  it. Left as it is, like the item above.
- `epistem check` reports nothing for records that cite only each other. They are
  hypotheses, and a hypothesis passes the check.

## Open questions

Version 0.1 had to pick an answer for the first four. Each is still open.

| Question | Version 0.1 |
| --- | --- |
| Hypothesis as a record with no stems, or as a stem provenance | A record with no stems. `hypothesis` is rejected as a provenance |
| The directory name, and stores in a monorepo | `epistem/` at the repository root, one store per repository |
| Default expiry periods per provenance | `epistem new` writes 30 days for `message`, `post`, and `command`. No period is enforced |
| Whether `epistem check` scans for secrets itself or calls an existing scanner | A built-in scan with a short list of patterns |
| Distribution: a pre-commit hook built from this repository, prebuilt binaries, or both | A pre-commit hook built from this repository with `language: rust`, and `cargo install` from a checkout. No prebuilt binaries |
| Whether records are marked `linguist-generated` in pull request diffs | Not addressed |
| The line limit for `output` | Not set |

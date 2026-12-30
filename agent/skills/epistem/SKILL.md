---
name: epistem
description: "epistem store rules: write learned facts as records in epistem/ instead of docs and comments; the commands for creating a record, citing evidence, rechecking, and checking."
when_to_use: "In a repository with an epistem/ directory: before writing rationale, a workaround, a measurement, a decision, or a gotcha into a doc or comment; before relying on a record; adding, rechecking, or correcting a record; a failing epistem check. In any repository: before adding a measurement, a dated observation, or the state of a system to a runbook or an agent skill."
# No `paths`: epistem/claude-code-skill-paths.md
---

# epistem rules

`epistem/` holds one Markdown record per finding: a claim, the evidence for it (stems), a
confidence, and a way to recheck it. `epistem check` reports records whose evidence no
longer matches the repository or has expired. Which text becomes a record is in the
project knowledge rules, `agent/rule.md` in the epistem repository.
`epistem <command> --help` is the command reference.

## Writing a record

- One claim per record. A second finding gets a second record
- `--topic` is at most 80 characters, and a record file at most 4096 bytes
- A `record` stem cites a record that already exists, so create that one first
- A claim with no evidence yet is a record with no stems. epistem lists it as a
  hypothesis, and `--recheck` says what would settle it
- Create the record complete, then add each piece of evidence as a stem:

```bash
epistem new annex-c-locale --topic "git-annex and non-ASCII names under the C locale" \
  --confidence high --recheck "LC_ALL=C git annex add --json -- <non-ASCII name>" \
  --claim "Under the C locale, git annex add skips a non-ASCII file name and exits 0." \
  --reason "High: reproduced in this session."

# Command output: pipe it in. Do not retype it, and give the exact command in run=
git annex version | epistem stem add <id> command run="git annex version"
# Lines of a file in the repository
epistem stem add <id> source path=src/annex.rs lines=14-20
# A measurement
epistem stem add <id> measurement instrument=calipers method="3 readings" \
  value="12.4 mm" uncertainty="0.05 mm" samples=3 by=agent
# A bug report, a published document, something a person said, another record
epistem stem add <id> post url=<url> quote="..."
epistem stem add <id> document title="..." revision="..." locator="..." quote="..."
epistem stem add <id> message who="..." where="..." quote="..."
epistem stem add <id> record id=<other-id>
```

- `run` is the exact command that printed the output. To keep the output short, narrow
  it in the command itself, such as with `grep`. A procedure of several commands goes
  in a committed script, and `run` runs the script
- A command refuses to write what `epistem check` would reject, and says why. Fix the
  input; do not edit the file by hand to get around it
- `epistem revise <id>` changes the topic, the recheck, the claim, or the reason of a
  record, `epistem stem set <id> <n> name=value` a field of a stem, and
  `epistem stem remove <id> <n>` takes a stem out. A record file does not need editing
  by hand
- A record created in this change needs no `epistem assess`: `--confidence` in
  `epistem new` is the judgment, and `stem add` asks for an assessment only on a record
  that was already committed or assessed. For those, and when `epistem check` asks, run
  `epistem assess <id>`, with `--confidence <level>` when the judgment changed. It
  records a digest of the stems it judged, so run it again after any later change to
  them. Evidence you produced in this session supports `high`; a remark or an old
  capture supports `low`
- Evidence that cannot be text (an image, a capture, a binary) is an artifact:
  `epistem artifact add <file> --record <id> --stem <n>`
- Where code or a doc depends on the record, add one line: in Markdown a relative link
  to the record file, in a code comment the path from the repository root,
  `epistem/<id>.md`
- A runbook or an agent skill, in any repository, describes the current state. It gets
  the instruction that follows from the record, and names the record only where its
  reader needs it. The measurement, count, version, or date stays in the record
  (project knowledge rules, "Runbooks and skills")

## Choosing the evidence

- A file in this repository is cited with a `source` stem. A `command` stem that prints
  line numbers (`grep -n`) goes stale when a line above it moves. To show that a text
  does not occur in a file, use `source path=<file> absent="<text>"`. A file that cannot
  be quoted takes `sha256=auto`
- Evidence fixed at a commit takes `rev=<commit>` and `lines=` on a `source` stem: with
  `path` it quotes those lines of the file at that commit, without it lines of the
  commit's message. Such a stem does not go stale
- A `rev=` stem copies text from the history into the record. Leave out text that was
  taken out of the repository on purpose: `quote='<text>'` in place of `lines=` takes
  part of a line, and `rev=<commit> path=<file> sha256=auto` records the file's digest
  and none of its text
- A datasheet, schematic, manual, or standard is downloaded and stored, and the stem
  keeps where it came from: fetch the file, add the `document` stem with `url=<url>`,
  then `epistem artifact add <file> --record <id> --stem <n>`. Store a document once.
  Another record cites the stored copy with
  `epistem artifact add epistem/.artifacts/<record>/<file> --record <other> --stem <n>`
- When the maker's site refuses command-line downloads, do not work around it. Ask the
  user for the file; until then the stem keeps the `url` and the record says no copy is
  stored
- A drawing has no sentence to quote. On its `document` stem, `reading=` takes the
  place of `quote=` and holds what you read from the figure
- A `command` stem whose output cannot change, such as a vendor file fetched at a
  pinned commit, can take an `expires=` years ahead in place of the default 30 days

## Reading and rechecking

- `epistem show <id>` prints a record with its state and the command that rechecks each
  stale stem. Read a record before changing or relying on what it covers;
  `epistem list --cites <path>` lists the records that cite a file
- `epistem list --state needs-recheck` lists records with stale evidence, and
  `epistem list --stale` each stale stem with the command line that rechecks it. Run the
  stem's `run` command again and pipe it in: `<command> | epistem stem refresh <id> <n>`.
  For a `source` stem, `epistem stem refresh <id> <n> lines=<a>-<b>` quotes the lines
  again, and `path=<file>` cites a file that moved where it is now
- A `message`, `post`, or `document` stem is read again by you:
  `epistem stem refresh <id> <n> quote=<text>` takes what it says now. One that reports
  a past event cannot change: `epistem stem set <id> <n> expires=<date>` gives it a
  later date
- When the new evidence differs, `--accept` records it. Then read the claim again,
  correct it with `epistem revise <id> --claim "..."` if it no longer holds, and run
  `epistem assess <id>`
- `epistem list --review` lists the records with a reason to read them again, such as
  low confidence or nothing that points to them. Read a record before removing or
  merging it: `epistem remove <id>`, and `epistem merge <id> --into <other>` for two
  records that state one finding. `epistem rename <id> <new-id>` changes an id. The
  `epistem-cleanup` skill has the procedure for a whole store. A record that belongs in
  another store is moved with the `epistem-to-global` or the `epistem-to-repo` skill
- When the code or the system disagrees with a record, follow what you observe and correct
  the record

## What not to record

- What the code next to its use already shows
- What a tool's own documentation states. Link to it, unless you checked the behavior and
  it differs from the documentation or adds to it, or the documentation had to be
  interpreted to get the fact
- Task status, plans, and the steps taken. A result seen along the way is a finding
- What cannot be committed to this repository, such as a private host or a site's setup.
  It goes in the user's global store when your instructions name one: run the same
  commands as `epistem --root <its directory> <command>`. Otherwise leave it out. It
  does not go in a runbook or a skill in its place
- Secrets. `epistem check` rejects text that looks like a credential

## Before finishing

- `epistem check` passes. Each finding names its fix. A doc over its size limit
  (`doc-size`) is cut, or exempted when it is one procedure or reference read whole; the
  project knowledge rules ("Doc size") say which
- The repository's commit checks should run `epistem check --staged`.
  `epistem hook install` adds it to the git pre-commit hook; under the pre-commit
  framework, add a local hook with that entry

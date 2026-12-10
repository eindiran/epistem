# Project knowledge rules

These rules apply in a repository that has an `epistem/` directory, the store of the
[epistem](https://github.com/eindiran/epistem) tool. In a repository without one, ask
before creating a store with `epistem init`.

## Where text goes

| Text | Where it goes |
| --- | --- |
| A finding: how a tool, library, service, or device behaves, a measurement, what a person said | A record in `epistem/` |
| A result seen during the task: a bench reading, a test outcome, an approach that failed | A record. It is a finding even though it is also history |
| A fact about this codebase that the code near its use does not show | A record with a `source` stem |
| A decision and the evidence that settled it | A record |
| A workaround for a bug or limit in a tool, library, or device | A record, with the bug report as evidence |
| What a tool's own documentation states | A link to that documentation, where the code or doc needs it |
| What a user or caller must know: usage, formats, invariants, procedures | `--help` text, then the README or the spec |
| How to operate a system or do a kind of task: access, limits, commands, steps, what to ask first | A runbook or an agent skill, which describes the current state ("Runbooks and skills") |
| How a mechanism works across a module | That module's doc comment, once |
| A survey or comparison of options | A doc. Record only the conclusions later work rests on, citing its rows |
| An open question, or a default that nobody has reviewed | One line in the spec's list of open questions |
| The reason a line is written the way it is, when the code next to it shows that reason | A local comment of one or two lines |
| The steps taken during the task | The commit message or the final reply |

## What needs a record

- A fact needs a record when it took investigation to establish or can stop being true:
  behavior found by running something, a measurement, a limit that depends on a version,
  a workaround, a decision
- A fact that a tool's documentation states gets a link to that documentation. Write a
  record for it when you checked the behavior yourself and what you saw differs from the
  documentation or adds to it, or when the documentation has to be interpreted to get
  the fact: a schematic, a datasheet for a neighboring revision
- A claim that still waits for its evidence (a criterion to be measured, an assumption
  about hardware) is a record with no stems. epistem lists it as a hypothesis, and its
  `recheck` says what would settle it
- A comment of one or two lines about a tool's documented behavior stays a comment

## What stays where it is

- A comment that a tool or convention requires at the code stays there: `// SAFETY:`, a
  lint `reason`, a suppression's justification
- Where another rule or skill that the project uses names the home for a kind of text,
  such as a design's rationale or a README section it requires, that rule decides
- A file that a scaffold says to use as installed, such as its checkers and Makefile, is
  not edited to follow these rules. A template that the scaffold says to edit follows
  them
- In a procedure that a person follows, a step keeps its instruction, the value it
  expects, and a one-line reason. The pointer is added after them, and the derivation
  and evidence go in the record
- A value in code that rests on an unverified finding keeps a one-line caveat and the
  pointer at its definition

## Runbooks and skills

A runbook or an agent skill tells its reader how to operate a system or do a kind of
task. This section applies to such a file in any repository, including one with no
`epistem/` directory.

- It describes the system as it is now and what to do: how to get access and what is
  allowed, commands and the output to expect, the steps of a procedure, what to ask
  first, and the names, paths, and ports those steps use
- Write it in the present tense, and keep it short enough to read whole
- It holds no date, no history, no result of one run, no count or size from one day,
  and no note of who decided what or when. Such a detail goes in a record when it is
  worth keeping, and is otherwise left out. Git keeps the text that is cut
- State that the system reports is read from the system. Give the command that prints
  it, and leave the values out
- Do not edit it to follow the progress of a change. It changes when the instructions
  change
- Name a record only where the reader needs it in order to act: one line after the
  instruction, without restating the record. A file in another repository than the
  record names the record's store and id
- The record goes in the store of the repository that builds or configures the system.
  When that repository has no store or cannot hold the fact, the record goes in the
  user's global store, if their instructions name one. A detail that no store takes
  does not go in the runbook or skill in its place

## Documents the project relies on

- Download every datasheet, schematic, manual, and standard that a record cites or the
  design depends on, and store it as an artifact:
  `epistem artifact add <file> --record <id> --stem <n>`. A link by itself is not
  enough: vendors move and replace files
- When a maker's site refuses command-line downloads, do not work around the refusal.
  Ask the user to download the file. Until then the stem keeps the URL and the record
  says that no copy is stored
- The `document` stem gives the stored copy and the `url` it came from, pinned to a
  commit or a dated revision where the source has one
- Where a license forbids keeping a copy, record the URL, the revision, and the file's
  SHA-256 in the stem, and say so in the record
- Store a document once. Other records and docs point to that copy
- A doc links a stored document twice: to the copy in `epistem/.artifacts/` and to where
  it was published. A fresh clone has the link without the content, so the doc says
  once, at its first such link, how to fetch it: `epistem artifact get <path>`

## Doc size

`epistem check` enforces these limits on the Markdown files that git tracks, other than
the store, `AGENTS.md`, `CLAUDE.md`, and files under a directory whose name starts with a
dot (`doc-size`).

- A README is at most 100 lines. Any other doc is at most 250 lines
- A doc already over its limit does not grow: cut at least as much as you add
- To get under a limit, cut repetition, rationale, and history, and move findings to
  records. Do not split a doc to get under it
- Some docs need more than the limit: a runbook, a bring-up or assembly procedure, the
  format section of a spec. Such a doc is followed or looked up as one thing, and its
  length is steps or definitions the reader needs. Keep it in one file and exempt it
  with a line under its title that says what the doc is and why it has to be this long.
  `epistem check` reads the line only whole, so keep it on one line even when it runs
  past the usual line width:

```markdown
<!-- epistem:ignore doc-size: bring-up procedure, followed start to finish at the bench -->
```

- Before exempting a doc, go through its sections. Each one has to be something the
  reader needs in order to do or look up what the doc is for. Cut or move background,
  findings, and text another doc holds first. Do not exempt a doc to avoid the work of
  cutting it
- Split a doc only when its parts have different readers or are used at different
  times, and each part makes sense opened alone: an operator's runbook and a protocol
  reference. When one part sends the reader to the other as a step of its procedure,
  they are one doc, even when the parts are used at different times. So are parts that
  an index links in reading order
- Do not exempt a README. Move the detail to the doc that owns it and link there
- Exemptions are few. When a repository has more than three, restructure its docs

## Writing and using records

- Before writing rationale, a gotcha, a note, or a "why" paragraph into a doc or comment,
  ask where the fact came from. If it needs a record, write one: `epistem new`, then
  `epistem stem add` for each piece of evidence. `epistem <command> --help` and the
  `epistem` skill have the commands
- Where code or a doc depends on a record, point to it in one line and do not restate
  the record. In Markdown the pointer is a relative link to the record file. In a code
  comment it is the path from the repository root, `epistem/<id>.md`
- A finding reported only in the final reply is lost when the session ends. Record it,
  then report it
- Harness memory holds the user's preferences and pointers. A fact about a project goes
  in that project's store
- Read a record before relying on what it covers. When the code or the system disagrees
  with a record, follow what you observe and correct the record
- When evidence contradicts a doc or a procedure and you cannot check the real system,
  mark the place with one line and the pointer, and tell the user. Change the text once
  it is confirmed
- `epistem check` must pass before a task is complete

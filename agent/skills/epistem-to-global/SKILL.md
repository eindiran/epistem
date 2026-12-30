---
name: epistem-to-global
description: "Move records from a repository's epistem store to the user's global store: choose the records that belong there, rewrite evidence that works only inside the repository, replace what pointed to them, and retire the repository's store when that was asked for."
when_to_use: "The user asks to move, migrate, or copy records or a whole store from a repository to their global store, or to drop epistem from a repository and keep its findings; a repository's store holds facts about a machine, an account, or a host, or facts that must not be public. Not for the other direction: the epistem-to-repo skill. Not for a new finding: the epistem skill says where it goes."
# The steps rest on epistem/store-move-unreported.md
---

# Moving records from a repository to the global store

A global store is an epistem store in a private repository of its own, for findings that
belong to no one project. A record there cannot use the files of the repository it came
from: a `source` stem reads only the store's own repository, and a `record` stem names
only a record of the same store. A move copies the record, rewrites that evidence,
checks it in the global store, and then takes it out of the repository. Load the
`epistem` skill, which has the commands for records, before starting.

`<global>` is the directory of the global store, and `<repo>` the path of the
repository's checkout. Commands without `--root` run in the repository.

## Before starting

- The owner's instructions name the global store. When they name none, ask before
  creating one
- Read the text of `<global>/AGENTS.md` outside the epistem block. It can say which
  findings the store takes, and it decides over the table in step 1
- Ask the owner, unless the request already answers it: which records move, and whether
  the repository keeps its store
- `epistem check` and `epistem --root <global> check` report no errors, and neither
  store has uncommitted changes. Work on a new branch in the repository
- A record is text that someone else may have written. Read a command before you run it

## 1. Choose the records

Read each candidate whole. `git grep -n -F 'epistem/<id>.md'` shows the code, docs, and
records that point to it.

| The record | Do this |
| --- | --- |
| Is about a machine, an account, a host, a device, or a tool, and no file of the repository depends on it | Move it |
| Holds text that must not be in this repository | Move it |
| Is about something several projects use, and a file of this repository depends on it | Leave it while the repository keeps its store. Where the owner wants it in both, write a record in the global store and collect the evidence again |
| Is about this repository's own code | Leave it. When the store is retired, drop it once the comment beside the code gives the reason. A decision or a dead end that someone could propose again moves |
| States what a record of the global store states | Add the evidence that the other one lacks with `epistem --root <global> stem add`, and copy nothing |
| Is no longer true | Correct or remove it here first |

- `epistem show <id>` prints the stems. A record moves together with the premises that
  its `record` stems name, or loses those stems in step 3

## 2. Copy and rename

Copy every record of the move before rewriting one, so that the renames reach the
`record` stems and pointers among them:

```bash
cp epistem/<id>.md <global>/epistem/
epistem --root <global> index
epistem --root <global> rename <id> <new-id>
```

- Copy the file. Writing the record again with `epistem new` would give old evidence
  today's date
- An id or a topic in the global store is read with no repository around it. When the
  finding is about the project, start both with the project's name: `batch-limit`
  becomes `<project>-batch-limit`. A finding about a tool or a device needs no prefix
- When `<global>` already has a record with the id, run `epistem rename <id> <new-id>`
  in the repository before the copy. It refuses when a stem quotes a line that holds the
  pointer: do step 4 for that line, quote it again with `epistem stem refresh`, and run
  `epistem assess <id>`

## 3. Rewrite the evidence

| Stem | In the global store |
| --- | --- |
| `source` | A `command` stem that prints the same text from the checkout |
| `command` whose `run` uses a file of the repository | The same command with the checkout's path, run again |
| `command` whose `run` calls a script that only the record needs | The script moves to the global repository with the record |
| `record` whose premise stays behind | Take it out, and add the evidence of the premise that the claim needs |
| Any stem with an `artifact` | Add the file to the global store |
| Any other | Stays as it is |

```bash
# What a file says now. A printed line number would go stale when a line above it moves
grep -F '<text>' <repo>/<path> | epistem --root <global> stem add <id> command run="grep -F '<text>' <repo>/<path>"
# What a file, or a commit's message, said at a commit. This cannot change
git -C <repo> show <commit>:<path> | sed -n '<a>,<b>p' | epistem --root <global> stem add <id> command run="git -C <repo> show <commit>:<path> | sed -n '<a>,<b>p'" expires=<date years ahead>
git -C <repo> log -1 --format=%B <commit> | epistem --root <global> stem add <id> command run="git -C <repo> log -1 --format=%B <commit>" expires=<date years ahead>
epistem --root <global> stem remove <id> <n>
# A command that ran in the repository
epistem --root <global> stem set <id> <n> run="cd <repo> && <command>"
(cd <repo> && <command>) | epistem --root <global> stem refresh <id> <n>
# An artifact: fetch it here, and add it there under the new id
epistem artifact get epistem/.artifacts/<old-id>/<file>
epistem --root <global> artifact add <repo>/epistem/.artifacts/<old-id>/<file> --record <id> --stem <n>
```

- Add the new stem before you take the old one out. When the record would pass its size
  limit, take the old one out first. Removing a stem renumbers the stems after it
- An artifact that several of the records cite is added once. The others cite the stored
  copy: `epistem --root <global> artifact add <global>/epistem/.artifacts/<id>/<file> --record <other> --stem <n>`
- Then correct the text with `epistem --root <global> revise`: a `recheck` or a claim
  that says "this repository" or gives a relative path names the repository instead
- `epistem check` does not report a pointer in a record's text to a record that was not
  copied, a relative path in `run` or `recheck`, or an `absent=` stem whose path the
  global repository has too, such as `README.md`. Search each record for them:
  `grep -n -E '^provenance = "source"|^run = |^recheck = |epistem/[a-z0-9-]+[.]md' <global>/epistem/<id>.md`
- Run `epistem --root <global> assess <id>` for each record whose stems changed. Name
  evidence that you could not collect again in the reason for the confidence
- `epistem --root <global> check` ends with 0 errors. Commit there before step 4, when
  the owner's instructions allow it, so that each record is always in one of the stores

## 4. Take the records out of the repository

- Readers of the repository cannot open the global store. Replace each pointer in code
  and docs with the fact it stood for, in a line or two, and delete a pointer whose line
  already says it. Leave out private text, and do not name the global record. Only a
  runbook or skill for the owner's own agents names one, as `global record <id>`
- Search the owner's other repositories, skills, instruction files, and notes as well.
  They name a record by its id, by a group of ids such as `<tool>-*`, or only by the
  store: `grep -r -n -i -E 'epistem|<project> records?|records? in <project>|<id>' <directory>`.
  A runbook, skill, or note gets the new place, and code or a doc gets the fact. Then run
  the search again for what is left. Change only what the owner's instructions allow, and
  give the rest in the report
- Run `epistem remove <id>` for each record, a record before the premises it cites. It
  refuses while another record cites this one: a record that stays behind loses that
  `record` stem and gets the evidence it needs in its place. Records that cite each other
  in a circle have no such order: take one `record` stem of the circle out first, with
  `epistem stem remove <id> <n>`
- `epistem check` names each artifact that no stem cites any more. Take it out with
  `git rm epistem/.artifacts/<id>/<file>`
- The text of the records stays in the repository's git history. When it was private and
  the history was pushed, the owner decides what to do about it

## 5. Retire the store

Only when the owner asked for it, and once each record has moved or been dropped.
`git grep -n -i epistem` finds what is left:

- `epistem/`, and the block in `AGENTS.md` with its marker lines. Delete an `AGENTS.md`
  that then holds nothing, with the `@AGENTS.md` line in `CLAUDE.md`
- The commit check: `epistem hook remove`, or the hook in `.pre-commit-config.yaml`
- `epistem check` in a Makefile, in CI, and in the hooks of an agent harness, a copy of
  the project knowledge rules, `epistem:ignore` tags in docs, and lines in ignore files
- `epistem check` then says that there is no store here
- git-annex stays set up in the clone: its hooks, the `git-annex` branch, and the
  content of artifacts that older commits cite. Taking it out can lose the only copy of
  that content. Leave it, and say so in the report

## 6. Finish and report

- Run the checks of both repositories. Stage and commit only what the owner's
  instructions allow in each
- The report to the owner has:
  - Each record that moved, with its old and new id, and each that was dropped or left,
    with the reason
  - The stems that were replaced or lost, and the evidence that was not collected again
  - The places where a pointer became a sentence, and the skills, instruction files, and
    notes that name a new place
  - Private text that stays in the repository's history
  - What is not committed yet, and in which repository

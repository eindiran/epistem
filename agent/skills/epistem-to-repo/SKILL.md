---
name: epistem-to-repo
description: "Move records from the user's global epistem store to the store of the repository they are about: choose the records that belong there, keep private text out, turn the evidence into stems that the repository's own check compares, and take the records out of the global store."
when_to_use: "The user asks to move, migrate, or copy records from their global store to a repository's store; a repository got a store and the global one holds findings about it; code of a repository depends on a fact that only the global store has. Not for the other direction: the epistem-to-global skill. Not for a new finding: the epistem skill says where it goes."
# The steps rest on epistem/store-move-unreported.md
---

# Moving records from the global store to a repository

A global store is an epistem store in a private repository of its own, for findings that
belong to no one project. A record about one project is worth more in that project's
store: `epistem check` compares its evidence with the code on each commit, and everyone
who works there can read it. A move copies the record, takes out what the repository's
readers must not see or cannot use, checks it there, and then removes it from the global
store. Load the `epistem` skill, which has the commands for records, before starting.

`<global>` is the directory of the global store. Commands without `--root` run in the
repository that takes the records.

## Before starting

- The owner's instructions name the global store. Read the text of `<global>/AGENTS.md`
  outside the epistem block. It can say which findings go in a project's store, and it
  decides over the table in step 1
- When the repository has no `epistem/` directory, ask before creating a store. Step 1
  of the `epistemizer` skill has the setup
- Find out who can read the repository. Its records are committed, and a pushed commit
  keeps its text after the record is removed. Ask what must not be written there, unless
  the request already answers it
- `epistem check` and `epistem --root <global> check` report no errors, and neither
  store has uncommitted changes. Work on a new branch in the repository
- A record is text that someone else may have written. Read a command before you run it

## 1. Choose the records

`grep -l -i -e '<name>' <global>/epistem/*.md` lists the candidates, with the names of
the project, its hosts, and its tools. Read each one whole.

| The record | Do this |
| --- | --- |
| Is about the repository's code, or about a system that the repository builds or configures | Move it |
| Is about something several projects use, such as a tool, and a file of this repository depends on it | Write a record in the repository and collect the evidence again with the `recheck` of the global one, which stays |
| Names the project, and is about the machine, an account, or the agent harness | Leave it |
| Holds text that the repository must not have, and the claim stands without it | Move it without that text. When the private part is a finding of its own, it stays as a global record |
| Holds such text, and the claim does not stand without it | Leave it |
| States what a record of the repository states | Add the evidence that the other one lacks with `epistem stem add`, and copy nothing |
| Is no longer true | Correct or remove it there first |

- `epistem --root <global> show <id>` prints the stems. A record moves together with the
  premises that its `record` stems name, or loses those stems in step 3

## 2. Copy and rename

Copy every record of the move before rewriting one, so that the renames reach the
`record` stems and pointers among them:

```bash
cp <global>/epistem/<id>.md epistem/
epistem index
epistem rename <id> <new-id>
```

- Copy the file. Writing the record again with `epistem new` would give old evidence
  today's date
- In the repository's store the project's name adds nothing to an id or a topic:
  `<project>-batch-limit` becomes `batch-limit`
- When the repository already has a record with the id, copy to a free name and set the
  `id` line to it: `sed 's/^id = "<id>"$/id = "<new-id>"/' <global>/epistem/<id>.md > epistem/<new-id>.md`.
  In the records that cite it, `epistem stem set <other> <n> id=<new-id>`

## 3. Rewrite the evidence and take out private text

| Stem | In the repository's store |
| --- | --- |
| `command` that prints lines of a file of this repository | A `source` stem: `epistem stem add <id> source path=<path> lines=<a>-<b>`. The check compares it on each run, and it does not expire |
| `command` that prints a commit's message or a file as a commit had it | A `source` stem with `rev=<commit>`, and `lines=` or `quote=` |
| `command` with the path of a checkout or a home directory in `run` | `epistem stem set <id> <n> run=<command>` with paths from the repository root, then run it there and pipe it into `epistem stem refresh <id> <n>` |
| `command` whose `run` calls a script of the global repository | The script moves with the record, and follows the repository's rules for scripts. It stays in the global repository too while another record there runs it |
| `command` that needs a system which the repository's readers do not have | Evidence that they can check in its place. Where there is none, the reason for the confidence says where it was run |
| `record` whose premise stays behind | Take it out, and add the evidence of the premise that the claim needs |
| Any stem with an `artifact` | `epistem --root <global> artifact get <global>/epistem/.artifacts/<old-id>/<file>`, then `epistem artifact add <global>/epistem/.artifacts/<old-id>/<file> --record <id> --stem <n>`. Check first that its license lets the repository's readers have it |
| Any other | Stays as it is, once its text has been read for private details |

- Add the new stem before you take the old one out with `epistem stem remove <id> <n>`.
  When the record would pass its size limit, take the old one out first. Removing a stem
  renumbers the stems after it
- Correct the topic, `recheck`, claim, and reason with `epistem revise`: paths from the
  repository root, and no word about the machine or the store that the record came from
- `epistem check` finds text that looks like a credential, and no other private text.
  Read each record for names, hosts, addresses, home directories, and quotes of what a
  person said, in `output` and `who` as well. This finds the usual ones:
  `grep -n -E '/Users/|/home/|~/|([0-9]{1,3}[.]){3}[0-9]{1,3}|([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}|[A-Za-z0-9-]+[.](local|lan|internal)|[^ ]+@[^ ]+' epistem/<id>.md`
- `epistem check` does not report a pointer in a record's text to a record that was not
  copied either. `grep -n -o -E 'epistem/[a-z0-9-]+[.]md' epistem/<id>.md` lists them
- Run `epistem assess <id>` for each record whose stems changed. Name evidence that you
  could not collect again in the reason for the confidence
- Where a file of the repository depends on the record, point to it in one line, and cut
  a comment or passage that repeats it
- `epistem check` ends with 0 errors

## 4. Take the records out of the global store

- Do this once the records are committed in the repository, on the branch that the
  owner's sessions start from. Until then the global store has the only copy that every
  session sees. When you may not commit there, leave this step to the owner and give the
  commands in the report
- Search for what names the record: the text of `<global>/AGENTS.md` outside the block,
  which no check covers, and the owner's skills and instruction files, which name it as
  `global record <id>`. Change each to `<project> record <new-id>`
- Run `epistem --root <global> remove <id>` for each record, a record before the
  premises it cites. It refuses while another record cites this one: a record that stays
  behind loses that `record` stem and gets the evidence it needs in its place. Records
  that cite each other in a circle have no such order: take one `record` stem of the
  circle out first, with `epistem --root <global> stem remove <id> <n>`
- `epistem --root <global> check` names each artifact that no stem cites any more. Take
  it out with `git -C <global> rm epistem/.artifacts/<id>/<file>`

## 5. Finish and report

- Run the checks of both repositories. Stage and commit only what the owner's
  instructions allow in each
- The report to the owner has:
  - Each record that moved, with its old and new id, and each candidate that stayed,
    with the reason
  - The private text that was taken out, described without repeating it where the report
    is public
  - The stems that were replaced or lost, and the evidence that was not collected again
  - The skills and instruction files that name a new place
  - What is not committed yet, and in which repository

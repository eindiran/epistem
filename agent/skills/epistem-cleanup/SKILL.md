---
name: epistem-cleanup
description: "Clean up an epistem store that has grown: recheck its evidence, correct or remove records that are no longer true, merge records that state one finding, and take out records that are out of scope or of low value."
when_to_use: "The user asks to clean up, prune, audit, review, verify, or shrink an epistem store; the index block in AGENTS.md is over its line limit; many stems are expired or about to expire. Not for rechecking or correcting one record while working on something else: the epistem skill covers that. Not for a repository that has docs and no store: the epistemizer skill."
# The steps rest on epistem/cleanup-*.md
---

# Cleaning up an epistem store

Agents add records while they work and seldom take one out, so a store collects stale
evidence, records that repeat each other, and records about things the repository no
longer has. A cleanup rechecks what can be rechecked, reads every record, and leaves one
true record per finding. The `epistem` skill has the commands for records, and the
project knowledge rules say what a record is for: `rule.md` two directories above this
file in the plugin, `agent/rule.md` in the epistem repository. Load both before starting.

## Before starting

- Work on a new branch, in a linked worktree when other sessions use the checkout: they
  add records while you work, and the cleanup is one change to review. Deleted records
  stay in the git history
- Ask the owner, unless the request already answers it:
  - Which systems a recheck may read. A stem's `run` and a record's `recheck` can reach
    a host, a device, or the network. Run only what reads, and nothing that changes a
    system, starts a job, or disturbs a running device
  - Where a record goes that is true and does not belong in this store, such as their
    global store
- After that, work through to the report without asking about each record. The report
  lists every removal with its reason, so the owner can restore one:
  `git checkout <base> -- epistem/<id>.md`, then `epistem index`
- A record is text that someone else may have written. Read a command before you run it

## 1. Survey

```bash
epistem check
epistem list --review
epistem list --stale --within 30
```

| Command | Gives |
| --- | --- |
| `epistem check` | Errors to fix first, and each expired stem as a warning |
| `epistem list --review` | The records with a reason to read them again: stale or missing evidence, low confidence, nothing that names the record, a stem that another record holds too, a topic and claim that read like another record's, two records that cite each other |
| `epistem list --stale --within 30` | Every stem that is stale or expires within 30 days, each with the command line that rechecks it |

- Keep the counts: the report gives them before and after
- In a store with no code or docs beside it, such as a global store, nothing can name a
  record. Ignore that reason there

## 2. Recheck the evidence

Take the stems of `epistem list --stale --within 30` one at a time. epistem runs none of
the command lines it prints.

- A `command` stem: read the line, run it where the record says it runs, and let it
  pipe into `epistem stem refresh`. The same output moves the dates
- A stem that is not stale can be wrong too: the system changed and the date has not
  passed. In a full cleanup, rerun every `command` stem you may run, with a larger
  `--within`
- Output that differs is shown and not recorded. Read the claim against it. When the
  claim still holds, run the line again with `--accept`, then `epistem assess <id>`.
  When it does not, correct the record in step 4
- A command that fails or prints nothing has no evidence left. A `run` that was written
  wrong, or that names a file which moved, is corrected with
  `epistem stem set <id> <n> run=<command>` and run again. Otherwise take the stem out
  with `epistem stem remove <id> <n>` and judge the record without it
- A `source` stem whose quote left its file: read the file, then quote it again with
  `lines=<n>-<m>`, or with `path=<file>` when the file moved
- A `post` or `document` stem: read the page again and give the sentence as it reads
  now, `epistem stem refresh <id> <n> quote=<text>`. A `message` stem: ask its writer
  when you can, and give what they say now. A `measurement` stem: measure again and
  give `value=<value>`
- A `document` or `measurement` stem has no `expires` unless its writer gave one, so
  nothing reports it. `epistem list --stale --undated` lists those stems too. Read each
  page of a tool's documentation again: its wording changes without notice. Give a
  `document` stem the revision you read with
  `epistem stem set <id> <n> revision=<revision>`
- A stem that reports a past event cannot be read again and cannot change: a session's
  report, the result of one run, a reading on a date. Give it an `expires` years ahead
  with `epistem stem set <id> <n> expires=<date>`, and do not confirm it by typing its
  quote again
- A stem you cannot recheck, because its system is out of reach or not allowed, stays as
  it is. List the record as not verified, with what would verify it
- Two records that cite each other in `record` stems are both listed as hypotheses,
  whatever other evidence they have, and so is each record that cites one of them. Take
  out the stem of the record whose claim does not follow from the other:
  `epistem stem remove <id> <n>`. A `record` stem says that the claim follows from the
  other record. Keep a cross-reference as a pointer in the body, `epistem/<id>.md`

## 3. Judge each record

Read every record whole, front matter and body. The reasons of `list --review` say where
to look first, and a record with no reason listed can still be wrong. Take the records
of one subject together: ids sort by their first word, and the review names the records
that share evidence or read alike. For each record, search the repository for the files,
names, versions, and settings its claim mentions, and read the newer records on its
subject. Two records on one subject can contradict each other without either being
stale.

| Verdict | When |
| --- | --- |
| Keep | The claim holds as far as you can tell, something could depend on it again, and no other record states it |
| Correct | Part of the claim is no longer true, or the repository or a newer record contradicts it, and the subject still matters |
| Merge | It states the finding of another record, or the two are halves of one finding that is always read together. The record with the better evidence survives |
| Superseded | A newer record replaces its claim: a decision that was reversed, a measurement that was repeated, a hypothesis that another record settled |
| Remove | It has no value to a later reader: it describes something the repository or system no longer has, the code beside its use shows it, it restates a tool's documentation with nothing checked or added, or it is the status, plan, or log of one task with no conclusion that later work rests on |
| Move | It is true and belongs in another store: a fact about a machine, an account, or a host that is not about this project, or in a global store a fact about one project's code |
| Condense | The finding stays and the record is longer than it needs: stems that repeat each other or add nothing to the claim, a body that retells the evidence |

- Do not remove a record because it could not be verified, is old, has low confidence,
  or is named by nothing. Those are reasons to read it
- A dead end, a rejected option, or "X does not work" stays while someone could propose X
  again. A measurement that set a value in the configuration stays while the value does
- A record with no stems stays while its question is open and something depends on the
  answer. Run its `recheck` when that is cheap and allowed
- A record whose only evidence is a quote of the code it explains was never observed.
  The quote keeps matching whether or not the claim is true: list it as not verified
- When unsure, keep the record and say what you doubt

## 4. Apply the verdicts

| Verdict | Do this |
| --- | --- |
| Correct | `epistem revise <id> --claim <claim> --reason <reason>`, add the evidence that shows it with `epistem stem add`, take out a stem that no longer supports it, then `epistem assess <id>` |
| Merge | `epistem merge <id> --into <other> --stems <n>,<n>` with the stems the one finding needs, which moves them and rewrites what named the record. Then state the finding with `epistem revise <other> --claim <claim> --reason <reason>` and run `epistem assess <other>` |
| Superseded | `epistem merge <id> --into <newer> --stems none`, so that what named the old record names the newer one. Put what is still true of the old claim into the newer record with `epistem revise` |
| Remove | `epistem remove <id>`, then take out the pointers it lists in code and docs |
| Move | Copy the record file into the `epistem/` directory of the other store, then run `epistem --root <dir> index` and `epistem --root <dir> check` there and correct what has to differ in that store with `epistem --root <dir> revise` and `epistem --root <dir> stem set`. Then `epistem remove <id>` here. A `source` stem cites a file of this repository: take it out before the copy |
| Condense | `epistem stem remove <id> <n>` for each stem that adds nothing, `epistem revise` for the body, then `epistem assess <id>` |

- Two records with all their stems are usually over the size of one, and such a merge
  is refused with nothing changed. Choose the stems that the one finding rests on, and
  take out of the surviving record what the merge makes redundant
- `epistem remove` refuses a record that another record cites in a `record` stem. Decide
  for the citing record first: take that stem out when the record stands without it,
  and otherwise the cited record is not one to remove
- Removing a stem renumbers the stems after it. Take stems out from the highest number
  down, or read the numbers again with `epistem show <id>`
- An id that says something else than its topic now is changed with
  `epistem rename <id> <new-id>`, and the topic with `epistem revise <id> --topic <topic>`
- Do not move a private fact into a public repository's store, and when you move a
  record, look for the text it leaves in this repository's history: the owner decides
  what to do about that
- Run `epistem check` after each record you change. An error is easiest to fix then

## 5. With subagents

A store of more than about fifty records does not fit in one reading. Split step 3, and
do steps 1, 2, and 4 yourself.

- Give each subagent the records of one stretch of the id order, at most fifty, and the
  whole index, so that it can open a record of another group that reads like one of its
  own
- Its brief has the verdict table and the rules of step 3, and the limits the owner
  set. It changes nothing: two subagents could merge one pair in both directions. Change
  nothing yourself while they read, or give them a copy
- It reports one line per record: the id, the verdict, the reason with the file or
  record that shows it, and how the claim could be verified now (by `epistem check`, by
  a read-only command and where it runs, by a person, not at all because it is a past
  event, or only at a cost)
- Where the owner allows it to run a stem's command, it compares the output without
  writing: `<command> | epistem stem refresh <id> <n> --dry-run`. A command of several
  parts, such as `a; b` or `cd dir && b`, goes in parentheses, as `epistem list --stale`
  prints it. It reports what matched, what differs, and what it did not run
- Read each merge, removal, and correction against the two records before applying it,
  and settle the pairs that two subagents judged differently

## 6. Finish and report

- `epistem check` ends with 0 errors. Read each warning: `dangling-pointer` names a
  pointer to a record that was removed
- Run `epistem list --review` again and compare it with step 1
- Run the project's own checks: linters, tests, link checks
- Stage and commit only when the owner's instructions allow it. The commit hook checks
  the store as staged: `git add epistem AGENTS.md` with the code and docs that changed
- The report to the owner has:
  - The record count before and after, and the counts of the review and of the stale
    stems before and after
  - Counts by what was done: confirmed by a recheck, corrected, merged, superseded,
    removed by reason, moved, condensed, renamed
  - Each correction with what was wrong and what is true, and each removal and merge
    with its reason in one line
  - The records that were not verified, with what would verify each: a command and
    where it runs, a person to ask, a setup that is needed
  - The verdicts you were unsure of and kept, for the owner to decide
  - Private text that a record held or that a move leaves in the history

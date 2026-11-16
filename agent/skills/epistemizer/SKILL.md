---
name: epistemizer
description: "Convert a repository with overgrown docs, notes files, and comment blocks into one organized by epistem: set up the store, move findings into records with evidence, cut the docs to their size limits, and add the check to the commit checks."
when_to_use: "The user asks to epistemize, convert, migrate, or clean up a repository with epistem; to adopt epistem in a repository that already has docs; or to cut down long docs, notes files, stale statements, or rationale and history in comments. Not for adding or rechecking a record in a repository that is already converted: the epistem skill covers that."
# No `paths`: epistem/claude-code-skill-paths.md
# The steps rest on epistem/live-run-*.md, epistem/pre-commit-hook-order.md,
# epistem/annex-description-publication.md, epistem/agents-md-loading.md, and
# epistem/epistemizer-code-worklist.md
---

# Converting a repository to epistem

A converted repository has a store in `epistem/` with one record per finding, docs within
their size limits that point to the records, comments of a line or two, and
`epistem check` in its commit checks. This skill gives the order of the work and the
decisions that earlier conversions had to redo. The `epistem` skill has the commands for
records. The project knowledge rules say where each kind of text goes: `rule.md` two
directories above this file in the plugin, `agent/rule.md` in the epistem repository.
Load both before starting.

## Before starting

- Start from a clean work tree on a new branch, so that the conversion is one change
  that can be reviewed and reverted
- Ask the owner two things, unless the request already answers them: what must not be
  written into the repository (private hosts, names, customers), since records are
  committed, and which files to leave alone besides the defaults
- After that, work through to the report without asking for approval of each doc.
  Deleted text stays in the git history
- Leave alone by default: generated and vendored files, files that a scaffold says to
  use as installed, license files, changelogs, and rule and skill files
- `epistem init` needs git-annex. When it is missing or too old, stop and tell the owner

## 1. Set up the store

Skip what the repository already has.

```bash
git annex init "<description>"
epistem init
```

- `git annex init` records a description of the clone, `user@host:path` by default, and
  a push of the `git-annex` branch publishes it. Give a description that can be
  published, and run it before `epistem init`
- Run `epistem init` before `pre-commit install`. git-annex does not add its own
  pre-commit hook once a hook file exists
- Add the check to the commit checks. When the repository has a
  `.pre-commit-config.yaml`, add a local hook to it, and do not run
  `epistem hook install`:

```yaml
- repo: local
  hooks:
    - id: epistem-check
      name: epistem check
      entry: epistem check --staged
      language: system
      pass_filenames: false
      always_run: true
```

- Without that file, run `epistem hook install`, which adds the check to the git
  pre-commit hook
- The commit checks now need `epistem` on `PATH` on every machine and CI runner that
  runs them. Where the project's check target or CI does not run the commit checks, add
  `epistem check` to it
  ([CI options](https://github.com/eindiran/epistem/blob/master/documentation/hooks.md#ci)).
  When CI cannot install `epistem`, leave CI as it is and say so in the report
- `epistem init` writes its block into `AGENTS.md`, and creates the file when there is
  none. Claude Code loads that file reliably only through a `CLAUDE.md` that contains
  `@AGENTS.md`: add the line, in a new `CLAUDE.md` when there is none
- Install the project knowledge rules for the agents that work in the repository, unless
  their instructions already load them:
  [install steps](https://github.com/eindiran/epistem/blob/master/documentation/hooks.md#agent-rule-and-skill)

## 2. Build the worklist

```bash
epistem check
git ls-files -z -- '*.md' | xargs -0 wc -l | sort -rn
git ls-files | grep -i -E '(notes?|todo|scratch|ideas|plan|status|journal|history|wip|archive)[^/.]*(\.(md|txt|org|rst|adoc))?$'
git ls-files -z -- . ':!*.md' ':!epistem/' | xargs -0 awk 'FNR==1{n=0} /^[ \t]*(#|\/\/|\*|--|;)/{n++; if(n==3) print FILENAME; next} {n=0}' | sort | uniq -c | sort -rn | head -40
```

| Command | Gives |
| --- | --- |
| `epistem check` | Each Markdown doc over its limit, as a `doc-size` warning |
| `git ls-files ... wc -l` | Every Markdown doc by length. Docs in other formats follow the same limits, and nothing checks them. Keep the output: the report gives the doc lines before and after |
| `git ls-files \| grep` | Notes, plan, and status files, which usually go away whole |
| `git ls-files ... awk` | Code and configuration files by their number of comment blocks of three lines or more, where rationale and history collect. It does not count docstrings |

- Take the longest docs first, then the notes files, then the code
- Read each doc once, in full. In each file the count lists, read the comments and the
  header or module docstring, and leave the rest of the code
- In a repository too large for one pass, convert whole directories and say in the
  report which ones were not covered

## 3. Decide what each passage is

| The passage is | Do this |
| --- | --- |
| A finding: how a tool, library, service, or device behaves, a measurement, a limit, a workaround, a design decision and what settled it | Write a record. Leave a one-line pointer where a reader or the code depends on it, and delete the rest |
| The same finding in more than one place | One record, and at most one pointer in each doc |
| History: what the code used to do, the order of the work, who changed what | Delete it, since git has it. An approach that failed or a result seen along the way is a finding |
| Status, plans, and TODO items that are done or dropped | Delete them. An open question becomes one line in the spec's list of open questions |
| A statement that the code or the system contradicts | Correct or delete it, and list it in the report. When you cannot check the real system, leave it, add one line with a pointer to a record that has no stems, and list it |
| Text that restates the code beside it, `--help` output, or another doc | Delete it and link to the one place that keeps it |
| What a tool's own documentation states | Replace it with a link to that documentation |
| Usage, formats, invariants, procedures, and contracts with other programs that a user or caller needs | Keep it, in the shortest wording that still has the facts |
| A claim whose evidence is out of reach: it needs hardware, a long run, or a system you cannot get to | A record with no stems, whose `--recheck` says what would settle it. Keep the doc's sentence where a procedure depends on it |
| A project fact in `AGENTS.md` or `CLAUDE.md`, outside the epistem block | A record. The file keeps its instructions |
| A comment that a tool or convention requires (`// SAFETY:`, a lint reason), or a line or two about a tool's documented behavior | Leave it |

## 4. Write the records

- Look for the evidence before writing the claim. The search for a quote is what finds
  the statements in the old docs that are wrong or stale. Record what the evidence
  shows, and correct the doc
- Choose evidence that stays valid, in this order:
  1. A `source` stem that quotes lines of code or configuration. `epistem check`
     compares it on every run, and it has no expiry
  2. A `source` stem with `rev=<commit>` for text that is fixed: a commit message that
     states a decision or a result, or a file as a commit had it.
     `git log --oneline -S '<phrase>' -- <path>` finds the commit that added a
     statement, and `git log -1 --format=%B <commit> | cat -n` numbers the lines of its
     message for `lines=`
  3. A `document` stem for a datasheet, schematic, manual, or standard, with the file
     stored as an artifact in this pass. Store a document once, and cite the stored copy
     from the other records that use it. When the site refuses command-line downloads,
     keep the `url`, say in the record that no copy is stored, and list it in the report
  4. A `post` stem for the bug report or thread that a workaround rests on
  5. A `command` stem for output that can change. All the command stems of one pass
     expire on the same day, 30 days later, so do not use one for text that is fixed.
     Output that cannot change takes an `expires=` years ahead
  6. A `message` stem for what the owner says during the conversion
- `lines=` only selects the text to quote. `epistem check` looks for that text in the
  file, so the lines may move afterward, and the stem fails once the text is gone. Quote
  code, and never a comment or doc passage that the conversion will cut
- Set the confidence from the evidence: `high` for what you ran or read in this
  session, `low` for a claim that only the old doc and a remark support. Code shows what
  a value is and not why, so a reason that only the old comment gives is `low`. A claim
  with nothing but the old doc behind it is a record with no stems
- A topic has at most 80 characters and a record file at most 4096 bytes. Join
  `epistem new` and its `stem add` calls with `&&`, so that a refused record stops the
  chain
- Give a claim a few minutes. One that needs more becomes a record with no stems, and
  the report lists it
- One claim per record. A section with three findings becomes three records, and
  `epistem list` shows whether a record on the topic already exists
- Leave out survey and comparison tables, apart from the conclusions later work rests
  on, and scaffold text. `epistem check` warns once the index block in `AGENTS.md`
  passes 250 lines

## 5. Cut the docs and comments

- A README says what the project is, how to install and use it, and where the rest is,
  in at most 100 lines. Any other doc has at most 250
- Cut repetition, rationale, and history first. Then move detail to the doc that owns it
  and link there. Detail that no doc owns goes to the `--help` text or the module
  docstring of the code it describes, or to a new doc where the project's rules allow
  one
- Do not split a doc to get under its limit. A procedure or reference that is read as
  one thing stays in one file, with this line under its title. Go through its sections
  first, since a repository has at most three exempt docs and a README is never one:

```markdown
<!-- epistem:ignore doc-size: <what the doc is and why it has to be this long> -->
```

- Delete a file that has nothing left once its findings are records, then fix the links
  to it: `git grep -n -F '<file name>'`
- A comment block that a record backs becomes a line or two and the pointer
  `epistem/<id>.md`. In Markdown the pointer is a relative link to the record file
- Where another rule or skill of the project names the home for a kind of text, such as
  a README section it requires, that rule decides
- Run `epistem check` after each doc. It takes well under a second, and an error is
  quickest to fix next to the edit that caused it

## 6. With subagents

Where the harness can run subagents and the worklist has more than a few docs, split the
work after steps 1 and 2.

- Give each subagent files that no other subagent edits: a doc or a group of related
  docs, with the code they describe
- Its brief names the files and the owner's limits, and tells it to load the `epistem`
  skill and follow steps 3 to 5 of this one. It reports the records it wrote, the
  statements it found wrong, the records it left without stems, and the documents it
  could not download
- `epistem` commands take a lock on the store, so subagents can run them at the same
  time
- When they are done, read `epistem list` for records that state one finding twice,
  merge them, and do step 7 yourself

## 7. Finish and report

```bash
epistem check
epistem list --review
```

- `epistem check` ends with 0 errors. Read each warning
- `epistem list --review` gives the records to read again and the reason for each. A
  record that nothing points to is fine when no doc or code depends on it
- Run the project's own checks: linters, tests, link checks, doc builds
- Commit only when the owner's instructions allow it
- The report to the owner has:
  - The number of records, counted from `epistem list`, and the ones with no stems,
    each with what would settle it
  - The doc lines before and after, and the files deleted
  - Each statement that was wrong or stale, with what is true and the record that shows
    it
  - The documents the owner has to download
  - The exempt docs and the reason for each
  - What was left alone or not covered
  - Whether artifacts were stored. Their content is only in this clone until a
    git-annex remote holds it

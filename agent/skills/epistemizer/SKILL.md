---
name: epistemizer
description: "Convert a repository with overgrown docs, notes files, and comment blocks into one organized by epistem: set up the store, move findings into records with evidence, cut the docs to their size limits, and add the check to the commit checks."
when_to_use: "The user asks to epistemize, convert, migrate, or clean up a repository with epistem; to adopt epistem in a repository that already has docs; or to cut down long docs, notes files, stale statements, or rationale and history in comments. Not for adding or rechecking a record in a repository that is already converted: the epistem skill covers that."
# No `paths`: epistem/claude-code-skill-paths.md
# The steps rest on epistem/live-run-*.md, epistem/epistemizer-*.md,
# epistem/pre-commit-hook-order.md, epistem/annex-init-linked-worktree.md,
# epistem/annex-description-publication.md, epistem/annex-ignore-set-by-init.md, and
# epistem/agents-md-loading.md
---

# Converting a repository to epistem

A converted repository has a store in `epistem/` with one record per finding, docs within
their size limits that point to the records, comments of a line or two, and
`epistem check` in its commit checks. The `epistem` skill has the commands for records.
The project knowledge rules say where each kind of text goes: `rule.md` two directories
above this file in the plugin, `agent/rule.md` in the epistem repository. Load both
before starting.

## Before starting

- Start from a clean work tree on a new branch: the conversion is one change to review
- Ask the owner, unless the request already answers it: what must not be written into
  the repository (private hosts, names, customers), since records are committed; whether
  text was ever taken out of the files on purpose, since the history still has it; and
  which files to leave alone besides the defaults
- Look for such removals yourself as well, and keep a list of the commits that took
  names, hosts, addresses, or locations out of the files (the removal list). The first
  command lists the subjects that say so. Many do not, so the second prints the addresses
  and local host names that the history removed and no file has now. Leave out version
  numbers. `git log -1 -S'<text>' --format='%h %s'` names the commit that removed each:
  `git log --format='%h %s' | grep -i -E 'remov|redact|scrub|sanitiz|anonymi|private|secret'`
  `git log -p --format= | grep '^-' | grep -o -E '([0-9]{1,3}\.){3}[0-9]{1,3}|([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}|[A-Za-z0-9-]+\.(local|lan|internal)' | sort -u | while IFS= read -r t; do git grep -q -F -e "$t" || printf '%s\n' "$t"; done`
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
  published, and run it before `epistem init`. It also reads each remote's configuration
  over the network
- In a linked worktree (`git rev-parse --git-dir` ends in `.git/worktrees/<name>`),
  `git annex init` writes its hooks where git does not read them. Run it in the main
  checkout instead, and `epistem init` in the worktree as usual:
  `git -C "$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")" annex init "<description>"`
- git-annex does not add its pre-commit hook once a hook file exists, and `epistem init`
  says so. Run `git annex init` before `pre-commit install`. Where the pre-commit
  framework is already installed, run `pre-commit uninstall` first and
  `pre-commit install` again after `epistem init`, or give the owner those commands
- Add the check to the commit checks: `epistem hook install`, or in a repository with a
  `.pre-commit-config.yaml` this local hook in its place:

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

- The commit checks now need `epistem` on `PATH` on every machine and CI runner that
  runs them. Where the project's check target or CI does not run the commit checks, add
  `epistem check` to it
  ([CI options](https://github.com/eindiran/epistem/blob/master/documentation/hooks.md#ci)).
  Where CI runs them and cannot install `epistem`, set `SKIP=epistem-check` for that
  job, and say in the report that CI does not check the store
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
git ls-files -z -- . ':!*.md' ':!epistem/' | xargs -0 awk 'FNR==1{n=0} /^[ \t]*(#|\/\/|;|--([ \t]|$)|\*([ \t\/]|$))/{n++; if(n==3) print FILENAME; next} {n=0}' | sort | uniq -c | sort -rn | head -40
```

| Command | Gives |
| --- | --- |
| `epistem check` | Each Markdown doc over its limit, as a `doc-size` warning |
| `git ls-files ... wc -l` | Every Markdown doc by length. Docs in other formats follow the same limits, and nothing checks them. Keep the output: the report gives the doc lines before and after |
| `git ls-files \| grep` | Notes, plan, and status files, which usually go away whole |
| `git ls-files ... awk` | Code and configuration files by their number of comment blocks of three lines or more, where rationale and history collect. It is a first list: it counts no docstrings and no one-line comments, and the search in step 5 finds those |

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
| A design decision with a short reason that no result settled: a preference, or what the requirements imply | Keep it in the doc, in a line. A decision that a result or a measurement settled is a finding |
| History: what the code used to do, the order of the work, who changed what | Delete it, since git has it. An approach that failed or a result seen along the way is a finding |
| Status, plans, and TODO items that are done or dropped | Delete them. An open question becomes one line in the spec's list of open questions, or in the doc on its topic where there is no spec |
| A statement that the code or the system contradicts | Correct or delete it, and list it in the report. When you cannot check the real system, leave it, add one line with a pointer to a record that has no stems, and list it |
| Text that restates the code beside it, `--help` output, or another doc | Check that the other place has each fact of the passage. Then delete the passage and link to the one place that keeps it |
| What a tool's own documentation states | Replace it with a link to that documentation |
| Usage, formats, invariants, procedures, and contracts with other programs that a user or caller needs | Keep it, in the shortest wording that still has the facts |
| A claim whose evidence is out of reach: it needs hardware, a long run, or a system you cannot get to | A record with no stems, whose `--recheck` says what would settle it. Keep the doc's sentence where a procedure depends on it |
| A project fact in `AGENTS.md` or `CLAUDE.md`, outside the epistem block | A record. The file keeps its instructions |
| A finding that the owner keeps out of the repository | No record here. It goes in the owner's global store when their instructions name one (the `epistem` skill, "What not to record"), and is otherwise left out. List it in the report |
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
- A `rev=` stem copies text out of the history into a tracked file. Older commits and
  their messages still hold what the owner named as private and what a commit on the
  removal list took out: quote none of it. `lines=` takes whole lines, `quote='<text>'`
  in its place takes part of one, and `rev=<commit> path=<file> sha256=auto` records a
  file's digest and none of its text
- `lines=` only selects the text to quote, so take the numbers from the file as it is
  after your last edit. `epistem check` looks for that text in the file: the lines may
  move afterward, and the stem fails once the text is gone. Quote code, and never a
  comment or doc passage that the conversion will cut
- Set the confidence from the evidence:
  - `high`: you ran it in this session, or read it in the current code or a stored
    document
  - `medium`: a commit message or results file, quoted with `rev=`, says what was run
    and what was seen when it happened, and you did not reproduce it
  - `low`: a remark, or an account without its conditions. Also a value that the code
    shows with a reason that only the old comment or doc gives: cite the code
  - No stems, at `low`: a claim with nothing but the old doc's own sentence behind it.
    Do not quote that sentence with `rev=` as evidence: the stem cannot go stale, and
    the record would no longer be listed as a hypothesis
- A topic has at most 80 characters and a record file at most 4096 bytes. Join
  `epistem new` and its `stem add` calls with `&&`, so that a refused record stops the
  chain
- Give a claim a few minutes. One that needs more becomes a record with no stems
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
- After writing a record, search the code for the names, numbers, and tool names of its
  passage: `git grep -n -i -F -e '<term>' -e '<term>' -- . ':!*.md' ':!epistem/'`.
  Module docstrings and one-line comments often repeat the finding. Cut each copy the
  same way, and leave help text that users read
- Where another rule or skill of the project names the home for a kind of text, such as
  a README section it requires, that rule decides
- Run `epistem check` after each doc. It is fast, and an error is easiest to fix then

## 6. With subagents

With subagents and a worklist of more than a few docs, split the work after steps 1 and 2.

- Give each subagent files that no other subagent edits: a doc or a group of related
  docs, with the code they describe
- Give each finding that more than one group of docs states a record id and one
  subagent that writes it. The others only point to it
- Its brief names the files, the owner's limits, the removal list, and those record ids,
  and tells it to load the `epistem` skill and follow steps 3 to 5 of this one. It
  reports the records it wrote, the statements it found wrong, the records it left
  without stems, and the documents it could not download
- `epistem` commands lock the store, so subagents can run them at the same time
- When they are done, read `epistem list` for records that state one finding twice,
  merge them, and do step 7 yourself

## 7. Finish and report

- `epistem check` ends with 0 errors. Read each warning. `dangling-pointer` names a
  pointer to a record that does not exist
- `epistem list --review` gives the records to read again and the reason for each. A
  record that nothing points to is fine when no doc or code depends on it, and so are
  two records that cite one line of code for two findings
- Search `epistem/`, the other new files, and the lines that `git diff` shows as added
  for the text that each commit on the removal list took out. None of it may be there
- Run the project's own checks: linters, tests, link checks, doc builds
- The commit hook runs `epistem check --staged`, which checks no record until the store
  is staged: `git add epistem AGENTS.md CLAUDE.md` with the changed files. `git add`
  still puts files in git, since only `annex.largefiles` would send them to the annex
  ([manual](https://git-annex.branchable.com/git-annex/)). Stage and commit only when
  the owner's instructions allow it, and otherwise give the `git add` line in the report
- The report to the owner has:
  - The record count from `epistem list`, and what would settle each record with no stems
  - The doc lines before and after, and the files deleted
  - Each wrong or stale statement, with what is true and the record that shows it
  - The documents the owner has to download
  - The exempt docs and the reason for each
  - What was left alone or not covered, and private text that the files already had
  - What the setup changed in the git directory, which every worktree shares: annex
    settings and `* filter=annex`, the `git-annex` branch, the hooks that now run for
    each commit in the main checkout too, and hooks that are not active
  - Whether artifacts were stored. Their content is only in this clone until a
    git-annex remote holds it

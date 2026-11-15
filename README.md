# epistem

A store of project knowledge written by and for coding agents. It lives in a git
repository next to the code and is separate from human documentation. Each record is a
Markdown file that states one claim, the evidence for it (stems), where each stem came
from, and how sure the writer is. The `epistem` tool lints the store, keeps an index of
it in `AGENTS.md`, and keeps binary evidence in git-annex.

Version 0.1. The design, the reason for each choice, and the record format are in
[documentation/design.md](documentation/design.md).

## Requirements

| Tool | Version | Needed for |
| --- | --- | --- |
| git | any current release | every command |
| git-annex | 10.20261026 or newer | `init`, `artifact add`, `artifact get`, and `check` in a store that has artifacts |
| Rust | 1.100.0, pinned in `rust-toolchain.toml` | building |

The git-annex minimum is fixed, and a Linux distribution's package can be older.
Ubuntu 26.10's apt package is 10.20251029, which is too old for `init`, for
`artifact add` and `artifact get`, and for `check` in a store that has artifacts. Debian
testing and unstable had exactly 10.20261026 on 2026-11-14. An older git-annex stops
only the commands in the table, as a missing one does, so a store without artifacts
works with it. In a store with artifacts, `check` reports it as `annex-version`.

## Install

```bash
cargo install --path . --locked
```

## Use

Set up a store in a git repository:

```bash
epistem init
```

`init` creates `epistem/`, runs `git annex init`, sets `annex.dotfiles` for every clone,
and writes the epistem block into `AGENTS.md`. It can be run again safely.

Create a record. A record states one claim, and a second finding gets a second record
with its own evidence, confidence, and recheck. `--confidence`, `--recheck`, and
`--claim` are required, so the record is complete when the command returns and the file
does not have to be opened. Without evidence it is a hypothesis:

```bash
epistem new batch-limit --topic "the batch size limit" --confidence medium --recheck "Read MAX_BATCH in src/limits.py." --claim "A batch holds at most 50 jobs." --reason "Medium: read from the constant, not exercised."
```

`new` also lists the record in the `AGENTS.md` block. `--draft` writes a skeleton
instead, with what was not given left empty for `epistem check` to report. In a body
written by hand, the claim comes first and the reason for the confidence after it.

Add evidence, one stem at a time. `stem add` takes the stem's fields as `name=value`
and writes them as TOML, so quotes and backslashes need no escaping:

```bash
epistem stem add batch-limit source path=src/limits.py lines=12-14
```

```bash
make limits | epistem stem add batch-limit command run="make limits"
```

- A `source` stem quotes the lines named by `lines=`. `sha256=auto` records the file's
  digest, for a file that cannot be quoted.
- A `command` stem reads the command's output from standard input. epistem never runs
  the command: you run it, where your harness shows it. `run` is the exact command line
  that printed the output.
- `observed` is today, and `expires` is 30 days later where the provenance needs one.
  Give either as a field to choose another date.
- Nothing is written when a required field is missing. The error lists what is missing.
- `epistem new --draft --stem <provenance>` writes a stem with empty fields to fill in
  by hand. Text with quotes or backslashes then goes in a literal string: `'...'` on one
  line or `'''...'''` over several.

The `run` field of a `command` stem holds one command: the exact command line that
printed the output, written so that it can be run again. Nothing in it is shortened, and
a description does not stand in for it. When the method has several steps, or the
command is too long for one line, commit a script that carries it out and prints what
the record quotes, and make `run` the command that runs it. Rechecking the record is
then one command.
`scripts/measure-annex-init.sh` is the script behind three records in this repository's
own store.

Attach evidence that cannot be kept as text:

```bash
epistem artifact add system-off.ppk2 --record sleep-current-rev-b --stem 2
```

This copies the file to `epistem/.artifacts/sleep-current-rev-b/`, annexes it, prints
the `artifact` and `key` lines, and with `--stem` writes them into that stem.

Lint the store:

```bash
epistem check
```

Commit the record, `AGENTS.md`, and the artifact's symbolic link in the same commit as
the code they describe.

### Rechecking a record

Before editing a file, ask which records cite it:

```bash
epistem list --cites src/limits.py
```

`epistem list --state needs-recheck` lists the records with stale evidence, and
`epistem show <id>` says for each stale stem how to recheck it. Recheck a `command` stem
by running its command again, and a `source` stem against its file:

```bash
make limits | epistem stem refresh batch-limit 2
```

```bash
epistem stem refresh batch-limit 1 lines=12-14
```

- Output that is the same as recorded moves `observed` and `expires` forward. Nothing
  else is needed: dates are not evidence, so `epistem check` asks for no new judgment.
- Output that differs is shown as a diff and is recorded only with `--accept`. The
  claim in the body was written for the old evidence, so read it again and correct it.
  `epistem check` cannot tell whether the body still holds.
- For a `source` stem, `lines=` quotes the file again. Without it, the command says
  whether the quote or digest still matches.
- The stem's number can be left out when the record has one stem that can be refreshed.

When the evidence changed, judge the confidence against it and say so:

```bash
epistem assess batch-limit --confidence low
```

`assess` sets `assessed` to today, and the confidence when one is given. `assessed` is
an optional field: the day the confidence was last judged against the stems. Changing a
record's stems is an error in `epistem check` until the confidence changes or
`assessed` is set, and `assess` is how to do that without editing the file.

## Commands

| Command | Does |
| --- | --- |
| `epistem init` | Creates the store directory, initializes git-annex, sets `annex.dotfiles`, writes the `AGENTS.md` block |
| `epistem new <id> --topic <text> --confidence low\|medium\|high --recheck <text> --claim <text> [--reason <text>]` | Creates `epistem/<id>.md` and lists it in the `AGENTS.md` block. `--claim` and `--reason` write the body. Never overwrites a record |
| `epistem new <id> --topic <text> --draft [--stem <provenance>]...` | Writes a skeleton to fill in by hand. The options above are then optional, and `--stem` adds a stem with empty fields |
| `epistem stem add <id> <provenance> [name=value]...` | Adds a stem with those fields. `lines=<n>-<m>` and `sha256=auto` read the file of a `source` stem. A `command` stem reads its output from standard input unless `output=` is given |
| `epistem stem refresh <id> [<n>] [lines=<n>-<m>] [--accept]` | Rechecks a `command` stem against the output on standard input, or a `source` stem against its file. Exits with 1 when the evidence differs and nothing was recorded |
| `epistem assess <id> [--confidence low\|medium\|high]` | Sets `assessed` to today, and `confidence` when given |
| `epistem check [--staged] [--strict] [--format text\|json] [--agent-hook] [--base <rev>]` | Lints the store. The checks are listed in the design document, and the flags in [documentation/hooks.md](documentation/hooks.md) |
| `epistem index` | Rewrites the text between `<!-- epistem:begin -->` and `<!-- epistem:end -->` in `AGENTS.md`. Appends the block when the file has none. Marker lines inside a fenced code block are ignored. Needed by hand after deleting a record or editing a `topic` |
| `epistem list [--state <state>] [--cites <path>]` | One line per record, in id order: id, state, confidence, topic. `--state` keeps the records in that state. `--cites` keeps the records with a `source` stem on that file or an artifact at that path. No output when there are none. A listing for `--state needs-recheck` ends with a line that points to `epistem show` |
| `epistem show <id>` | The record's state, the reasons for it with the command that rechecks each stale stem, the recheck procedure when it is needed, then the file |
| `epistem artifact add <file> [--record <id>] [--stem <n>]` | Annexes a file as `epistem/.artifacts/<id>/<file>` and prints its path and key. `--stem` writes them into that stem. A file already at that path is annexed in place and needs no `--record`. Adding the same content again prints the same lines |
| `epistem artifact get <path>` | Fetches an artifact's content from a git-annex remote and prints its absolute path. Takes the path as a stem cites it (`.artifacts/<id>/<file>`) or a file path |
| `epistem hook install`, `epistem hook remove` | Adds `epistem check --staged` to the repository's git pre-commit hook, keeping what the hook runs already, or takes it out again |

Every command takes `--root <dir>` to work on the repository that contains `<dir>`
in place of the current directory.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. `check` found no errors (it may have printed warnings), or the repository has no store |
| 1 | `check` found at least one error, or a warning with `--strict` |
| 2 | The command could not be carried out. The reason is on standard error. Also a failing `check --agent-hook` |

### Check output

One line per finding, then a count:

```text
epistem/batch-limit.md: error: stem 1 (source): the quote is not in `src/limits.py` [source-drift]
epistem/batch-limit.md: warning: stem 2 (command): expired on 2026-12-01 [stem-expired]
1 error, 1 warning
```

The name in brackets identifies the check.

### Rules that are easy to trip over

- Records are the Markdown files directly in `epistem/`. One in a subdirectory is an
  error (`record-location`), since nothing would read it.
- `topic` is at most 80 characters (`budget`). The id does not count toward it.
- A `source` stem cannot cite a file in `epistem/`. Cite a record with a `record` stem
  and an artifact with `artifact` and `key`.
- A `source` stem cites a file that a commit can hold. A path inside `.git/`, a path
  that git ignores, and a path behind a symbolic link that leaves the repository are
  errors (`stem-field`), and `stem add` refuses them. A file that is not tracked yet is
  accepted: stage it with the record, or `check --staged` reports that it is not in the
  index.
- A `source` stem cites a file in the letter case of its name. `docs/notes.txt` for a
  file named `docs/Notes.txt` opens on macOS and not on Linux, so it is an error
  (`stem-field`) on both, and `stem add` and `stem refresh` refuse it. The message
  gives the real name.
- A file named `.epistem-*.tmp` beside `AGENTS.md` or in `epistem/` was left by a
  command that was stopped while it wrote. It is a warning (`temporary-file`), and an
  error once it is staged. Delete it.
- A record file whose name is not valid UTF-8 is an error (`record-format`).
- A command that writes a record refuses, with exit code 2 and nothing written, when
  the result would be an error in `epistem check`: an empty required field, a quote that
  is not in its file, a premise that does not exist, a secret, a record or a store over
  its size limit. The message lists the findings. `epistem new --draft` is the exception,
  since a draft is unfinished by intent.
- A stem that cites its file by `sha256` alone is rechecked with
  `epistem stem refresh <id> <n> --accept`. `lines=` is refused for it.
- A record id is lowercase letters and digits joined by hyphens, in every command. An
  id that is not one, such as a path, names no record.
- `expires` cannot be before the stem's `observed`, and `observed` cannot be more than
  one day after today.
- Changing a record's stems is an error (`confidence-unchanged`) until `confidence`
  changes or `assessed` is added or set to a new day, which `epistem assess` does. The
  stems are compared with the record at `HEAD`, or at `--base`. A stem that differs
  only in `observed` and `expires` has not changed.
- A record that has `assessed` cannot have it before the `observed` of any stem
  (`confidence-outdated`): the evidence would be newer than the judgment of it.
- `epistem check` reads the work tree. In a commit hook use `--staged`, which reads what
  the commit records.
- When `check --staged` reports the block (`index-block`) because a record or
  `AGENTS.md` was staged without the other, it names the file to `git add`.
  `epistem index` would write nothing there, since the block in the work tree is
  current.
- A URL with a password is reported as a secret unless the password part is a
  placeholder: `PASSWORD`, `<password>`, `$NAME`, `${NAME}`, `xxxx`, or `****`.

### Computed state

`list` and `show` compute a state from the stems each time. Nothing is stored.

| State | Meaning |
| --- | --- |
| `needs-recheck` | A `source` stem no longer matches its file, a stem is past `expires`, or a record it was inferred from is missing, invalid, or needs a recheck |
| `hypothesis` | The record is not grounded: it has no stems, or a `record` stem names a hypothesis or leads back to the record itself |
| `supported` | The record is grounded and none of its stems is stale |
| `invalid` | The file is not a well-formed record. `check` says why |

A record is grounded when it has at least one stem and every record its `record` stems
name is grounded. Records that cite only each other are never grounded, so citing a
guess from a second record does not make either one supported.

## Artifacts and git-annex

- `epistem artifact add` leaves the original file where it was and stages the annexed
  symbolic link. The record has to exist first.
- An artifact that no stem cites is a warning (`artifact-uncited`), since an artifact is
  added before a stem names it. `--stem <n>` writes the citation in the same step.
- An artifact that was unlocked with `git annex unlock` is an error until it is locked
  again with `git annex lock <path>`.
- On Linux, epistem runs git-annex with `LC_ALL=C.UTF-8`. Under a locale that is not
  UTF-8, git-annex adds nothing for a file whose name is not ASCII and still exits with
  success. `artifact add` fails with `git-annex reported no file and annexed nothing`
  if that happens for any other reason.
- Remotes are managed with git-annex directly. For a remote whose address is private:

  ```bash
  git annex initremote <name> type=directory directory=<path> encryption=none --private
  ```

- `git annex init` records a description of the clone, `user@host:path` by default, on
  the `git-annex` branch, which is pushed along with the store's settings. To avoid
  publishing a host name, run `git annex init <description>` before `epistem init`.
- git-annex also initializes a clone by itself, with that default description, the
  first time `epistem check` or `epistem artifact get` needs the annex there. To choose
  the description, run `git annex init <description>` in the clone first. The triggers,
  what initialization writes, and how to prevent it are recorded in
  `epistem/annex-auto-init.md` and the records that cite it.

## Running the check automatically

[documentation/hooks.md](documentation/hooks.md) has the configuration for each of
these and says what was tested.

| Where | How |
| --- | --- |
| [pre-commit](https://pre-commit.com) | The `epistem-check` hook that this repository defines, or a local hook that runs `epistem check --staged` |
| Plain git hook | `epistem hook install` |
| Agent harness | `epistem check --agent-hook` when the agent stops, and `epistem list --state needs-recheck` when a session starts |
| CI | `epistem check --base "$(git merge-base origin/<branch> HEAD)"` |

## Loading the block

The block in `AGENTS.md` is what tells an agent the store exists. Claude Code does not
load a bare `AGENTS.md` in every layout. A `CLAUDE.md` containing `@AGENTS.md` loads on
the versions tested. Other harnesses are untested.

## Development

```bash
make check
```

| Target | Does |
| --- | --- |
| `make build` | Builds all targets |
| `make test` | Runs the unit and integration tests |
| `make lint` | Runs clippy with warnings denied, `cargo audit`, and `shellcheck` on `scripts/` |
| `make deny` | Runs `cargo deny check` |
| `make store-check` | Runs `epistem check` on this repository's own store, as it is in the work tree |
| `make format` | Runs `cargo fmt` |
| `make check` | Format check, lint, deny, test, store-check, and `pre-commit run --all-files` |

- The integration tests in `tests/cli.rs` run the built binary against git repositories
  in temporary directories, with a git-annex `type=directory` special remote. They need
  `git`, a git-annex of the minimum version, and `bash` on `PATH`.
- The repository has a store of its own in `epistem/`. `make store-check` checks it as
  it is in the work tree, and the `epistem-check` hook in `.pre-commit-config.yaml`
  checks it as staged. Run `pre-commit install` once in a clone so that commits run the
  hooks. `scripts/measure-annex-init.sh` reproduces the git-annex measurements the
  records cite, and the integration tests run it.
- `EPISTEM_TODAY=YYYY-MM-DD` overrides today's date, which decides stem expiry.
- Commands that change a record or the `AGENTS.md` block hold one lock for the whole
  store while they read, change, and write, so two of them at once do not lose each
  other's change. The lock file is `epistem.lock` in the git directory. A command that
  waits for the lock says so on standard error after 2 seconds, and exits with 2 after
  30 seconds, or after the number of seconds in `EPISTEM_LOCK_TIMEOUT`.
  `artifact add` takes the lock only to write a stem, after git-annex has finished.
- A file is replaced by writing a temporary file beside it and renaming it, and it keeps
  its line endings, Windows ones included. A file without write permission is not
  replaced: the command fails with `cannot write <path>`, and `epistem new` fails
  before it creates a record when `AGENTS.md` is such a file. The rename breaks a hard
  link, so another name of the same file keeps the old content.
- The wording of the `AGENTS.md` block is in `src/agents_block.md` and nowhere else.
- The budget limits are constants in `src/budget.rs`.

| Module | Role |
| --- | --- |
| `cli` | Argument definitions and dispatch |
| `record`, `provenance` | The record format: parser, field rules, required fields per provenance |
| `store` | Paths and loading of record files |
| `check`, `secrets`, `budget` | The checks |
| `stem`, `assess`, `edit` | The commands that write evidence and judgments, and the edits to a record's front matter that they share |
| `staged` | The files the check reads, exported from the git index for `--staged` |
| `report` | The check's text and JSON output, and when a run fails |
| `hook` | The git pre-commit hook |
| `state` | Computed state and stem staleness |
| `spelling` | The name on disk of a cited path that is written in another letter case |
| `index` | The `AGENTS.md` block |
| `annex`, `git` | Wrappers around the two programs |
| `init`, `new`, `show`, `artifact` | The remaining commands |

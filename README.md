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

Create a record, with one `--stem` per piece of evidence:

```bash
epistem new sleep-current-rev-b --topic "sleep current of the rev B board" --stem document --stem measurement
```

The file has the required fields for each stem, left empty. Fill them in, set
`confidence` and `recheck`, and write the body: the claim in the first paragraph, then
the reason for the confidence. A record with no stems is a hypothesis, and so is a
record inferred only from hypotheses.

The `run` field of a `command` stem holds one command. When the method has several
steps, commit a script that carries them out and prints what the record quotes, and
make `run` the command that runs it. Rechecking the record is then one command.
`scripts/measure-annex-init.sh` is the script behind three records in this repository's
own store.

Attach evidence that cannot be kept as text:

```bash
epistem artifact add system-off.ppk2 --record sleep-current-rev-b
```

This copies the file to `epistem/.artifacts/sleep-current-rev-b/`, annexes it, and
prints the `artifact` and `key` lines to paste into the stem.

Regenerate the index and lint:

```bash
epistem index
```

```bash
epistem check
```

Commit the record, `AGENTS.md`, and the artifact's symbolic link in the same commit as
the code they describe.

## Commands

| Command | Does |
| --- | --- |
| `epistem init` | Creates the store directory, initializes git-annex, sets `annex.dotfiles`, writes the `AGENTS.md` block |
| `epistem new <id> --topic <text> [--confidence low\|medium\|high] [--recheck <text>] [--stem <provenance>]...` | Creates `epistem/<id>.md`. Never overwrites a record |
| `epistem check [--base <rev>]` | Lints the store. The checks are listed in the design document |
| `epistem index` | Rewrites the text between `<!-- epistem:begin -->` and `<!-- epistem:end -->` in `AGENTS.md`. Appends the block when the file has none. Marker lines inside a fenced code block are ignored |
| `epistem list` | One line per record, in id order: id, state, confidence, topic |
| `epistem show <id>` | The record's state, the reasons for it, the recheck procedure when it is needed, then the file |
| `epistem artifact add <file> [--record <id>]` | Annexes a file as `epistem/.artifacts/<id>/<file>` and prints its path and key. A file already at that path is annexed in place and needs no `--record` |
| `epistem artifact get <path>` | Fetches an artifact's content from a git-annex remote and prints its absolute path. Takes the path as a stem cites it (`.artifacts/<id>/<file>`) or a file path |

Every command takes `--root <dir>` to work on the repository that contains `<dir>`
in place of the current directory.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. `check` found no errors (it may have printed warnings) |
| 1 | `check` found at least one error |
| 2 | The command could not be carried out. The reason is on standard error |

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
- `expires` cannot be before the stem's `observed`, and `observed` cannot be more than
  one day after today.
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
  symbolic link.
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

## Running the check on commit

With `epistem` on `PATH`, as a local [pre-commit](https://pre-commit.com) hook:

```yaml
- repo: local
  hooks:
    - id: epistem-check
      name: epistem check
      entry: epistem check
      language: system
      pass_filenames: false
      always_run: true
      verbose: true
```

`verbose` makes pre-commit show warnings from a passing run. The confidence warning
compares stems with `HEAD` by default. In CI, pass the branch point, with the
repository's default branch in place of `<branch>`:

```bash
epistem check --base "$(git merge-base origin/<branch> HEAD)"
```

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
| `make format` | Runs `cargo fmt` |
| `make check` | Format check, lint, deny, test, and `pre-commit run --all-files` |

- The integration tests in `tests/cli.rs` run the built binary against git repositories
  in temporary directories, with a git-annex `type=directory` special remote. They need
  `git`, a git-annex of the minimum version, and `bash` on `PATH`.
- The repository has a store of its own in `epistem/`. Run `epistem check` here after
  changing code that a record quotes. `scripts/measure-annex-init.sh` reproduces the
  git-annex measurements those records cite, and the integration tests run it.
- `EPISTEM_TODAY=YYYY-MM-DD` overrides today's date, which decides stem expiry.
- The wording of the `AGENTS.md` block is in `src/agents_block.md` and nowhere else.
- The budget limits are constants in `src/budget.rs`.

| Module | Role |
| --- | --- |
| `cli` | Argument definitions and dispatch |
| `record`, `provenance` | The record format: parser, field rules, required fields per provenance |
| `store` | Paths and loading of record files |
| `check`, `secrets`, `budget` | The checks |
| `state` | Computed state and stem staleness |
| `index` | The `AGENTS.md` block |
| `annex`, `git` | Wrappers around the two programs |
| `init`, `new`, `show`, `artifact` | The remaining commands |

# epistem

A store of project knowledge written by and for coding agents. It lives in a git
repository next to the code and is separate from the documentation people read. Each
record is a Markdown file in `epistem/` that states one claim, the evidence for it
(stems), where each stem came from, and how sure the writer is. `epistem check` reports
records whose evidence no longer matches the repository or has expired. An index of the
records is kept in `AGENTS.md`, and binary evidence is kept in git-annex.

## Requirements

| Tool | Version | Needed for |
| --- | --- | --- |
| git | any current release | every command |
| git-annex | 10.20261026 or newer | `init`, `artifact add`, `artifact get`, and `check` in a store that has artifacts |
| Rust | 1.100.1, pinned in `rust-toolchain.toml` | building |

A distribution's git-annex package can be older than the minimum
(`epistem/annex-distro-packages.md`). A store without artifacts works with it.

## Install

```bash
cargo install epistem
```

## Example

Set up a store in a git repository:

```bash
epistem init
```

Record a finding. The record is complete when the command returns:

```bash
epistem new batch-limit --topic "the batch size limit" --confidence medium --recheck "Read MAX_BATCH in src/limits.py." --claim "A batch holds at most 50 jobs." --reason "Medium: read from the constant, not exercised."
```

Add evidence, one stem at a time. A `source` stem quotes lines of a file. A `command`
stem takes the command's output on standard input, since epistem never runs a command
itself:

```bash
epistem stem add batch-limit source path=src/limits.py lines=12-14
make limits | epistem stem add batch-limit command run="make limits"
```

Lint the store, then commit the record and `AGENTS.md` with the code they describe:

```bash
epistem check
```

When a quoted line changes or a stem expires, `epistem check` and
`epistem list --state needs-recheck` report the record, and `epistem show <id>` gives
the command that rechecks each stale stem:

```bash
make limits | epistem stem refresh batch-limit 2
```

Output that differs is recorded only with `--accept`. Then read the claim again, correct
it with `epistem revise` if it no longer holds, and record the judgment:

```bash
epistem assess batch-limit --confidence low
```

## Setup notes

- Claude Code loads the block in `AGENTS.md` reliably only through a `CLAUDE.md` that
  contains `@AGENTS.md` (`epistem/agents-md-loading.md`).
- `git annex init` records a description of the clone, `user@host:path` by default, on
  the `git-annex` branch. To keep a host name from being pushed, run
  `git annex init <description>` before `epistem init`, and in each clone before the
  first `epistem check` there (`epistem/annex-description-publication.md`,
  `epistem/annex-auto-init.md`).

## Where the rest is

| For | See |
| --- | --- |
| Each command and its options | `epistem <command> --help` |
| The record format and limits | [documentation/design.md](documentation/design.md) |
| The checks, exit codes, and size limits | [documentation/checks.md](documentation/checks.md) |
| The rule and skills for coding agents, converting a repository that already has docs, cleaning up a store, and running the check from hooks and CI | [documentation/hooks.md](documentation/hooks.md) |
| The findings behind the design, and facts about git-annex and agent harnesses | The records in `epistem/`, listed by `epistem list` |

## Development

```bash
make check
```

- `make help` lists the targets. Run `pre-commit install` once in a clone.
- The integration tests need `git`, a git-annex of the minimum version, and `bash`.
- The wording of the `AGENTS.md` block is in `src/agents_block.md` and nowhere else.
- Publishing a GitHub Release tagged `v<version>` publishes the crate to crates.io.

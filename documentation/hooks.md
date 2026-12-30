# Hooks and agent setup

Configuration for running `epistem check` before each commit, from the hooks of an agent
harness, and in CI, and the rule and skills for coding agents. `epistem check --help`
describes the flags, and [checks.md](checks.md) lists the checks and exit codes.

## Interface

| Run | Reads | Prints | Exit code |
| --- | --- | --- | --- |
| `epistem check` | The work tree | Findings and a count on standard output | 0 pass, 1 fail, 2 could not run |
| `epistem check --staged` | The git index: records, `AGENTS.md`, the files that `source` stems cite, and the docs | The same | The same |
| `epistem check --agent-hook` | The work tree, and the hook's JSON input on standard input | Nothing on a pass. On a failure, or when the check could not run, the findings or the error on standard error | 0 pass, 2 otherwise. 0 for an agent that was already held |
| `epistem list --state needs-recheck` | The work tree | One line per record that needs a recheck, then a line that points to `epistem show <id>`. Nothing when there are none | 0 |

- A repository with no `epistem/` directory and no epistem block in `AGENTS.md` has no
  store and passes, so a hook set up for every repository does not fail there. With
  `--agent-hook`, so does a directory that is in no repository.
- `--format json` prints one object: `findings` (each with `severity`, `check`,
  `location`, `message`), `errors`, `warnings`, and `exempt`, the docs that an
  `epistem:ignore` tag exempts ([checks.md](checks.md)).
- A warning fails the run only with `--strict`.
- A commit records the index. Without `--staged`, a hook can pass a commit that holds a
  broken record whose fix is unstaged, and can refuse one over an untracked draft.

## pre-commit framework

This repository defines the hook `epistem-check` for [pre-commit](https://pre-commit.com),
which runs `epistem check --staged`. pre-commit builds epistem with `cargo`, which has to
be on `PATH`.

```yaml
- repo: <URL of the epistem repository>
  rev: <tag or commit>
  hooks:
    - id: epistem-check
```

With `epistem` already on `PATH`, a local hook does the same without a build:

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

- Add `verbose: true` to the hook to see warnings from a run that passes.
- Run `epistem init` before `pre-commit install`, so that git-annex's own pre-commit
  hook is kept and run (`epistem/pre-commit-hook-order.md`). Where pre-commit is already
  installed, `epistem init` says that git-annex left the hook file as it is: run
  `pre-commit uninstall`, `git annex init`, and `pre-commit install`.
- In a linked worktree, `epistem init` runs `git annex init` in the main worktree. Run
  by hand in a linked one, it writes its hooks where git does not read them
  (`epistem/annex-init-linked-worktree.md`).
- What was tested is in `epistem/pre-commit-try-repo.md`.

## Plain git hook

```bash
epistem hook install
```

```bash
epistem hook remove
```

`install` adds three lines to the repository's pre-commit hook, directly after the
interpreter line, so that an `exit` further down cannot skip them:

```sh
# epistem:begin
epistem check --staged || exit $?
# epistem:end
```

- The rest of the file is kept. With no hook file, `install` creates one. `remove`
  deletes a file that then runs nothing. Both can be run again without changing anything.
- The hooks directory is the one git uses, so `core.hooksPath` and linked worktrees work.
- `install` refuses a hook file that the pre-commit framework generated, and prints the
  local hook above. It also refuses a file that is not an executable shell script.
- The hook runs `epistem` from `PATH`. A commit fails when it is not there.
- `remove` looks only at the pre-commit hook file. If `pre-commit install` ran after
  `epistem hook install`, the block is in `pre-commit.legacy` and is deleted by hand.

## Agent rule and skill

[agent/](../agent/) holds a rule and five skills that go with the block in `AGENTS.md`.
The crate of each release holds the same files.

- [agent/rule.md](../agent/rule.md) says which text becomes a record, and gives the doc
  size limits, the exemption line, and how documents are stored. Copy it into the
  project and load it with the agent's instructions: in Claude Code, put it in
  [`.claude/rules/`](https://code.claude.com/docs/en/memory#organize-rules-with-claude/rules/)
  or import it with a line `@<path>` in `CLAUDE.md`. A harness without imports takes its
  text in `AGENTS.md`, outside the epistem block.
- [agent/skills/epistem/](../agent/skills/epistem/SKILL.md) has the commands,
  [agent/skills/epistemizer/](../agent/skills/epistemizer/SKILL.md) the procedure for
  converting a repository that already has docs, and
  [agent/skills/epistem-cleanup/](../agent/skills/epistem-cleanup/SKILL.md) the
  procedure for cleaning up a store that has grown.
  [agent/skills/epistem-to-global/](../agent/skills/epistem-to-global/SKILL.md) moves
  records from a repository to the user's global store, and
  [agent/skills/epistem-to-repo/](../agent/skills/epistem-to-repo/SKILL.md) moves them
  the other way. Claude Code installs them as one
  [plugin](https://code.claude.com/docs/en/plugins/install), with this repository as
  the marketplace:

```bash
claude plugin marketplace add eindiran/epistem
claude plugin install epistem@epistem
```

- The plugin follows the default branch. To get the skills of an installed release, add
  the marketplace at its tag: `eindiran/epistem#v<version>`.
- A harness that reads `SKILL.md` folders, or Claude Code without the plugin, takes a
  copy of each folder in its skills directory.

## Agent harness hooks

`epistem check --agent-hook` is for a hook that can send the agent back to work, and
`epistem list --state needs-recheck` for one whose output is added to the model's context
when a session starts.

- When the hook's input has `"stop_hook_active": true`, a failing run still prints and
  exits with 0. The agent was already sent back once, and a store it cannot fix must not
  hold the session open.
- Because the agent is held only once, the findings of a run that holds it end with a
  line that tells it to run `epistem check` again after its fix: correcting a stem raises
  `confidence-unchanged`. The line is left out of `--format json`, and when
  `annex-version` is the only failing finding, which is for the user to act on.
- `--agent-hook` waits up to two seconds for the harness to finish writing standard
  input, then goes on as if there were none.
- `epistem list` outside a git repository is an error, so configure the session-start
  hook per project.
- The check is fast enough to run at the end of every turn (`epistem/check-duration.md`).

| Harness | File | Events | Tested | Record |
| --- | --- | --- | --- | --- |
| Claude Code | `.claude/settings.json` | `Stop`, `SessionStart` | Six end-to-end runs (`epistem/stop-hook-live-runs.md`) | `epistem/claude-code-hook-contract.md` |
| Codex CLI | `.codex/hooks.json`, in a trusted project | `Stop`, `SessionStart` | No | `epistem/codex-hook-contract.md` |
| Gemini CLI | `.gemini/settings.json` | `AfterAgent` | No | `epistem/gemini-hook-contract.md` |

Claude Code and Codex CLI take the same configuration:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "epistem check --agent-hook"
          }
        ]
      }
    ],
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "epistem list --state needs-recheck"
          }
        ]
      }
    ]
  }
}
```

- In Claude Code, to check after each edit of a record as well, add a `PostToolUse`
  group with `"matcher": "Edit|Write"` and, on the handler, `"if": "Edit(**/epistem/**)"`.
  An edit made through a shell command does not trigger it. This was not run.

Gemini CLI has no session-start hook that takes plain text, so only the check is
configured:

```json
{
  "hooks": {
    "AfterAgent": [
      {
        "matcher": "*",
        "hooks": [
          {
            "name": "epistem-check",
            "type": "command",
            "command": "epistem check --agent-hook"
          }
        ]
      }
    ]
  }
}
```

## CI

For a record without `judged`, `confidence-unchanged` compares stems with `HEAD` by
default, which in CI is the commit under test, so it finds nothing there. Pass the
branch point, with the repository's default branch in place of `<branch>`:

```bash
epistem check --strict --base "$(git merge-base origin/<branch> HEAD)"
```

`--strict` is optional. It makes a warning fail the job, such as an expired stem.

## Staged runs

- git runs the hook for `git commit -a` and `git commit <path>` with a temporary index.
  The check reads that index, so it sees what the commit will record.
- The artifact checks still ask git and git-annex about the repository, so they see
  annexed files as they are there.
- When the store is in the work tree and none of it is staged, the run says so, names
  `git add epistem AGENTS.md`, and exits with 0.
- A `source` stem's file has to be staged with the record, unless the stem has `rev` and
  reads a commit. A file that is in the work tree and not in the index is reported with
  `git add <path>` as the fix, and so is a file that matches the stem in the work tree
  and not as it is staged.
- A record and the block that lists it have to be staged together. When only one is,
  the `index-block` finding names the file to `git add`. A record added with
  `git add --intent-to-add` counts as not staged, as the commit leaves it out.
- The run stops with exit code 2 while a path of the store, or a file that a `source`
  stem cites, has an unresolved merge. It names each such path once.
- A staged `.epistem-*.tmp` file fails the run (`temporary-file`), with
  `git rm --cached <path>` as the fix.

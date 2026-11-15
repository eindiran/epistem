# Running epistem check automatically

`epistem check` is meant to run without being asked: before each commit, in CI, and from
the hooks of an agent harness. This page gives the configuration for each and says what
was tested.

## What the check needs to be told

| Flag | Use it when | Effect |
| --- | --- | --- |
| `--staged` | Checking a commit | Records, `AGENTS.md`, and the files that `source` stems cite are read from the git index. Unstaged edits and untracked files are ignored. The confidence comparison is the index against `--base` |
| `--base <rev>` | CI | The revision that stems are compared with for `confidence-unchanged`. Default `HEAD` |
| `--strict` | Warnings should fail the run | A warning fails the run as an error does |
| `--format json` | A program reads the result | One JSON object: `findings` (each with `severity`, `check`, `location`, `message`), `errors`, `warnings` |
| `--agent-hook` | An agent harness runs the check | A failing run prints the findings on standard error and exits with 2. A passing run prints nothing |

Exit codes without `--agent-hook`: 0 when the run passes, 1 when it fails, 2 when the
check could not run.

A repository with no store passes: with no `epistem/` directory and no epistem block in
`AGENTS.md`, `epistem check` prints one line saying so and exits with 0. A hook that is
set up for every repository does not fail in the ones that have no store.

Without `--staged` the check reads the work tree. A commit records the index, so a hook
that reads the work tree can pass a commit that records a broken record, and can refuse
a commit because of an untracked draft that is not part of it.

## pre-commit framework

This repository defines a hook, `epistem-check`, for [pre-commit](https://pre-commit.com).
It runs `epistem check --staged`. pre-commit builds epistem from the repository with
`cargo`, which has to be on `PATH`.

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
- Run `epistem init` before `pre-commit install`. pre-commit then keeps git-annex's own
  pre-commit hook as `pre-commit.legacy` and runs both. In the other order git-annex
  does not add its hook.

Tested with `pre-commit try-repo` against a copy of this repository: the hook built,
passed on a clean store, ignored an untracked draft, and failed on a broken record that
was staged while the work tree had it fixed.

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

- The rest of the file is kept, such as the line git-annex puts there. With no hook file,
  `install` creates one.
- `remove` takes the three lines out, and deletes a file that then runs nothing.
- Both can be run again without changing anything.
- The hooks directory is the one git uses, so `core.hooksPath` and linked worktrees
  work.
- `install` refuses a hook file that the pre-commit framework generated, and prints the
  local hook above to add to `.pre-commit-config.yaml`. It also refuses a file that is
  not a shell script or is not executable.
- The hook runs `epistem` from `PATH`. A commit fails when it is not there.

git runs hooks for `git commit -a` and `git commit <path>` with a temporary index. The
check reads that index, so it sees what the commit will record.

## Agent harness hooks

Two commands are made for agent hooks.

`epistem check --agent-hook` is for a hook that can send the agent back to work:

- A failing run prints the findings on standard error and exits with 2, which is how
  the harnesses below take a reason to continue. A check that could not run does the
  same. One case is a repository that git refuses to use, such as a checkout owned by
  another user: the hook prints git's message.
- The findings of such a run end with one line that tells the agent to run
  `epistem check` again after its fix and to fix what that reports. A fix can raise a
  new finding: correcting a stem raises `confidence-unchanged`. The second stop is not
  held, so the agent would not be shown it. The line is left out of `--format json`,
  and when the only failing finding is `annex-version`, which tells the agent to report
  the git-annex version to the user and to install nothing.
- A passing run prints nothing and exits with 0. So does a run in a repository with no
  store, or in a directory that is not in a repository.
- It reads the hook's JSON input from standard input. When that has
  `"stop_hook_active": true`, a failing run still prints and exits with 0. The agent
  was already sent back once, and a store it cannot fix must not hold the session open.
- Warnings do not fail the run unless `--strict` is given.

`epistem list --state needs-recheck` is for a hook whose output is added to the model's
context at the start of a session. It prints one line per record that needs a recheck,
then a line saying that `epistem show <id>` tells how to recheck one. It prints nothing
when no record needs a recheck.

The check takes between 0.1 and 0.2 s on a store of four records, so running it at the
end of every turn is cheap.

What was tested in this repository is the commands' side: the exit codes, which stream
the findings go to, and the handling of standard input, in `tests/cli.rs`. The wiring
into each harness below is taken from the harness's own hooks reference as read on
2026-11-14.

### Claude Code

In `.claude/settings.json` of the project, from the
[hooks reference](https://code.claude.com/docs/en/hooks):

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

| Event | What the reference says |
| --- | --- |
| `Stop` | Exit code 2 prevents Claude from stopping, and standard error is given to it as the reason to continue. The input has `stop_hook_active`. After eight continuations in a row the next block is overridden |
| `SessionStart` | Plain text on standard output with exit code 0 is added to Claude's context |
| `PostToolUse` | Exit code 2 shows standard error to Claude after the tool has run |

- To check after each edit of a record as well, add a `PostToolUse` group with
  `"matcher": "Edit|Write"` and, on the handler, `"if": "Edit(**/epistem/**)"`. An edit
  made through a shell command does not trigger it.
- The reference says an exit code of 2 is treated as a non-blocking error when standard
  error reports a missing file, such as `No such file or directory`. A check that
  cannot read a file could print that.
- Other non-zero exit codes do not reach the model, which is why `--agent-hook` uses 2.

Run end to end on 2026-11-14 with Claude Code 2.1.321 and `claude-haiku-5-5`, in
scratch repositories with this configuration. Six runs, and each ended with a store that
passes `epistem check`:

- A record made stale by the agent's own task: the agent corrected the quote, the `Stop`
  hook reported `confidence-unchanged`, and the agent set `assessed` before it stopped.
- A record that was stale at the start: the `SessionStart` output listed it, and the
  agent corrected it during its task.
- A stale record with only the `Stop` hook configured and `AGENTS.md` not loaded, four
  runs: the hook reported `source-drift` as stop hook feedback, and the agent corrected
  the quote. It then ran `epistem check` itself, as the last line of the feedback asks,
  and cleared the `confidence-unchanged` that its correction had raised.
- A warning does not reach the model without `--strict`.
- `PostToolUse` was not run.

### Codex CLI

Untested. From the [Codex hooks page](https://developers.openai.com/codex/hooks), in
`.codex/hooks.json` of the project:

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

- `Stop`: exit code 2 with a reason on standard error makes Codex continue with that
  reason as the prompt. The input has `stop_hook_active`. Exit code 0 with no output is
  success, and plain text on standard output would be invalid for this event, which a
  passing `--agent-hook` run never prints.
- `SessionStart`: plain text on standard output is added as developer context.
- Project hooks load only when the project's `.codex/` layer is trusted, and a hook has
  to be reviewed in Codex before it runs.

### Gemini CLI

Untested. From the [Gemini CLI hooks documentation](https://geminicli.com/docs/hooks/),
in `.gemini/settings.json` of the project:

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

- `AfterAgent`: exit code 2 rejects the response and starts a retry turn with standard
  error as the feedback. The input has `stop_hook_active`.
- `SessionStart` does not take plain text for the model. Text that is not JSON is shown
  to the user, and context for the model has to be a JSON object with
  `hookSpecificOutput.additionalContext`. `epistem list --state` does not print that, so
  it needs a wrapper there.
- On 2026-11-14 the documentation site said that Gemini CLI was replaced by another
  tool for some accounts. That tool's hooks were not looked at.

## CI

`confidence-unchanged` compares stems with `HEAD` by default, which in CI is the commit
under test, so it finds nothing there. Pass the branch point, with the repository's
default branch in place of `<branch>`:

```bash
epistem check --strict --base "$(git merge-base origin/<branch> HEAD)"
```

`--strict` is optional. It makes a warning fail the job, such as an expired stem.
`--format json` gives the findings to a later step.

## Limits

- `--staged` still asks git-annex about the repository, so the artifact checks see
  annexed files as they are there.
- `--staged` stops with exit code 2 while a path of the store, or a file a `source` stem
  cites, has an unresolved merge. It names each such path once. Resolve the merge and
  stage the result first.
- A `source` stem's file has to be staged with the record. `check --staged` reports a
  file that is in the work tree and not in the index, with `git add <path>` as the fix.
- A record and the block that lists it have to be staged together. When only one is
  staged, the `index-block` finding names the file to `git add`. A record added with
  `git add --intent-to-add` counts as not staged, as the commit leaves it out.
- A staged `.epistem-*.tmp` file fails the run (`temporary-file`). It is a leftover of
  a command that was stopped while it wrote.
- `--agent-hook` waits up to two seconds for the harness to finish writing standard
  input, then goes on as if there were none.
- `epistem list` outside a git repository is an error. Configure the session-start hook
  per project, in a repository.
- `epistem hook remove` looks only at the pre-commit hook file. If `pre-commit install`
  ran after `epistem hook install`, the block is in `pre-commit.legacy` and has to be
  deleted by hand.

+++
id = "claude-code-hook-contract"
topic = "how a Claude Code hook gets its message to the model"
confidence = "high"
assessed = "2026-11-14"
recheck = "Read the sections that the stems name at https://code.claude.com/docs/en/hooks."

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Exit code 2 behavior per event"
quote = "| `Stop` | Yes | Prevents Claude from stopping, continues the conversation |"
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Exit code output"
quote = "| [Plain text](#exit-code-0), or nothing | Success | Blocking error. Your stderr is the reason | Non-blocking error. The notice carries the first line of your stderr |"
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Exit code output"
quote = "**`Stop`, `SubagentStop`, `TaskCompleted`, and a plugin's `UserPromptSubmit` hook**: when your hook exits 2 with nothing on stdout and its stderr says a file is missing, such as `No such file or directory`, Claude Code treats the run as a non-blocking error."
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Stop"
quote = "The `stop_hook_active` field is `true` when Claude Code is already continuing as a result of a stop hook."
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Stop"
quote = "after stop hooks have continued the turn eight times in a row, Claude Code overrides the next block and ends the turn."
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "Claude Code hooks reference"
revision = "code.claude.com/docs/en/hooks as served 2026-11-14"
locator = "Exit code 0"
quote = "**`UserPromptSubmit`, `UserPromptExpansion`, `SessionStart`, and `PostModelSwitch`**: Claude Code adds plain-text stdout as context that Claude can see and act on."
observed = "2026-11-14"
+++

In Claude Code a `Stop` hook that exits with 2 keeps Claude working with the hook's standard error as the reason, and any other failing exit code does not reach the model. A `SessionStart` hook's plain standard output is added to the context. That is why `epistem check --agent-hook` exits with 2 and prints on standard error, and why `epistem list --state needs-recheck` prints plain text.

High for what the reference says: read on the day recorded. What Claude Code did in practice is in `stop-hook-live-runs`.

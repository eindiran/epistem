+++
id = "codex-hook-contract"
topic = "how a Codex CLI hook gets its message to the model"
confidence = "medium"
assessed = "2026-12-21"
judged = "2451356c07e52f39"
recheck = "Read the Stop and SessionStart sections at https://developers.openai.com/codex/hooks, then run a session with the configuration in documentation/hooks.md and a failing store."

[[stem]]
provenance = "document"
title = "Codex hooks"
revision = "developers.openai.com/codex/hooks as served 2026-12-21"
locator = "Stop"
quote = "Stop expects JSON on stdout when it exits 0. Plain text output is invalid for this event."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Codex hooks"
revision = "developers.openai.com/codex/hooks as served 2026-12-21"
locator = "Stop"
quote = "You can also use exit code 2 and write the continuation reason to stderr."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Codex hooks"
revision = "developers.openai.com/codex/hooks as served 2026-12-21"
locator = "Stop, input field stop_hook_active"
quote = "Whether this turn was already continued by Stop"
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Codex hooks"
revision = "developers.openai.com/codex/hooks as served 2026-12-21"
locator = "SessionStart"
quote = "Plain text on stdout is added as extra developer context."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Codex hooks"
revision = "developers.openai.com/codex/hooks as served 2026-12-21"
locator = "Where Codex looks for hooks"
quote = "Codex checks .codex directories from the project root to the working directory and loads hooks only from trusted project layers."
observed = "2026-12-21"
+++

The Codex hooks page describes the contract that epistem relies on in Claude Code: a `Stop` hook that exits with 2 continues the turn with standard error as the reason, plain text on its standard output is invalid, and a `SessionStart` hook's plain standard output becomes developer context. Project hooks load only in a trusted project.

Medium: read from the page on the day recorded. epistem has not been run under Codex.

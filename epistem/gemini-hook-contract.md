+++
id = "gemini-hook-contract"
topic = "how a Gemini CLI hook gets its message to the model"
confidence = "medium"
assessed = "2026-12-21"
judged = "c364c6b628c2a2a8"
recheck = "Read the AfterAgent and SessionStart sections at https://geminicli.com/docs/hooks/reference/, then run a session with the configuration in documentation/hooks.md and a failing store."

[[stem]]
provenance = "document"
title = "Gemini CLI hooks reference"
revision = "geminicli.com/docs/hooks/reference as served 2026-12-21"
locator = "AfterAgent"
quote = "Exit Code 2 (Retry): Rejects the response and triggers an automatic retry turn using stderr as the feedback prompt."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Gemini CLI hooks reference"
revision = "geminicli.com/docs/hooks/reference as served 2026-12-21"
locator = "AfterAgent"
quote = "stop_hook_active: (boolean) Indicates if this hook is already running as part of a retry sequence."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Gemini CLI hooks reference"
revision = "geminicli.com/docs/hooks/reference as served 2026-12-21"
locator = "SessionStart"
quote = "hookSpecificOutput.additionalContext: (string) Interactive: Injected as the first turn in history."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Gemini CLI hooks reference"
revision = "geminicli.com/docs/hooks/reference as served 2026-12-21"
locator = "Exit codes"
quote = "Silence is Mandatory: Your script must not print any plain text to stdout other than the final JSON."
observed = "2026-12-21"

[[stem]]
provenance = "document"
title = "Gemini CLI hooks reference"
revision = "geminicli.com/docs/hooks/reference as served 2026-12-21"
locator = "site banner"
quote = "Gemini CLI was replaced by Antigravity CLI on June 18th, 2026."
observed = "2026-12-21"
+++

In Gemini CLI an `AfterAgent` hook that exits with 2 rejects the response and starts a retry turn with standard error as the feedback. A `SessionStart` hook gives the model context only as JSON, so `epistem list --state needs-recheck`, which prints plain text, needs a wrapper there.

Medium: read from the reference on the day recorded. epistem has not been run under Gemini CLI, and the site says that Antigravity CLI replaced it for some accounts. That tool's hooks were not read.

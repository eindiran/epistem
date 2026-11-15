+++
id = "stop-hook-live-runs"
topic = "what Claude Code did with the check as its Stop hook"
confidence = "low"
assessed = "2026-11-14"
recheck = "In a scratch repository with the two hooks from documentation/hooks.md and a record that quotes a line the task changes, run Claude Code on the task and then `epistem check`."

[[stem]]
provenance = "document"
title = "epistem documentation/hooks.md"
revision = "commit 93222dc"
locator = "Agent harness hooks, Claude Code"
quote = '''
Run end to end on 2026-11-14 with Claude Code 2.1.321 and `claude-haiku-5-5`, in scratch repositories with this configuration. Six runs, and each ended with a store that passes `epistem check`:

- A record made stale by the agent's own task: the agent corrected the quote, the `Stop` hook reported `confidence-unchanged`, and the agent set `assessed` before it stopped.
- A record that was stale at the start: the `SessionStart` output listed it, and the agent corrected it during its task.
- A stale record with only the `Stop` hook configured and `AGENTS.md` not loaded, four runs: the hook reported `source-drift` as stop hook feedback, and the agent corrected the quote. It then ran `epistem check` itself, as the last line of the feedback asks, and cleared the `confidence-unchanged` that its correction had raised.
- A warning does not reach the model without `--strict`.
- `PostToolUse` was not run.'''
observed = "2026-11-14"
+++

With `epistem check --agent-hook` as the `Stop` hook, Claude Code 2.1.321 with claude-haiku-5-5 ended six of six scratch-repository runs on 2026-11-14 with a store that passes `epistem check`. That includes the `confidence-unchanged` finding that the agent's own correction of a quote raised.

Low: taken from the write-up in documentation/hooks.md before it was shortened. The transcripts are not in the repository and the runs were not repeated.

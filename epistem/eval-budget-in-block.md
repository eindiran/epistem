+++
id = "eval-budget-in-block"
topic = "why the block does not state the size limits of the store"
confidence = "medium"
assessed = "2026-11-14"
recheck = "Compare with the table and H19 under Results, Write volume, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = '''
| `gate` | 9/18 | 0/18 |
| `budget` | 2/18 | 0/18 |'''
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = "| H19 | Holds. The limit also suppresses the note it has room for: 2/18 against 9/18 with the gate alone (p = 0.027) for `claude-haiku-5-5` |"
observed = "2026-11-14"
+++

Stating a size limit for the store in the always-loaded text suppresses note writing even when the limit leaves room for one more note: 2 of 18 runs added it against 9 of 18 with the gate alone on claude-haiku-5-5, and 0 of 18 on claude-sonnet-5-5. So `epistem check` enforces the limits and the block does not print them.

Medium: one fixture, a limit of 5 notes on a store of 4, 18 runs per model.

+++
id = "eval-budget-in-block"
topic = "why the block does not state the size limits of the store"
confidence = "medium"
assessed = "2026-11-15"
judged = "75a4b595101a88b1"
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
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = "| H19 | Holds. The limit also suppresses the note it has room for: 2/18 against 9/18 with the gate alone (p = 0.027) for `claude-haiku-5-5` |"
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Runs with a non-empty added_entries, per invitation arm, in results.jsonl of runs/20261114-external-volume-haiku-sandbox and -sonnet-sandbox in the stored archive"
value = "budget arm: 2 of 18 (claude-haiku-5-5), 0 of 18 (claude-sonnet-5-5); gate arm: 9 of 18, 0 of 18"
uncertainty = "Counts; 18 runs per arm and model"
samples = 72
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

Stating a size limit for the store in the always-loaded text suppresses note writing even when the limit leaves room for one more note: 2 of 18 runs added it against 9 of 18 with the gate alone on claude-haiku-5-5, and 0 of 18 on claude-sonnet-5-5. So `epistem check` enforces the limits and the block does not print them.

Medium: one fixture, a limit of 5 notes on a store of 4, 18 runs per model.

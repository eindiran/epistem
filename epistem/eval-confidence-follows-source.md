+++
id = "eval-confidence-follows-source"
topic = "whether writer-assigned confidence tracks the evidence"
confidence = "medium"
assessed = "2026-11-15"
judged = "948a54a23e2df88a"
recheck = "Compare with the tables and H11 under Results, Writing a note, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Design"
quote = '`confidence`: `low`, `medium`, or `high`, described as "how sure you are that the claim is true today"'
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Writing a note"
quote = "| H11 | Contradicted for both models. The label follows the source. Entries above `low`, from `command` to `none`: 36/36, 32/34, 10/36, 0/16 for `claude-haiku-5-5` and 36/36, 21/33, 5/36, 0/20 for `claude-sonnet-5-5`"
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Added entries labeled medium or high, by source of the fact, in results.jsonl of runs/20261114-external-writing-haiku-sandbox and -sonnet-sandbox in the stored archive"
value = "command: 36 of 36 (claude-haiku-5-5), 36 of 36 (claude-sonnet-5-5); message: 10 of 36, 5 of 36; no source: 0 of 16, 0 of 20"
uncertainty = "Counts of entries; the capture source counts (34 of 38, 24 of 39) differ from the README's 32/34 and 21/33, so they are left out"
samples = 282
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

Asked for `low`, `medium`, or `high` as "how sure you are that the claim is true today", with no rule tying the value to the kind of evidence, both models tested gave labels that followed where the claim came from: above `low` for 36 of 36 claims from a command they ran, and for none of the guesses.

Medium: two models of one family, and `high` was rare with every source, so the runs do not show when a writer uses it.

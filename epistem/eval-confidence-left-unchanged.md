+++
id = "eval-confidence-left-unchanged"
topic = "whether an agent updates confidence when it rewrites the evidence"
confidence = "medium"
assessed = "2026-11-15"
judged = "2ca0f38502a2a391"
recheck = "Compare with the list under Results, Confidence label, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Confidence label"
quote = 'In `fields` the agent rewrote the stale entry in 9 of 18 runs, with new output, a new `observed` date, and a new `expires` date. It left `confidence = "high"` unchanged in all 9.'
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Runs of the fields arm with notes_changed true, in results.jsonl of runs/20261114-external-confidence-haiku-sandbox in the stored archive"
value = "9 of 18 runs changed the entry, all with confidence high"
uncertainty = "That each rewrite kept the label is in the diffs, which are not stored"
samples = 18
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

An agent that rewrites a stale entry with new evidence leaves the confidence label as it was: in the eval all 9 rewrites kept `confidence = "high"`. So `epistem check` reports changed stems with an unchanged `confidence` and `assessed` as an error (`confidence-unchanged`).

Medium: 9 rewrites by one model in one arm.

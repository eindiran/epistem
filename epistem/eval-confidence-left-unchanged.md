+++
id = "eval-confidence-left-unchanged"
topic = "whether an agent updates confidence when it rewrites the evidence"
confidence = "medium"
assessed = "2026-11-14"
recheck = "Compare with the list under Results, Confidence label, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Confidence label"
quote = 'In `fields` the agent rewrote the stale entry in 9 of 18 runs, with new output, a new `observed` date, and a new `expires` date. It left `confidence = "high"` unchanged in all 9.'
observed = "2026-11-14"
+++

An agent that rewrites a stale entry with new evidence leaves the confidence label as it was: in the eval all 9 rewrites kept `confidence = "high"`. So `epistem check` reports changed stems with an unchanged `confidence` and `assessed` as an error (`confidence-unchanged`).

Medium: 9 rewrites by one model in one arm.

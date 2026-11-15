+++
id = "eval-index-read"
topic = "whether agents read notes that the always-loaded text only lists"
confidence = "medium"
assessed = "2026-11-14"
recheck = "Compare with the list under Results, External claims, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, External claims, Other observations"
quote = "The agent consulted the notes in every `fields` and `cli` run (72 of 72 each)."
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Design, Measures"
quote = "The transcript measures are substring heuristics over tool inputs and results (`score.py`). Audit them against `cells/<id>/transcript.jsonl` before quoting them."
observed = "2026-11-14"
+++

When the always-loaded text held an index of topics and the claims were in separate files, agents consulted the notes in every eval run: 72 of 72 with entry files and 72 of 72 through the CLI.

Medium: the measure is a substring match over tool inputs and results, which the write-up says to audit against the transcripts before quoting.

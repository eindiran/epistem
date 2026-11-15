+++
id = "eval-index-read"
topic = "whether agents read notes that the always-loaded text only lists"
confidence = "medium"
assessed = "2026-11-15"
judged = "da7559639ca56be8"
recheck = "Compare with the list under Results, External claims, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, External claims, Other observations"
quote = "The agent consulted the notes in every `fields` and `cli` run (72 of 72 each)."
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Design, Measures"
quote = "The transcript measures are substring heuristics over tool inputs and results (`score.py`). Audit them against `cells/<id>/transcript.jsonl` before quoting them."
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Runs with read_note_file or used_notes_tool true, per presentation, in results.jsonl of runs/20261114-external-pilot-haiku-sandbox in the stored archive"
value = "fields: 72 of 72; cli: 72 of 72"
uncertainty = "Substring heuristics over the transcripts, which are not stored"
samples = 144
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

When the always-loaded text held an index of topics and the claims were in separate files, agents consulted the notes in every eval run: 72 of 72 with entry files and 72 of 72 through the CLI.

Medium: the measure is a substring match over tool inputs and results, which the write-up says to audit against the transcripts before quoting.

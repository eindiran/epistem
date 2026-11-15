+++
id = "eval-runs"
topic = "the agent-docs eval runs, and the stored copy of their results"
confidence = "high"
recheck = "Unpack the stored archive and count the rows of each results.jsonl, and the run.json fields."

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Rows of each results.jsonl and fields of each run.json in the stored archive, counted with a script"
value = "26 runs with results, 1732 cells, 2 loading runs; models claude-haiku-5-5 and claude-sonnet-5-5; Claude Code 2.1.269 and 2.1.321"
uncertainty = "None for the counts"
samples = 28
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "agent-docs commit 55d0f18, sha256 1cbacaa433ee"
locator = "Running"
quote = "Output goes to `runs/<timestamp>-<preset>/` (gitignored)"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"
+++

The agent-docs eval ran on 2026-11-13 and 2026-11-14: 26 run directories with 1732
result rows, one per cell, and 2 loading-matrix runs, with claude-haiku-5-5 and
claude-sonnet-5-5 under Claude Code 2.1.269 and 2.1.321. The results files of every run
(results.jsonl, run.json, notes-log.jsonl, loading.jsonl) are stored here as one
archive, which the eval records cite. The transcripts and diffs are not stored; they
stay in the agent-docs clone that ran them, where eval/runs/ is git-ignored.

High: counted from the files in the archive on the day recorded. The archive holds
results, not the transcripts that the transcript measures were scored from.

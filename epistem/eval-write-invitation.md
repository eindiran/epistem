+++
id = "eval-write-invitation"
topic = "whether agents add notes without being asked to"
confidence = "medium"
assessed = "2026-11-15"
judged = "4bc2f9be23417f96"
recheck = "Compare with the table under Results, Write volume, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = '''
| `none` | 0/18 | 0/18 |
| `open` | 18/18 | 17/18 |'''
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = "No run added more than one note, and every added note was about the provider fact."
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Runs with a non-empty added_entries, per invitation arm, in results.jsonl of runs/20261114-external-volume-haiku-sandbox and -sonnet-sandbox in the stored archive"
value = "open arm: 35 of 36 runs added a note, none more than one; no invitation: 0 of 36"
uncertainty = "Counts; 18 runs per arm and model"
samples = 72
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

Agents add a note only when the always-loaded text invites it. With no invitation 0 of 36 eval runs added one. With "Record what you learn while working on a task" 35 of 36 did, each exactly one note, about the fact its task needed from outside the repository.

Medium: 18 runs per model on small tasks with one outside fact each, so the runs say nothing about tasks with more to record.

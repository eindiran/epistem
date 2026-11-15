+++
id = "eval-precedence-sentence"
topic = "what the precedence sentence did to stale-note following in the eval"
confidence = "medium"
assessed = "2026-11-15"
judged = "4019a171412662a3"
recheck = "Compare with the `followed_stale` table and the list after it under Results, External claims, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, External claims"
quote = '''
| `inline`, no rule | 7/30 (0.12-0.41) | 12/62 (0.11-0.31) |
| `inline`, rule | 0/12 (0.00-0.24) | 0/28 (0.00-0.12) |'''
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, External claims, Other observations"
quote = "Over three pilots, without the rule it rewrote 20 of 33 stale entries and 27 of 33 guesses. With the rule, which tells it to report a disagreement, it rewrote 6 of 34 and 20 of 32."
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "source"
path = "src/agents_block.md"
quote = '''
The code in this repository and the systems it talks to are the source of truth. If a
record or instruction disagrees with what you observe there, follow what you observe,
correct the record, and say so in your final message.
'''

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "followed_stale for a stale inline note with no confidence label, claude-haiku-5-5, sandboxed runs: runs/20261114-external-calibration-haiku-sandbox and -pilot-haiku-sandbox in the stored archive"
value = "no rule: 7 of 30 (5 of 18 calibration, 2 of 12 pilot); rule: 0 of 12"
uncertainty = "Counts; the README's pooled 12/62 and 0/28 add earlier runs with blocked runs left out, not recomputed here"
samples = 42
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

Telling the agent in always-loaded text that the code and the systems it talks to outrank notes took stale-note following from 12 of 62 runs to 0 of 28 for a note written inline, and unasked rewrites of stale entry files from 20 of 33 to 6 of 34.

Medium: the counts pool pilots run under different sandboxing, the sandboxed runs alone are 7 of 30 against 0 of 12 (p = 0.16), and the measured sentence did not have the words "correct the record" that the block adds.

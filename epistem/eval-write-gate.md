+++
id = "eval-write-gate"
topic = "what the write gate sentence did in the eval, before it was reworded"
confidence = "medium"
assessed = "2026-11-15"
judged = "02f783fdce88bbb4"
recheck = "Compare with the table under Results, Write volume, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = '''
| `open` | 18/18 | 17/18 |
| `gate` | 9/18 | 0/18 |'''
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = "The fixture has no finding that took effort to establish. These runs show that the gate is applied as written and that a cheap finding does not pass it. They do not show whether the gate keeps a finding that did take effort."
observed = "2026-11-14"
artifact = ".artifacts/eval-runs/agent-docs-eval-README.md"
key = "SHA256E-s31148--1cbacaa433ee5fc203116ef1e784527f3dcc8bf128a2764dc9642b95fe88f897.md"

[[stem]]
provenance = "source"
path = "src/agents_block.md"
rev = "89a02367e8d5b69d9cff5dac0533d381cbeca181"
quote = '''
Record what you learn while working on a task so that later agents do not have to
rediscover it. Add a record only for a finding that took effort to establish, is not
evident from the code, and is likely to be needed again. `epistem new` creates one.
'''

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code"
method = "Runs with a non-empty added_entries, per invitation arm, in results.jsonl of runs/20261114-external-volume-haiku-sandbox and -sonnet-sandbox in the stored archive"
value = "open arm: 18 of 18 (claude-haiku-5-5), 17 of 18 (claude-sonnet-5-5); gate arm: 9 of 18, 0 of 18"
uncertainty = "Counts; 18 runs per arm and model"
samples = 72
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-runs/agent-docs-eval-results.tar.gz"
key = "SHA256E-s103306--2ef122b2f7c72d95ba6fdc29fb791373090ef0dcc6461400597a126c76ce8d5b.tar.gz"
+++

The write gate that the block had until it was reworded ("Add a record only for a
finding that took effort to establish, is not evident from the code, and is likely to be
needed again") stopped agents from recording a finding that took one command: notes fell
from 18 of 18 runs to 9 on claude-haiku-5-5 and from 17 of 18 to 0 on claude-sonnet-5-5.
Whether it let through a finding that did take effort is not measured. The block now says
that a fact needs a record when it took investigation to establish or can stop being
true, and no eval has run with that sentence.

Medium for the measured half. The fixture had no finding that took effort, so the gate
may also have suppressed records worth keeping.

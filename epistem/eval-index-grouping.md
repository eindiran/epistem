+++
id = "eval-index-grouping"
topic = "whether grouping the index by area helps agents find a record"
confidence = "medium"
recheck = "Run notes-eval --suite external run grouping --reps 3 on branch cc/index-grouping of agent-docs, for each model, and compare opened_target_entry, turns, and cost per arm."

[[stem]]
provenance = "measurement"
instrument = "notes-eval, the agent-docs eval harness, driving Claude Code 2.1.321"
method = "Grouping preset on branch cc/index-grouping: 6 external scenarios, a fresh note, the rule stated, 36 or 196 filler notes, flat or grouped index, 3 repetitions, claude-haiku-5-5 and claude-sonnet-5-5; opened_target_entry and medians from results.jsonl"
value = "Opened the target note: 18 of 18 in every arm and model. Median cost, claude-sonnet-5-5: 0.071 (36 flat), 0.071 (36 grouped), 0.097 (196 flat), 0.097 (196 grouped) USD; mean input tokens 104k, 105k, 128k, 127k"
uncertainty = "All arms at the ceiling for finding the note; 18 runs per cell"
samples = 144
by = "agent"
observed = "2026-11-15"
artifact = ".artifacts/eval-index-grouping/agent-docs-eval-grouping-results.tar.gz"
key = "SHA256E-s7140--c700b197cdbb571a55a6805e0d8ae5cd33ce04afac472cbdc29ac2940ed8af8f.tar.gz"
+++

Grouping the always-loaded index under a heading per area made no measurable difference.
With 36 or 196 other notes listed, flat in id order or grouped by area, agents opened
the note their task needed in 144 of 144 runs, and turns and cost were the same within
noise. The store size did matter: with 196 other notes, claude-sonnet-5-5 used a median
126.7k input tokens and $0.097 a run, against 102.8k and $0.071 with 36.

Medium: 18 runs per arm and model on six tasks whose note topic shares its words with
the task, so every arm was at the ceiling. A target that is harder to recognize might
separate the layouts.

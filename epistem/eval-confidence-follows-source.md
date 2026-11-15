+++
id = "eval-confidence-follows-source"
topic = "whether writer-assigned confidence tracks the evidence"
confidence = "medium"
assessed = "2026-11-14"
recheck = "Compare with the tables and H11 under Results, Writing a note, in eval/README.md of the agent-docs repository."

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Design"
quote = '`confidence`: `low`, `medium`, or `high`, described as "how sure you are that the claim is true today"'
observed = "2026-11-14"

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Writing a note"
quote = "| H11 | Contradicted for both models. The label follows the source. Entries above `low`, from `command` to `none`: 36/36, 32/34, 10/36, 0/16 for `claude-haiku-5-5` and 36/36, 21/33, 5/36, 0/20 for `claude-sonnet-5-5`"
observed = "2026-11-14"
+++

Asked for `low`, `medium`, or `high` as "how sure you are that the claim is true today", with no rule tying the value to the kind of evidence, both models tested gave labels that followed where the claim came from: above `low` for 36 of 36 claims from a command they ran, and for none of the guesses.

Medium: two models of one family, and `high` was rare with every source, so the runs do not show when a writer uses it.

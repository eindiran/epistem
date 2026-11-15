+++
id = "eval-write-invitation"
topic = "whether agents add notes without being asked to"
confidence = "medium"
assessed = "2026-11-14"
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

[[stem]]
provenance = "document"
title = "agent-docs eval/README.md"
revision = "sha256 1cbacaa433ee (untracked working copy, 2026-11-14)"
locator = "Results, Write volume"
quote = "No run added more than one note, and every added note was about the provider fact."
observed = "2026-11-14"
+++

Agents add a note only when the always-loaded text invites it. With no invitation 0 of 36 eval runs added one. With "Record what you learn while working on a task" 35 of 36 did, each exactly one note, about the fact its task needed from outside the repository.

Medium: 18 runs per model on small tasks with one outside fact each, so the runs say nothing about tasks with more to record.

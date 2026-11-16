+++
id = "live-run-epistemizer-trial"
topic = "what one trial conversion with the epistemizer skill produced"
confidence = "medium"
recheck = "Have a fresh agent follow agent/skills/epistemizer/SKILL.md on a copy of a repository that has no store, then run epistem check and epistem list there."

[[stem]]
provenance = "message"
who = "the agent that ran the trial conversion"
where = "its report in the session of 2026-11-15"
quote = "I read the repo's `.pre-commit-config.yaml`, ran `epistem hook install` anyway, then had to run `epistem hook remove`. This cost one detour."
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the agent that ran the trial conversion"
where = "its report in the session of 2026-11-15"
quote = "Three `epistem new` calls failed with, for example, `` `topic` is 89 characters, over the limit of 80: shorten it [budget] ``."
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the harness, in the notice that the trial agent had finished"
where = "the session of 2026-11-15"
quote = "<subagent_tokens>138545</subagent_tokens><tool_uses>29</tool_uses><duration_ms>213621</duration_ms>"
observed = "2026-11-15"
expires = "2026-12-15"
+++

A fresh agent that followed the first draft of the epistemizer skill converted a small
Python repository, five docs of 513 lines, in 214 seconds with 29 tool calls: 10
records, 3 of them without stems, the README cut from 175 lines to 99, and a store that
passes epistem check. It found no wrong statement in the docs. Its detours were running
epistem hook install in a repository that uses the pre-commit framework, and three
topics over 80 characters, and the skill now covers both.

Medium: one run on claude-sonnet-5-5, on a repository whose docs were short and current.
The record count and the check result were read from the converted copy afterward, where
the agent had reported 11 records. A repository with long docs, notes files, or
documents to store is untried, and so is the revised skill.

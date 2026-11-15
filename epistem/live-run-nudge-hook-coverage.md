+++
id = "live-run-nudge-hook-coverage"
topic = "when the epistem-nudge hook added context in two live runs"
confidence = "medium"
recheck = "Not a command. Run a session with the hook in a repository with a store and note which tool calls carry its context."

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its first report to the coordinating session, 2026-11-15"
quote = "Every Write of a Markdown file carried `PreToolUse:Write` context"
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that set up an epistem store in a firmware and hardware repository"
where = "its first report to the coordinating session, 2026-11-15"
quote = "Nothing fired for Markdown changed through Bash: the records, and the doc edits done with a script."
observed = "2026-11-15"
expires = "2027-11-15"

[[stem]]
provenance = "message"
who = "the session that cut epistem's own docs and moved their findings into records"
where = "its report to the coordinating session, 2026-11-14"
quote = "It did not fire for Markdown changed through Bash: the 21 records written by `epistem` commands, and the later doc trims done with a script."
observed = "2026-11-15"
expires = "2027-11-15"
+++

In two sessions with the epistem-nudge plugin, its context arrived with Write calls to
Markdown files and with the first Edit, and never with Markdown that a shell command or
an epistem command changed. No stop hook fired in either session. Records written
through epistem commands, and doc edits made with scripts, got no nudge.

Medium: two sessions on one harness. In this repository it arrived only with the first
Write of a Markdown file; in the other, with every one.

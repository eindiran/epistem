+++
id = "runbooks-and-skills-hold-current-state"
topic = "what a runbook or an agent skill holds, and where its details go"
confidence = "high"
recheck = "Ask the owner whether the decision stands"

[[stem]]
provenance = "message"
who = "the repository's owner"
where = "review of how dated details came to be in runbook skills, 2026-12-10"
quote = "Code, documentation, skills, etc should be primarily a record of CURRENT STATE"
observed = "2026-12-10"
expires = "2027-12-10"

[[stem]]
provenance = "message"
who = "the repository's owner"
where = "reply to the drafted section and the rewritten skills, 2026-12-10"
quote = "reviewed, much better. commit"
observed = "2026-12-10"
expires = "2027-12-10"

[[stem]]
provenance = "source"
path = "agent/rule.md"
quote = "## Runbooks and skills"
+++

The owner decided that a runbook or an agent skill describes the current state of a
system and what to do: in the present tense, and without dates, history, the result of
one run, or notes of who decided what and when. A detail that an agent wants to keep
goes in a record, in the store of the repository that builds or configures the system or
in the user's global store, and the file names a record only where its reader needs it.
agent/rule.md states this under "Runbooks and skills", for such a file in any
repository, with or without a store.

High: the owner's words, after dated observations, counts, and rollout state had built
up in runbook skills. Those skills sat in a repository with no store, where these rules
did not apply, and the rule's table had no row for such a file.

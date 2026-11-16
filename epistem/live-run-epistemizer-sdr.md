+++
id = "live-run-epistemizer-sdr"
topic = "what the first epistemizer conversion of a real repository produced"
confidence = "medium"
recheck = "Run the epistemizer skill in a session on a repository with docs over their limits, then read its report, epistem list, and epistem check there."

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-15"
quote = "31 records, docs cut from 1800 to 1540 lines, `epistem check` at 0 errors, and the linters and 207 tests pass"
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-15"
quote = "| 21:53:52 | Start |"
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-15"
quote = "| 22:26:56 | Step 7 done: hooks and `pytest` |"
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-15"
quote = "Subagent tokens: A 388k, B 293k, C 322k."
observed = "2026-11-15"
expires = "2026-12-15"
+++

One session converted a Python and Docker repository of 133 files and ten docs in 33
minutes, with three forked subagents that used about one million tokens: 31 records,
four of them without stems, docs cut from 1800 lines to 1540 with no split and one
exempt test plan, 13 wrong or stale statements found, and a store and commit hooks that
pass. The largest doc went from 415 lines to 247 by deleting text that restated recipe
docstrings.

Medium: one run on claude-fable-5-2. The record count, the evidence, the check, and the
hooks were read from the worktree afterward. The test run, the token counts, and the
count of wrong statements are the session's report, and two of the 13 were checked
against the code. Network access was not allowed, so no document was stored.

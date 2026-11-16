+++
id = "live-run-epistemizer-shell"
topic = "what the second epistemizer conversion of a real repository produced"
confidence = "medium"
recheck = "Run the epistemizer skill in a session on a repository with docs over their limits, then read its report, epistem list, and epistem check there."

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-16"
quote = "38 in total: 2 high, 7 medium, 29 low. I wrote 15 and fork A wrote 23."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-16"
quote = "| 08:15:57 | Start, `git fetch` |"
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-16"
quote = "| 08:35:36 | Step 7 done |"
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-16"
quote = "| 08:33:21 | Fork A done (701 s, 299k tokens) |"
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "measurement"
instrument = "epistem check, grep, and wc in the converted worktree"
method = "read after the session ended, with every change staged and none committed"
value = "38 records: 2 high, 7 medium, 29 low, 9 without stems. 44 stems: 41 source, 7 of those at a commit, and 3 command. Docs outside the store: 364 to 248 lines and 152 to 99, one left at 255. epistem check: 0 errors, 1 warning, the doc left alone"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"
+++

One session converted a shell and systemd repository of 74 files and eight docs in 20
minutes, with one forked subagent that used about 300 thousand tokens: 38 records, 29 of
them at low confidence and nine without stems, docs cut from 1465 lines to 1306 with no
split and no exemption, nine wrong or stale statements reported and six of them fixed,
and a store and commit hooks that pass. The two docs over their limits that it was
allowed to edit went from 364 lines to 248 and from 152 to 99, mostly by deleting text
that restated what the scripts, make help, and the config file print. Most of the
repository's findings were made on a host the session could not reach, so 41 of its 44
stems quote the repository's own files and commits.

Medium: one run on claude-opus-5-5 with the skill at commit 71cbcb4. The record counts,
the stems, the doc sizes, the check, and the hooks were read from the worktree
afterward. The time log, the token count, and the wrong statements are the session's
report, and none of the wrong statements was checked against the code. The session took
its limits to forbid network access, so no document was stored and the eight links it
added were not fetched.

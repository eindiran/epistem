+++
id = "live-run-epistemizer-firmware"
topic = "what the third epistemizer conversion of a real repository produced"
confidence = "medium"
recheck = "Run the epistemizer skill in a session on a repository with docs over their limits, then read its report, epistem list, and epistem check there."

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-16"
quote = "33 in all: 17 high, 7 medium, 9 low; 29 supported, 4 hypotheses. I wrote 3 and the three forked subagents wrote 12, 8 and 10."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-16"
quote = "| 09:17:11 | Start |"
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "the time log in its final report, 2026-11-16"
quote = "| 09:41:29 | Step 7 done |"
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-16"
quote = "The forks used 332k, 334k and 345k tokens."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "its final report, 2026-11-16"
quote = "10 are stored (23 MB) and no site refused a download."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "measurement"
instrument = "epistem check, grep, wc, and git annex find in the converted worktree"
method = "read after the session ended, with the artifacts staged and nothing committed"
value = "33 records: 17 high, 7 medium, 9 low, 4 without stems. 66 stems: 33 source, 20 document, 12 command, 1 record. 10 artifacts, 23 MB. READMEs at 100 and 100 lines. epistem check: 0 errors, 0 warnings"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"
+++

One session converted a firmware and hardware repository of 157 files and nine docs in
24 minutes, with three forked subagents that used about one million tokens: 33 records,
17 of them at high confidence and four without stems, ten documents stored as artifacts
with no site refusing a download, the two READMEs over their limit cut from 136 and 132
lines to 100 with no exemption, 17 wrong or stale statements reported, and the project's
check target passing. It was the first run allowed to fetch documents, and 20 of its 66
stems cite a stored datasheet, schematic, or manual. The session's harness refused its
git add twice, so only the artifacts are in the index, which epistem artifact add stages
itself.

Medium: one run on claude-opus-5-5 with the skill at commit 87b1611. The record counts,
the stems, the artifacts, the doc sizes, the store check, and the hooks were read from
the worktree afterward. The time log, the token counts, the wrong statements, and the
result of the project's check target are the session's report, and one of the wrong
statements was checked against the code.

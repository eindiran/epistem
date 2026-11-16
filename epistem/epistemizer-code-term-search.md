+++
id = "epistemizer-code-term-search"
topic = "why the epistemizer skill searches code for the terms of each record"
confidence = "low"
recheck = "Convert a repository with the skill, and compare the code files that the count of step 2 lists with the code files whose comments and docstrings the conversion changed."

[[stem]]
provenance = "measurement"
instrument = "the comment-block count in step 2 of agent/skills/epistemizer/SKILL.md"
method = "run on the unconverted checkout of a Python and Docker repository with 123 tracked files other than Markdown, and compared with the 23 code files that the conversion changed"
value = "11 files listed, 7 of them among the 23"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "measurement"
instrument = "the same count with the lines inside triple-quoted blocks taken as comment lines"
method = "run on the same checkout"
value = "97 of the 123 files listed, all 23 among them"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "process note 4 of its final report, 2026-11-15"
quote = "All three subagents found code-side findings by grepping for words from the docs."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "record"
id = "live-run-epistemizer-sdr"
+++

After a record is written, the epistemizer skill has the agent search the code for the
names, numbers, and tool names of the passage it came from, because the comment-block
count of step 2 lists few of the files where code repeats a finding of the docs. In the
conversion of a Python and Docker repository the count listed 7 of the 23 code files
that the conversion changed, and the copies in the other 16 were in module docstrings
and one-line comments. Taking the lines of triple-quoted blocks as comment lines listed
97 of the 123 files, which ranks nothing.

Low: one repository. The counts were taken on its unconverted checkout after the
conversion. That its three subagents searched the code for words from the docs is the
session's report.

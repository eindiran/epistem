+++
id = "epistemizer-code-worklist"
topic = "why the epistemizer worklist ranks code by long comment blocks"
confidence = "low"
assessed = "2026-12-21"
judged = "8a8a9fa5985a66e0"
recheck = "Run the keyword search and the comment-block count from step 2 of agent/skills/epistemizer/SKILL.md on a repository whose comments hold rationale and history, and compare the files each puts first."

[[stem]]
provenance = "command"
run = "git grep -n -i -E 'workaround|hack|for some reason|turns out|we tried|used to|no longer|previously|legacy|bug in|measured' e099bd3bc5795597a5b9eee6a98c1aa78a3cb118 -- src/check.rs | cut -d: -f2- | cut -c1-110"
output = '''
src/check.rs:413:/// `source` stems that no longer match what they cite: the quote is gone, the hash
src/check.rs:670:/// warning: the limit is not measured, and a long index does not make a record wrong.
src/check.rs:685:            "the epistem block is {count} lines, over the limit of {max}: delete or merge rec
'''
observed = "2026-12-21"
expires = "2031-12-21"

[[stem]]
provenance = "source"
path = "agent/skills/epistemizer/SKILL.md"
quote = "git ls-files -z -- . ':!*.md' ':!epistem/' | xargs -0 awk 'FNR==1{n=0} /^[ \\t]*(#|\\/\\/|;|--([ \\t]|$)|\\*([ \\t\\/]|$))/{n++; if(n==3) print FILENAME; next} {n=0}' | sort | uniq -c | sort -rn | head -40"

[[stem]]
provenance = "message"
who = "the agent that ran the trial conversion"
where = "its report in the session of 2026-11-15"
quote = 'The "comment blocks of 6+ lines" awk found nothing here, because the comments were mostly 2-4 lines, but the rationale was still in many short comments'
observed = "2026-11-15"
expires = "2031-11-15"

[[stem]]
provenance = "message"
who = "the session that converted a Python and Docker repository"
where = "process note 4 of its final report, 2026-11-15"
quote = "It also counts lines starting with `--` or `*`"
observed = "2026-11-16"
expires = "2031-11-16"
+++

A search of code for words such as workaround, used to, no longer, and measured mostly
matches identifiers, message strings, and ordinary doc comments, so the epistemizer
skill ranks code files by their number of comment blocks of three lines or more instead.
A threshold of six listed one of the five files whose comments a trial conversion then
cut, since most of their rationale was in comments of two to four lines, and three
listed all five. A line that starts with -- or * counts only when a space, a slash, or
the end of the line follows, which leaves out option lists and glob patterns.

Low: tried on this repository and four others of one owner, none of which had much
rationale or history in its comments. In three of them the keyword search put files
first for a variable named todo and a parameter named note. The count does not see
docstrings or one-line comments (epistem/epistemizer-code-term-search.md).

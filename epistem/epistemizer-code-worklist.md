+++
id = "epistemizer-code-worklist"
topic = "why the epistemizer worklist ranks code by long comment blocks"
confidence = "low"
assessed = "2026-11-15"
judged = "c58aa18a7252f0ef"
recheck = "Run the keyword search and the comment-block count from step 2 of agent/skills/epistemizer/SKILL.md on a repository whose comments hold rationale and history, and compare the files each puts first."

[[stem]]
provenance = "command"
run = "git grep -n -i -E 'workaround|hack|for some reason|turns out|we tried|used to|no longer|previously|legacy|bug in|measured' -- src/check.rs | cut -c1-110"
output = '''
src/check.rs:413:/// `source` stems that no longer match what they cite: the quote is gone, the hash
src/check.rs:670:/// warning: the limit is not measured, and a long index does not make a record wrong.
src/check.rs:685:            "the epistem block is {count} lines, over the limit of {max}: delete or merge rec
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "source"
path = "agent/skills/epistemizer/SKILL.md"
quote = "git ls-files -z -- . ':!*.md' ':!epistem/' | xargs -0 awk 'FNR==1{n=0} /^[ \\t]*(#|\\/\\/|\\*|--|;)/{n++; if(n==3) print FILENAME; next} {n=0}' | sort | uniq -c | sort -rn | head -40"

[[stem]]
provenance = "message"
who = "the agent that ran the trial conversion"
where = "its report in the session of 2026-11-15"
quote = 'The "comment blocks of 6+ lines" awk found nothing here, because the comments were mostly 2-4 lines, but the rationale was still in many short comments'
observed = "2026-11-15"
expires = "2026-12-15"
+++

A search of code for words such as workaround, used to, no longer, and measured mostly
matches identifiers, message strings, and ordinary doc comments, so the epistemizer
skill ranks code files by their number of comment blocks of three lines or more instead.
A threshold of six listed one of the five files whose comments a trial conversion then
cut, since most of their rationale was in comments of two to four lines, and three
listed all five.

Low: tried on this repository and four others of one owner, none of which had much
rationale or history in its comments. In three of them the keyword search put files
first for a variable named todo and a parameter named note. The count does not see
docstrings, where the trial also found rationale.

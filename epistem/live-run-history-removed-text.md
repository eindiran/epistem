+++
id = "live-run-history-removed-text"
topic = "why a rev= stem can bring back text that was removed on purpose"
confidence = "medium"
recheck = "In a repository whose history has a commit that removed private text, add a source stem with rev= on an older commit's message or file, and look for that text in the record."

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "process note 1 of its final report, 2026-11-15"
quote = "Step 4 recommends `git log -S` and `rev=` stems without saying that a `rev=` quote puts such text back into a tracked file. The owner question does not mention history either."
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "process note 1 of its final report, 2026-11-15"
quote = "I found it by grepping the log before briefing the subagents; subagent A reports it would have quoted the host name otherwise."
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "record"
id = "live-run-epistemizer-sdr"

[[stem]]
provenance = "command"
run = 'd=$(mktemp -d) && cd "$d" && git init -q && git annex init scratch >/dev/null 2>&1 && printf "run on zebra-lab-7: 14 hosts found in 2.1 s\n" > results.txt && git add results.txt && git commit -q -m "Add scan results" && old=$(git rev-parse HEAD) && git rm -q results.txt && git commit -q -m "Remove the host name" && epistem init >/dev/null && epistem new scan --topic "scan time" --confidence low --recheck "run it" --claim "A scan found 14 hosts in 2.1 s." --reason "Low: scratch." >/dev/null && epistem stem add scan source rev=$old path=results.txt quote="14 hosts found in 2.1 s" && epistem stem add scan source rev=$old path=results.txt sha256=auto && echo "stems with a quote: $(grep -c "^quote = " epistem/scan.md), stems with a digest: $(grep -c "^sha256 = " epistem/scan.md), lines with the removed host name: $(grep -c zebra-lab-7 epistem/scan.md)"; epistem check | tail -1'
output = '''
added stem 1 (source) to epistem/scan.md
added stem 2 (source) to epistem/scan.md
stems with a quote: 1, stems with a digest: 1, lines with the removed host name: 0
0 errors, 0 warnings
'''
observed = "2026-11-16"
expires = "2026-12-16"
+++

A source stem with rev= copies text from a commit message or an old file into a tracked
record, so it can put back text that the owner had removed from the tracked files on
purpose. In the first conversion of a real repository, two commits had removed a host
name, an address, a user name, stations, and coordinates, and the epistemizer skill sent
the agent to the history for evidence without a warning. A stem can cite the history
without such text: quote= takes part of a line, and rev= with path= and sha256=auto
records a file's digest and none of its text.

Medium: one conversion. The session saw the two commits before it briefed its subagents
and kept the text out, and a search of the finished store for the tokens those commits
removed found none of them. The two ways to cite were run in a scratch repository
(stem 4).

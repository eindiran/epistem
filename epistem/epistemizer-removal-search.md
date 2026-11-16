+++
id = "epistemizer-removal-search"
topic = "why the epistemizer skill searches removed lines as well as commit subjects"
confidence = "high"
recheck = "In a repository whose history removed a host name under a subject that does not say so, run the two commands of the skill's removal-list bullet and compare what each lists."

[[stem]]
provenance = "source"
path = "agent/skills/epistemizer/SKILL.md"
quote = '''
- Look for such removals yourself as well, and keep a list of the commits that took
  names, hosts, addresses, or locations out of the files (the removal list). The first
  command lists the subjects that say so. Many do not, so the second prints the addresses
  and local host names that the history removed and no file has now. Leave out version
  numbers. `git log -1 -S'<text>' --format='%h %s'` names the commit that removed each:
  `git log --format='%h %s' | grep -i -E 'remov|redact|scrub|sanitiz|anonymi|private|secret'`
  `git log -p --format= | grep '^-' | grep -o -E '([0-9]{1,3}\.){3}[0-9]{1,3}|([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}|[A-Za-z0-9-]+\.(local|lan|internal)' | sort -u | while IFS= read -r t; do git grep -q -F -e "$t" || printf '%s\n' "$t"; done`
'''

[[stem]]
provenance = "measurement"
instrument = "the subject search of the skill, in a shell and systemd repository of 17 commits"
method = "counted the subjects it matched, then read the commit that the converting session named with git show"
value = "0 of 17 subjects matched. That commit removed 1 line with a host name and added none, and no file at HEAD holds the name"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "measurement"
instrument = "the removed-lines search of the skill, with git log -S to find the commit of each token"
method = "run in that repository, in a Python and Docker repository with two known removal commits, and in a scratch repository with a planted removal"
value = "1 token, the removed host name. 3 tokens, all from one of the two commits, and the subject search lists both. 2 tokens, the planted address and a broadcast address"
uncertainty = "none: exact counts"
samples = 3
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "message"
who = "the session that converted the repository"
where = "process note 2 of its final report, 2026-11-16"
quote = "The removal-list grep found nothing."
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "measurement"
instrument = "a new claude-sonnet agent given only the skill's bullet, in a scratch repository where three commits remove private text and one changes a version number"
method = "read the removal list it reported"
value = "3 of 3 removal commits listed, the version change left off. It asked which commit in the git log -S output removed the text, and the bullet now passes -1"
uncertainty = "one run"
samples = 1
by = "agent"
observed = "2026-11-16"
+++

The epistemizer skill builds its removal list from two searches, because each misses
what the other finds. A search of commit subjects for words such as remove and redact
finds nothing where the subjects do not say what a commit took out: in a shell and
systemd repository of 17 commits it matched none, and a commit with a two-word subject
had removed a line holding a host name that the files no longer have. A search of the
removed lines of git log -p for addresses and local host names, keeping those that no
tracked file holds now, printed that host name and nothing else there. In a Python and
Docker repository it printed three tokens, all from one of the two commits that the
subject search lists, because the other commit removed text that the patterns do not
match.

High: both searches were run in this session on the two repositories and on a scratch
repository with a planted removal. The patterns cover IPv4 addresses, MAC addresses, and
names ending in .local, .lan, or .internal. A bare host name or a person's name is found
only when a subject says so or the owner names it.

+++
id = "store-move-unreported"
topic = "what epistem check misses in a record copied from another store"
confidence = "high"
recheck = "Run scripts/measure-store-move.sh"

[[stem]]
provenance = "command"
run = "scripts/measure-store-move.sh"
output = '''
epistem 0.3.0
text that points to a record that was not copied:
  0 errors, 0 warnings
a run that names a script of the old repository:
  0 errors, 0 warnings
an absent= stem whose path the new repository has too:
  0 errors, 0 warnings
a quote whose path the new repository does not have:
  epistem/quoted.md: error: stem 1 (source): `limits.py` does not exist: if the file moved, cite it where it is now with `epistem stem refresh quoted 1 path=<file>` [source-drift]
  1 error, 0 warnings
a record stem whose premise was not copied:
  epistem/inference.md: error: stem 1 (record): record `premise` does not exist [premise-missing]
  1 error, 0 warnings
'''
observed = "2026-12-29"
expires = "2027-01-28"
+++

epistem check reports a copied record whose source stem cites a file that the new
repository lacks, or whose record stem names a premise that was not copied. It reports
nothing for three other things that the copy breaks: text that points to a record that
was not copied, a run that names a script of the old repository, and an absent= stem
whose path the new repository has too, which then passes against the wrong file. The
skills epistem-to-global and epistem-to-repo therefore search each copied record for
them.

High: each case was run in two scratch repositories by the script of the stem.
dangling-pointer leaves the store out of its search, and epistem never runs a command.

+++
id = "annex-description-publication"
topic = "which pushes publish a clone's git-annex description"
confidence = "high"
recheck = "In a clone that git-annex initialized, count the lines of `git show git-annex:uuid.log` in the origin before and after each kind of push."

[[stem]]
provenance = "command"
run = '''
In a clone that git-annex initialized by itself, counting lines of
`git show git-annex:uuid.log` in the origin after each step:
  git push origin HEAD:refs/heads/topic
  git push origin --all
In a second such clone: git annex sync --no-content
'''
output = '''
descriptions on the origin git-annex branch before: 1
after git push of a code branch: 1
after git push --all: 2
second clone, before: 2
after git annex sync in a second clone: 3
'''
observed = "2026-11-14"
expires = "2027-05-14"

[[stem]]
provenance = "record"
id = "annex-auto-init"
+++

The `user@host:path` description that git-annex records for a clone stays in that clone
when a code branch is pushed. It reaches the origin when the `git-annex` branch is
pushed, which `git push --all` and `git annex sync` both do.

Confidence is high: each step was measured with git-annex 10.20261113 on macOS against a
local origin, on the day recorded. A hosted remote was not tried.

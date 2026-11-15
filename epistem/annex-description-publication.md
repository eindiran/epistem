+++
id = "annex-description-publication"
topic = "which pushes publish a clone's git-annex description"
confidence = "high"
assessed = "2026-11-15"
recheck = "From the repository root, run the `run` line of the `command` stem and compare what it prints with `output`."

[[stem]]
provenance = "command"
run = "cargo build --quiet && scripts/measure-annex-init.sh publication target/debug/epistem"
output = '''
git-annex 10.20261113, Darwin
clone initialized by git-annex: annex.uuid set
uuid.log lines on the origin, before a push: 1
after git push origin HEAD:refs/heads/topic: 1
after git push origin --all: 2
second clone initialized by git-annex, before a sync: 2
after git annex sync --no-content: 3
third clone with remote.origin.annex-ignore=true, before a sync: 3
after git annex sync --no-content: 4
remote.origin.annex-ignore after the sync: true
'''
observed = "2026-11-15"
expires = "2027-05-15"

[[stem]]
provenance = "record"
id = "annex-auto-init"
+++

The `user@host:path` description that git-annex records for a clone stays in that clone
when a code branch is pushed. It reaches the origin when the `git-annex` branch is
pushed, which `git push --all` and `git annex sync` both do. The sync pushes it to a
remote with `annex-ignore` set as well, which git-annex sets by itself for a remote it
cannot read (`epistem/annex-ignore-set-by-init.md`).

Confidence is high: `scripts/measure-annex-init.sh` measured each step on the day
recorded, with git-annex 10.20261113 on macOS against a local origin. Each number is the
count of lines in `uuid.log` on the origin's `git-annex` branch, one line per described
repository. A hosted remote was not tried.

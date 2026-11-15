+++
id = "pre-commit-hook-order"
topic = "the order of `git annex init` and `pre-commit install`"
confidence = "high"
assessed = "2026-11-14"
recheck = "Run the `run` line of each `command` stem again. The first lists both hook files, and the second lists none and prints that the hook already exists."

[[stem]]
provenance = "command"
run = "sh -c 'cd \"$(mktemp -d)\" && git init -q && git annex init -q a && pre-commit install && grep -l \"git annex\" .git/hooks/pre-commit*'"
output = '''
Running in migration mode with existing hooks at .git/hooks/pre-commit.legacy
Use -f to use only pre-commit.
pre-commit installed at .git/hooks/pre-commit
.git/hooks/pre-commit.legacy
'''
observed = "2026-11-14"
expires = "2026-12-14"

[[stem]]
provenance = "command"
run = "sh -c 'cd \"$(mktemp -d)\" && git init -q && pre-commit install && git annex init -q a; grep -l \"git annex\" .git/hooks/pre-commit*'"
output = '''
pre-commit installed at .git/hooks/pre-commit
  pre-commit hook (.git/hooks/pre-commit) already exists, not configuring
'''
observed = "2026-11-14"
expires = "2026-12-14"
+++

`pre-commit install` keeps an existing pre-commit hook as `pre-commit.legacy` and runs it, but `git annex init` does not add its hook when a pre-commit hook file already exists. So `epistem init`, which runs `git annex init`, has to come before `pre-commit install` for both hooks to run.

High: both orders run in fresh repositories on the day recorded, with pre-commit 4.7.0 and git-annex 10.20261113. Each `run` ends by listing the hook files that call git-annex.

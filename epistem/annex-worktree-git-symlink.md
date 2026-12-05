+++
id = "annex-worktree-git-symlink"
topic = "why git worktree remove fails once git-annex has run in a linked worktree"
confidence = "high"
recheck = "Run the run line of the command stem and compare what it prints with output."

[[stem]]
provenance = "command"
run = "d=$(mktemp -d) && cd \"$d\" && git init -q -b main m && cd m && git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m one && git annex init scratch >/dev/null 2>&1 && git worktree add -q ../w -b side && readlink ../w/.git; git worktree remove --force ../w 2>&1 | sed \"s|'.*'|<path>|\""
output = '''
../m/.git/worktrees/w
fatal: validation failed, cannot remove working tree: <path> is not a .git file, error code 10
'''
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "measurement"
instrument = "test -L on the .git of each linked worktree of four repositories that have a store"
method = "compared the worktrees where epistem init or another epistem command ran with those made before the store and not used since"
value = "4 worktrees where epistem ran: 4 symlinks. 2 older worktrees of one of the repositories: 2 files"
uncertainty = "none: exact counts"
samples = 6
by = "agent"
observed = "2026-11-16"
+++

git-annex replaces the .git file of a linked worktree with a symlink to the worktree's
git directory the first time it runs there. git worktree remove then refuses the
worktree, with --force too, because .git is not a file. In a repository where git annex
init has installed its hooks, the post-checkout hook runs git-annex during git worktree
add, so every new worktree has the symlink from the start. A worktree made earlier keeps
its file until git-annex runs in it, which epistem init and the other epistem commands
that call git-annex do.

High: reproduced in this session with git 2.56.1 and git-annex 10.20261113, and seen in
four converted repositories. Deleting the directory and running git worktree prune was
not tried, and neither was writing the .git file back.

+++
id = "annex-worktree-git-symlink"
topic = "why git worktree remove fails after git-annex ran in a worktree, and the fix"
confidence = "high"
assessed = "2026-12-21"
judged = "77e3e5406abf9a8b"
recheck = "Run the stem's command: it prints the link target, the refusal, and after the .git file is written back and the worktree removed, the one worktree that is left."

[[stem]]
provenance = "command"
run = "d=$(mktemp -d) && cd \"$d\" && git init -q -b main m && cd m && git -c user.name=t -c user.email=t@example.com commit -q --allow-empty -m one && git annex init scratch >/dev/null 2>&1 && git worktree add -q ../w -b side && readlink ../w/.git; git worktree remove --force ../w 2>&1 | sed \"s|'.*'|<path>|\"; unlink ../w/.git && printf \"gitdir: %s\\n\" \"$PWD/.git/worktrees/w\" > ../w/.git && git worktree remove ../w && git worktree list | grep -c ."
output = '''
../m/.git/worktrees/w
fatal: validation failed, cannot remove working tree: <path> is not a .git file, error code 10
1
'''
observed = "2026-12-21"
expires = "2027-01-20"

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
worktree, with --force too, because .git is not a file. Writing the file back, with the
one line gitdir: <repository>/.git/worktrees/<name> in place of the symlink, lets git
worktree remove go through. In a repository where git annex init has installed its
hooks, the post-checkout hook runs git-annex during git worktree add, so every new
worktree has the symlink from the start. A worktree made earlier keeps its file until
git-annex runs in it, which epistem init and the other epistem commands that call
git-annex do.

High: the refusal and the removal were reproduced in a scratch repository on the day
recorded, with git 2.56.1 and git-annex 10.20261113, and the refusal was seen in four
converted repositories. Deleting the directory and running git worktree prune was not
tried.

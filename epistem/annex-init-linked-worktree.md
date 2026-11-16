+++
id = "annex-init-linked-worktree"
topic = "where git annex init puts its hooks in a linked worktree"
confidence = "high"
recheck = "Run the command of each stem with bash."

[[stem]]
provenance = "command"
run = 'd=$(mktemp -d) && git init -q "$d/r" && git -C "$d/r" commit -q --allow-empty -m init && git -C "$d/r" worktree add -q "$d/w" && (cd "$d/w" && git annex init scratch >/dev/null 2>&1); [ "$(cd "$(git -C "$d/w" rev-parse --git-path hooks)" && pwd -P)" = "$(cd "$d/r/.git/hooks" && pwd -P)" ] && echo "git reads the hooks of the worktree from the main .git/hooks"; echo "main .git/hooks: $(ls "$d/r/.git/hooks" | grep -v sample | tr "\n" " ")"; echo ".git/worktrees/w/hooks: $(ls "$d/r/.git/worktrees/w/hooks" | tr "\n" " ")"; [ -L "$d/w/.git" ] && echo "the .git of the worktree is a symbolic link"; git annex version | head -1'
output = '''
git reads the hooks of the worktree from the main .git/hooks
main .git/hooks:
.git/worktrees/w/hooks: post-checkout post-merge post-receive pre-commit pre-push
the .git of the worktree is a symbolic link
git-annex version: 10.20261113
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "command"
run = 'd=$(mktemp -d) && git init -q "$d/r" && git -C "$d/r" commit -q --allow-empty -m init && git -C "$d/r" worktree add -q "$d/w" && cd "$d/w" && git -C "$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")" annex init scratch >/dev/null 2>&1; echo "main .git/hooks: $(ls "$d/r/.git/hooks" | grep -v sample | tr "\n" " ")"; echo ".git/worktrees/w/hooks: $(ls "$d/r/.git/worktrees/w/hooks" 2>/dev/null | tr "\n" " ")"'
output = '''
main .git/hooks: post-checkout post-merge post-receive pre-commit pre-push
.git/worktrees/w/hooks:
'''
observed = "2026-11-16"
expires = "2026-12-16"

[[stem]]
provenance = "source"
path = "src/init.rs"
quote = '''
        if let Some(main) = git::main_worktree(root)? {
            annex::init(&main)?;
            say("initialized git-annex in the main worktree, which holds the hooks")?;
'''
+++

Run in a linked worktree, git annex init writes its hooks into that worktree's private
git directory, .git/worktrees/<name>/hooks, while git reads a worktree's hooks from the
main .git/hooks. The hooks therefore never run, in the worktree or in the main checkout.
It also turns the worktree's .git file into a symbolic link. Run in the main checkout,
with git -C from the worktree, it writes the hooks into the main .git/hooks and none
into the worktree's directory, so epistem init runs it in the main worktree, which git
worktree list names first.

High: both reproduced in scratch repositories on the days recorded, with bash on macOS
and the git-annex version that stem 1 prints. The first was also seen in the first
conversion of a real repository, which ran in a linked worktree
(epistem/live-run-epistemizer-sdr.md).

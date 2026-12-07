+++
id = "git-hook-environment"
topic = "the repository variables git gives a commit hook, and what inherits them"
confidence = "high"
assessed = "2026-12-07"
judged = "900a39d3d5df726a"
recheck = "Run the run line of the command stem and compare what it prints with output. Only the first line, the version of git, should differ."

[[stem]]
provenance = "command"
run = "scripts/measure-hook-env.sh"
output = '''
git 2.56.1
main worktree, git commit from the top:
  GIT_DIR=unset GIT_INDEX_FILE=.git/index GIT_PREFIX=
main worktree, git commit from a subdirectory:
  GIT_DIR=unset GIT_INDEX_FILE=.git/index GIT_PREFIX=sub/
main worktree, git commit --all:
  GIT_DIR=unset GIT_INDEX_FILE=WORK/repo/.git/index.lock GIT_PREFIX=
linked worktree, git commit from the top:
  GIT_DIR=WORK/repo/.git/worktrees/linked GIT_INDEX_FILE=WORK/repo/.git/worktrees/linked/index GIT_PREFIX=
linked worktree, with the setup commands run from the hook:
  GIT_DIR=WORK/repo/.git/worktrees/linked GIT_INDEX_FILE=WORK/repo/.git/worktrees/linked/index GIT_PREFIX=
  the new directory has no repository of its own
  fatal: cannot lock ref 'HEAD': is at COMMIT but expected COMMIT
  the commit that ran the hook: failed
  commits on the branch of the linked worktree since: store
  files in its newest commit: r.md
'''
observed = "2026-12-07"
expires = "2027-12-07"

[[stem]]
provenance = "source"
path = "src/git.rs"
quote = '''
    /// Removes the variables of [`LOCAL_ENV`](super::LOCAL_ENV) from `command` and keeps the
    /// user's and the system's git configuration out of it.
    pub(crate) fn isolate(command: &mut Command) {
        for name in super::LOCAL_ENV {
            command.env_remove(name);
        }
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
    }
'''

[[stem]]
provenance = "source"
path = "src/git.rs"
quote = '''
    if let Some(named) = git_dir(None, true)?
        && git_dir(Some(dir), false)? != Some(named)
    {
        WITHOUT_LOCAL_ENV.store(true, Ordering::Relaxed);
    }
'''
+++

git gives the pre-commit hook of a commit the variable GIT_INDEX_FILE, and in a linked
worktree GIT_DIR as well, both as absolute paths there. In the main worktree
GIT_INDEX_FILE is the relative .git/index for a plain commit and the absolute path of a
lock file for git commit --all. A git command that inherits an absolute GIT_DIR acts on
the hook's repository, whatever directory it is given: git init makes no repository in
that directory, and git add and git commit put a commit on the branch of the commit that
ran the hook, which then fails. make test runs from such a hook, so every git command of
the unit tests has the variables that git rev-parse --local-env-vars lists removed, as
the integration tests and the measurement scripts do. epistem --root leaves them out of
its own git commands when they lead to another repository than the one it was given.

High: measured with the script on the day recorded. The unit tests were also run once
with these variables set for a scratch repository: with the removal they passed and left
it as it was, and without it six failed and it got two commits.

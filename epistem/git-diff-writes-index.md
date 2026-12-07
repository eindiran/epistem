+++
id = "git-diff-writes-index"
topic = "which git commands write the index while epistem reads a repository"
confidence = "high"
recheck = "Run the run line of the command stem and compare what it prints with output. Only the first line, the version of git, should differ."

[[stem]]
provenance = "command"
run = "scripts/measure-git-reads.sh index"
output = '''
git 2.56.1
git diff HEAD: index written, lists [src/new.rs]
git diff HEAD with GIT_OPTIONAL_LOCKS=0: index written, lists [src/new.rs]
git diff-index HEAD: index not written, lists [src/a.rs src/new.rs]
git diff --cached HEAD: index not written, lists []
git diff-index --cached HEAD: index not written, lists []
git diff --diff-filter=A: index written, lists [src/new.rs]
git diff-files --diff-filter=A: index not written, lists [src/new.rs]
'''
observed = "2026-12-07"
expires = "2027-12-07"

[[stem]]
provenance = "source"
path = "src/git.rs"
quote = '''
pub(crate) fn changed_since(
    root: &Path,
    rev: &str,
    pathspec: &str,
    staged: bool,
) -> Result<Vec<String>, Error> {
    let mut args = vec![
        "diff-index",
        "--ita-invisible-in-index",
        "--name-only",
        "-z",
    ];
    if staged {
        args.push("--cached");
    }
    args.extend([rev, "--", pathspec]);
    Ok(nul_separated(&run_ok(root, &args)?))
}
'''
+++

git diff writes the index when a tracked file's timestamp changed and its content did
not, with GIT_OPTIONAL_LOCKS=0 as well. git diff-index and git diff-files do not write
it. For the work tree, git diff-index also lists such a file as changed, where git diff
reads the file and leaves it out. With --ita-invisible-in-index they treat a path added
with git add --intent-to-add as git diff does. epistem check and the other commands that
read use the two plumbing commands, so that a check run from an agent hook does not take
the lock on the index while another git command wants it. A file listed by its timestamp
alone costs one more read: the record is compared by its content afterward.

High: measured with the script on the day recorded. That a concurrent git add fails on
the lock is inferred from git taking index.lock to write, and was not reproduced.

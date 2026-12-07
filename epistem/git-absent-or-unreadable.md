+++
id = "git-absent-or-unreadable"
topic = "how git exits for an absent file or commit, and for a file it cannot read"
confidence = "high"
recheck = "Run the run line of the command stem and compare what it prints with output. Only the first line, the version of git, should differ."

[[stem]]
provenance = "command"
run = "scripts/measure-git-reads.sh absent"
output = '''
git 2.56.1
git rev-parse --verify --quiet <name>^{commit}:
  a commit: exit 0, with output
  a name that is no commit: exit 1, no output
  a file: exit 1, no output
  outside a repository: exit 128, no output
git cat-file blob <commit>:<path>:
  a file: exit 0, with output
  a path the commit does not have: exit 128, no output
  a directory: exit 128, no output
  a name that is no commit: exit 128, no output
  a path the index does not have: exit 128, no output
git ls-tree -z <commit> -- <path>:
  a file: exit 0, with output
  a path the commit does not have: exit 0, no output
a file whose object cannot be read:
  git cat-file blob: exit 128, no output
  git ls-tree: exit 0, with output
'''
observed = "2026-12-07"
expires = "2027-12-07"

[[stem]]
provenance = "source"
path = "src/git.rs"
quote = '''
    match output.code {
        Some(0) if !id.is_empty() => Ok(Some(id.to_owned())),
        // The exit status for a name that is no commit: epistem/git-absent-or-unreadable.md
        Some(0 | 1) => Ok(None),
        _ => Err(failed(&args, &output.stderr)),
    }
'''

[[stem]]
provenance = "source"
path = "src/git.rs"
quote = '''
    if commit_id(root, rev)?.is_none() {
        return Ok(false);
    }
    // One entry for the path: `<mode> <type> <object>`, a tab, and the path.
    let listed = run_ok(root, &["ls-tree", "-z", rev, "--", path])?;
    Ok(nul_separated(&listed).iter().any(|entry| {
        entry
            .split_once('\t')
            .is_some_and(|(kind, name)| name == path && kind.split(' ').nth(1) == Some("blob"))
    }))
'''
+++

git cat-file blob <commit>:<path> exits with 128 when the commit has no file at the
path, when the name is no commit, and when git cannot read the file's object, so its
exit status does not say whether the file is absent. git rev-parse --verify --quiet <name>^{commit}
exits with 1 for a name that is no commit and with 128 when it fails. git ls-tree -z <commit> -- <path>
exits with 0 and prints nothing for a path the commit does not have. epistem reads a
file with cat-file and, after a failure, asks the other two whether the file is there.
An absent file is no error, and a file that is there and was not read is reported with
git's own message.

High: measured with the script on the day recorded. The documentation of rev-parse says
only that the status is not zero.

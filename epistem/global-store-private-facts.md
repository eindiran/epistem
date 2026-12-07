+++
id = "global-store-private-facts"
topic = "where a fact goes that cannot be committed to a project's repository"
confidence = "high"
assessed = "2026-12-07"
judged = "8e2f7144698e7ecb"
recheck = "Ask the owner whether the decision stands. For the option: cargo test --test cli, then epistem --root <a store's directory> list from a directory outside that repository."

[[stem]]
provenance = "message"
who = "the repository's owner"
where = "reply to the proposal to reword this limit in documentation/design.md so that it names the global store, 2026-12-05"
quote = "Amend it now"
observed = "2026-12-05"
expires = "2027-12-05"

[[stem]]
provenance = "source"
path = "src/cli.rs"
quote = '''
    /// A directory inside the repository to work on [default: the current directory]
    #[arg(long, global = true, value_name = "DIR")]
    root: Option<PathBuf>,
'''

[[stem]]
provenance = "measurement"
instrument = "epistem --root <the global store> list | wc -l"
method = "count of the records in the owner's trial global store on 2026-12-05. Sessions in other repositories have written it with new, stem add, revise, assess, index, and check through --root since 2026-12-04"
value = "18 records"
uncertainty = "none, a count"
samples = 1
by = "agent"
observed = "2026-12-05"

[[stem]]
provenance = "source"
path = "tests/cli/records.rs"
quote = '''
    let outside = repo.epistem_in(&elsewhere, &["list"]);
    assert_eq!(outside.code, 2, "{outside:?}");
    assert!(
        outside.stderr.contains("is not inside a git work tree"),
        "{outside:?}"
    );
    let rooted = repo.epistem_in(&elsewhere, &["--root", repo.root.to_str().unwrap(), "list"]);
    assert_eq!(rooted.stdout, listing);
'''
+++

A fact that cannot be committed to a project's repository, such as a private host or a
site's setup, goes in the user's global store when there is one, and is otherwise not
recorded. The owner decided this on 2026-12-05. A global store is a store in a private
repository of its own, for findings that belong to no one project. epistem 0.1.0 needs
no change for one: --root is a global option, so any command works on that store from
any directory.

High: the decision is the owner's word, and the option and its test are quoted from the
code. The test covers list only. The other commands rest on the trial store, which was
written and checked through --root. Where a global store is kept, a short flag for it,
and how sessions load its index are not decided.

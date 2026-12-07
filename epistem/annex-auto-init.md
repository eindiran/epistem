+++
id = "annex-auto-init"
topic = "when git-annex initializes a clone by itself, and what that writes"
confidence = "high"
assessed = "2026-12-07"
judged = "92a4b3017d8e17ab"
recheck = "From the repository root, run the `run` line of the `command` stem and compare what it prints with `output`."

[[stem]]
provenance = "command"
run = "cargo build --quiet && scripts/measure-annex-init.sh triggers target/debug/epistem"
output = '''
git-annex 10.20261113, Darwin
fresh clone: annex.uuid unset
after epistem list: annex.uuid unset
after epistem show demo: annex.uuid unset
after epistem index: annex.uuid unset
after epistem new other --topic t --draft: annex.uuid unset
after epistem check: annex.uuid set
git config: annex.uuid=UUID
git config: annex.version=10
git config: filter.annex.clean=git-annex smudge --clean -- %f
git config: filter.annex.process=git-annex filter-process
git config: filter.annex.smudge=git-annex smudge -- %f
git config: remote.origin.annex-uuid=UUID
.git/info/attributes: * filter=annex
hooks: post-checkout post-merge post-receive pre-commit pre-push
.git/annex: created
uuid.log on the git-annex branch: UUID USER@HOST:PATH timestamp=T
after epistem artifact get in a second clone: annex.uuid set
store without artifacts, after epistem check: annex.uuid unset
'''
observed = "2026-11-14"
expires = "2027-05-14"

[[stem]]
provenance = "source"
path = "src/artifact.rs"
quote = '''
    let located = if has_links {
        annex::whereis(root, &artifacts_dir)?
'''
+++

With git-annex 10.20261113 on macOS, a clone in which `git annex init` was never run is
initialized by git-annex itself the first time an epistem command needs the annex:
`epistem check` when the store has an annexed artifact, and `epistem artifact get`.
`list`, `show`, `index`, `new`, and `check` in a store without artifacts leave the clone
as it is.

Initialization writes `annex.uuid`, `annex.version`, three `filter.annex.*` keys, and
`remote.origin.annex-uuid` to the clone's git configuration, `* filter=annex` to
`.git/info/attributes`, five git hooks, `.git/annex/`, and a `user@host:path`
description on the clone's `git-annex` branch.

Confidence is high: `scripts/measure-annex-init.sh` measured each line in fresh clones
on the day recorded. The script masks the UUID, the description, and the timestamp. The
`source` stem is the call that makes `check` run git-annex.

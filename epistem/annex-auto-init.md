+++
id = "annex-auto-init"
topic = "when git-annex initializes a clone by itself, and what that writes"
confidence = "high"
recheck = "Clone a store that has an annexed artifact. Run each epistem command there and print `git config --get annex.uuid` after each one."

[[stem]]
provenance = "command"
run = '''
In a fresh clone of a store with one annexed artifact, after each of
  epistem list; epistem show demo; epistem index; epistem new other --topic t; epistem check
run: git config --get annex.uuid
Then: git config --local --get-regexp '^(annex|filter\.annex)\.'
      cat .git/info/attributes; ls .git/hooks; git show git-annex:uuid.log
In a second fresh clone: epistem artifact get .artifacts/demo/cap.bin
In a fresh clone of a store without artifacts: epistem check
'''
output = '''
fresh clone: annex.uuid unset
after epistem list: annex.uuid unset
after epistem show demo: annex.uuid unset
after epistem index: annex.uuid unset
after epistem new other --topic t: annex.uuid unset
after epistem check: annex.uuid set
annex.uuid UUID
annex.version 10
filter.annex.smudge git-annex smudge -- %f
filter.annex.clean git-annex smudge --clean -- %f
filter.annex.process git-annex filter-process
* filter=annex
hooks: post-checkout post-merge post-receive pre-commit pre-push
UUID USER@HOST:PATH timestamp=T
after epistem artifact get: annex.uuid set
store without artifacts, after epistem check: annex.uuid unset
'''
observed = "2026-11-14"
expires = "2027-05-14"

[[stem]]
provenance = "source"
path = "src/check.rs"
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

Initialization writes `annex.uuid`, `annex.version`, and three `filter.annex.*` keys to
the clone's git configuration, `* filter=annex` to `.git/info/attributes`, five git
hooks, `.git/annex/`, and a `user@host:path` description on the clone's `git-annex`
branch.

Confidence is high: each line was measured in fresh clones on the day recorded. The
output is the summary a script printed, with the UUID, the description, and the
timestamp masked. The `source` stem is the call that makes `check` run git-annex.

+++
id = "pre-commit-try-repo"
topic = "whether the pre-commit framework can build and run the epistem-check hook"
confidence = "low"
assessed = "2026-11-14"
recheck = "In a scratch repository with a store, run `pre-commit try-repo <path to this repository> epistem-check --verbose --all-files`, then again with a broken record staged and fixed in the work tree."

[[stem]]
provenance = "document"
title = "epistem documentation/hooks.md"
revision = "commit 93222dc"
locator = "pre-commit framework"
quote = "Tested with `pre-commit try-repo` against a copy of this repository: the hook built, passed on a clean store, ignored an untracked draft, and failed on a broken record that was staged while the work tree had it fixed."
observed = "2026-11-14"

[[stem]]
provenance = "source"
path = ".pre-commit-hooks.yaml"
quote = '''
---
- id: epistem-check
  name: epistem check
  description: Lint the epistem store as it is staged for the commit.
  entry: epistem check --staged
  language: rust
  pass_filenames: false
'''
+++

The `epistem-check` hook that `.pre-commit-hooks.yaml` defines works under the pre-commit framework: run with `pre-commit try-repo` on a copy of this repository it built, passed on a clean store, ignored an untracked draft, and failed on a broken record that was staged while the work tree had it fixed.

Low: taken from documentation/hooks.md before it was shortened, which gave no date or pre-commit version. Not repeated.

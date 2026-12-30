<!-- epistem:begin -->
## Project knowledge

The code in this repository and the systems it talks to are the source of truth. If a
record or instruction disagrees with what you observe there, follow what you observe,
correct the record, and say so in your final message.

Records are in `epistem/`, one file per topic. Read a record before changing or relying
on what it covers.

- `epistem/agent-files-in-crate.md`: why the crate ships the agent rule, skills, and marketplace file
- `epistem/agents-md-loading.md`: which layouts make Claude Code load AGENTS.md
- `epistem/annex-auto-init.md`: when git-annex initializes a clone by itself, and what that writes
- `epistem/annex-auto-init-linux.md`: whether git-annex initializes a clone the same way on Linux
- `epistem/annex-auto-init-switches.md`: stopping git-annex from initializing a clone
- `epistem/annex-c-locale.md`: git-annex and file names that are not ASCII under a non-UTF-8 locale
- `epistem/annex-description-publication.md`: which pushes publish a clone's git-annex description
- `epistem/annex-distro-packages.md`: which distributions package a git-annex older than the minimum
- `epistem/annex-git-lfs-github.md`: whether a GitHub repository can hold its own annex content through git-lfs
- `epistem/annex-ignore-set-by-init.md`: when git-annex sets annex-ignore on a remote by itself
- `epistem/annex-init-linked-worktree.md`: where git annex init puts its hooks in a linked worktree
- `epistem/annex-min-version.md`: why the minimum git-annex version is 10.20261026
- `epistem/annex-worktree-git-symlink.md`: why git worktree remove fails after git-annex ran in a worktree, and the fix
- `epistem/check-duration.md`: how long epistem check takes
- `epistem/claude-code-hook-contract.md`: how a Claude Code hook gets its message to the model
- `epistem/claude-code-skill-paths.md`: when Claude Code holds back a skill that sets paths
- `epistem/cleanup-merge-over-size-limit.md`: why epistem merge takes --stems
- `epistem/cleanup-mutual-record-stems.md`: what two records that cite each other in record stems cost, and the fix
- `epistem/cleanup-of-this-store.md`: what the cleanup of this repository's store found and changed
- `epistem/cleanup-pass-over-three-stores.md`: what a cleanup pass found in three stores, and what reading one cost
- `epistem/cleanup-review-signals-tried.md`: why list --review names records that read alike, and a signal that was dropped
- `epistem/cleanup-stems-no-command-rechecks.md`: why stem refresh takes a quote again and stem set changes a stem in place
- `epistem/codex-hook-contract.md`: how a Codex CLI hook gets its message to the model
- `epistem/dangling-pointer-rule.md`: why dangling-pointer skips quoted names, longer paths, and code blocks
- `epistem/epistemizer-code-term-search.md`: why the epistemizer skill searches code for the terms of each record
- `epistem/epistemizer-code-worklist.md`: why the epistemizer worklist ranks code by long comment blocks
- `epistem/epistemizer-confidence-levels.md`: how the epistemizer skill sets confidence from the kind of evidence
- `epistem/epistemizer-removal-search.md`: why the epistemizer skill searches removed lines as well as commit subjects
- `epistem/eval-budget-in-block.md`: why the block does not state the size limits of the store
- `epistem/eval-confidence-follows-source.md`: whether writer-assigned confidence tracks the evidence
- `epistem/eval-confidence-left-unchanged.md`: whether an agent updates confidence when it rewrites the evidence
- `epistem/eval-index-grouping.md`: whether grouping the index by area helps agents find a record
- `epistem/eval-index-read.md`: whether agents read notes that the always-loaded text only lists
- `epistem/eval-precedence-sentence.md`: what the precedence sentence did to stale-note following in the eval
- `epistem/eval-runs.md`: the agent-docs eval runs, and the stored copy of their results
- `epistem/eval-write-gate.md`: what the write gate sentence did in the eval, before it was reworded
- `epistem/eval-write-invitation.md`: whether agents add notes without being asked to
- `epistem/gemini-hook-contract.md`: how a Gemini CLI hook gets its message to the model
- `epistem/git-absent-or-unreadable.md`: how git exits for an absent file or commit, and for a file it cannot read
- `epistem/git-diff-writes-index.md`: which git commands write the index while epistem reads a repository
- `epistem/git-hook-environment.md`: the repository variables git gives a commit hook, and what inherits them
- `epistem/global-store-private-facts.md`: where a fact goes that cannot be committed to a project's repository
- `epistem/index-size-limit.md`: whether 250 lines is a good limit for the epistem block in AGENTS.md
- `epistem/judged-is-binding.md`: why a record's judged digest is checked whatever its assessed date says
- `epistem/live-run-command-stem-expiry.md`: how command stems written in one session expire
- `epistem/live-run-doc-split.md`: why doc-size offers an exemption and advises against splitting a doc
- `epistem/live-run-epistemizer-firmware.md`: what the third epistemizer conversion of a real repository produced
- `epistem/live-run-epistemizer-removal-trial.md`: what a trial of the epistemizer skill did with a planted removal commit
- `epistem/live-run-epistemizer-sdr.md`: what the first epistemizer conversion of a real repository produced
- `epistem/live-run-epistemizer-shell.md`: what the second epistemizer conversion of a real repository produced
- `epistem/live-run-epistemizer-trial.md`: what one trial conversion with the epistemizer skill produced
- `epistem/live-run-history-removed-text.md`: why a rev= stem can bring back text that was removed on purpose
- `epistem/live-run-nudge-hook-coverage.md`: when the epistem-nudge hook added context in two live runs
- `epistem/live-run-quotes-find-errors.md`: what citing evidence for each claim found in two repositories' docs
- `epistem/live-run-recheck-by-rewrite.md`: why the block names `epistem stem add` and `epistem stem refresh`
- `epistem/live-run-record-misuse.md`: why the help states one claim per record and an exact `run`
- `epistem/live-run-same-day-judgment.md`: why assess records a digest of the stems it judged
- `epistem/live-run-shared-documents.md`: why a stem may cite an artifact that another record stores
- `epistem/live-run-store-size.md`: how many records a first pass over a repository's docs produced
- `epistem/master-requires-ci.md`: the ruleset on master that requires the CI check
- `epistem/pre-commit-hook-order.md`: the order of `git annex init` and `pre-commit install`
- `epistem/pre-commit-try-repo.md`: whether the pre-commit framework can build and run the epistem-check hook
- `epistem/quote-comparison.md`: how a source quote is compared with its file: whole lines or whole words
- `epistem/runbooks-and-skills-hold-current-state.md`: what a runbook or an agent skill holds, and where its details go
- `epistem/sha256-line-endings.md`: how the digest of a file is taken where a checkout changes its line endings
- `epistem/stop-hook-live-runs.md`: what Claude Code did with the check as its Stop hook
- `epistem/store-move-unreported.md`: what epistem check misses in a record copied from another store
- `epistem/survey-store-size.md`: why the store has a size budget
- `epistem/write-gate.md`: what a write command checks before it writes a record, and what counts as new

Record what you learn while working on a task so that later agents do not have to
rediscover it. A fact needs a record when it took investigation to establish or can stop
being true, including a result seen during the task, and `epistem new` creates one. What
a tool's own documentation states gets a link. Evidence is added with `epistem stem add`
and rechecked with `epistem stem refresh`, which quote a file's lines and take a
command's output on standard input, so that what is recorded is what was printed.
<!-- epistem:end -->

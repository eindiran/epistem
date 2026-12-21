# epistem design

The contract of `epistem` 0.2.0: the record format and the limits. What `epistem check`
reports is in [checks.md](checks.md), `epistem <command> --help` has the commands, and
[hooks.md](hooks.md) hooks and CI. The findings behind them are records in `epistem/`.

An item marked `Decided` is settled. Everything else has not been reviewed and is built
as written here: a default, or, where marked `Proposed`, a later change to the record
format or the checks.

## Layout

```
<repo>/
├── AGENTS.md                      holds the generated epistem block
└── epistem/
    ├── <record-id>.md             one record per file
    ├── config.toml                optional settings (Proposed), see checks.md
    └── .artifacts/
        └── <record-id>/<file>     annexed, locked
```

- A repository has one store, at its root. Records are the Markdown files directly in
  `epistem/`, changed in the same commit as the code they describe (`Decided`).
- Artifacts are in a dot directory so that `rg` and `fd` skip them (`Decided`).

## Record

A Markdown file with TOML front matter between `+++` lines. The body states the claim in
its first paragraph, then the reason for the confidence. A record states one claim, and
a second finding gets a second record.

```markdown
+++
id = "sleep-current-rev-b"
topic = "sleep current of the rev B board"
confidence = "medium"
recheck = "Measure VBAT current in System OFF with the power profiler, 60 s average."

[[stem]]
provenance = "measurement"
instrument = "PPK2, source meter mode, 3.0 V"
method = "Board in System OFF, debugger detached, 60 s average"
value = "1.9 uA"
uncertainty = "+/- 0.2 uA, instrument resolution"
samples = 1
by = "human"
observed = "2026-11-14"
artifact = ".artifacts/sleep-current-rev-b/system-off.ppk2"
key = "SHA256E-s48213--<sha256>.ppk2"
+++

The rev B board draws about 1.9 uA in System OFF.

Confidence is medium: one board and one run.
```

| Field | Meaning |
| --- | --- |
| `id` | The file name without `.md`: lowercase letters and digits in groups joined by single hyphens |
| `topic` | What the record is about, in one line. It is the record's line in the index |
| `confidence` | `low`, `medium`, or `high`: how sure the writer is that the claim is true today. Every record has one (`Decided`) |
| `assessed` | Optional (`Decided`). The day the writer last judged `confidence` against the stems |
| `judged` | Optional (`Proposed`). A digest of the stems that were judged, 16 hexadecimal characters, which `epistem assess` writes with `assessed` |
| `recheck` | A command or procedure that would confirm or refute the claim |
| `[[stem]]` | Zero or more pieces of evidence (`Decided`) |

`id`, `topic`, `confidence`, `recheck`, and the body are required and may not be empty.
A field name that is not in this table is an error.

## Stems

Each stem has exactly one provenance. The provenances are `Decided`. Their names, fields,
and staleness rules are not.

| `provenance` | Source | Required fields | Goes stale when |
| --- | --- | --- | --- |
| `message` | Slack, email, IRC, or something a person said in the session | `who`, `where`, `quote`, `observed`, `expires` | The person or policy changes |
| `post` | A bug report, forum thread, or blog post found by search | `url`, `quote`, `observed`, `expires` | An upstream fix or a new version |
| `document` | Documentation, a spec, a datasheet, a drawing, a paper | `title`, `revision`, `locator`, `observed`, and `quote` or `reading` | A new revision |
| `source` | A direct read of code or data in the repository, or of one of its commits | `path` or `rev`, and `quote`, `sha256`, or `absent` | The quote leaves the file, the hash changes, or the absent text appears. Never with `rev` |
| `command` | Output of a command, tool, or script | `run`, `output`, `observed`, `expires` | The expiry date passes, or the environment changes |
| `measurement` | A measurement by an agent or a person | `instrument`, `method`, `value`, `uncertainty`, `samples`, `by`, `observed` | The hardware or firmware revision changes |
| `record` | An inference from another record | `id` of the premise | The premise changes |

- Any stem may also carry `artifact` and `key`, given together, and any field the table
  lists for another provenance, such as `expires`. Any other field name is an error.
- A `quote` is verbatim. `epistem check` compares a `source` quote with its file after
  collapsing each run of whitespace to one space. In a file that can change the quote
  has to be whole lines: text added to a quoted line is a change. In a `.md` or `.txt`
  file, a file at a `rev`, and a commit message it has to be whole words, wherever the
  lines break (`Decided`, `epistem/quote-comparison.md`). `sha256` stands in for `quote`
  for a file that cannot be quoted, and a stem with both is checked against both.
- `absent` is a text that the file of a `source` stem does not have, compared as a quote
  is. The stem no longer matches once the text is in the file (`Proposed`).
- `rev` pins a `source` stem to a commit of the repository. `path` is read as that commit
  has it, and without `path` the quote is of the commit's message. The stem has no date
  and cannot go stale (`Proposed`).
- `reading` stands in for `quote` on a `document` stem: what the writer read from a
  figure that has no sentence to quote, such as the connections in a schematic
  (`Proposed`).
- A `document` stem may carry the `url` the document was downloaded from. A datasheet,
  schematic, manual, or standard is also stored as the stem's artifact, since a URL can
  stop answering. epistem downloads nothing (`document-copy`, `Proposed`).
- `run` is one command: the exact command line that printed `output`, written so that it
  can be run again. A method with several steps goes in a committed script that prints
  what `output` quotes, with values that differ between runs masked.
- epistem never runs the command in `run`. The writer runs it, where an agent's harness
  shows it and can refuse it, and pipes the output in. `epistem list --stale` prints it.
- Provenances are not ranked. A datasheet outranks a measurement for a rated limit, and
  a measurement outranks a datasheet for what one board does.

| Field | Value |
| --- | --- |
| `observed`, `expires` | A date as `YYYY-MM-DD`, in a string or as a bare TOML date. A stem is valid through `expires`, which may not be before `observed`. `observed` may be at most one day after today, for a writer whose time zone is ahead of the checker's |
| `assessed` | A date in the same form, at most one day after today and not before the `observed` of a stem |
| `samples` | An integer of at least 1 |
| `sha256` | 64 hexadecimal characters, in either case: the digest of the file's bytes, taken with Unix line endings where a checkout gave the file Windows ones that git does not store (`epistem/sha256-line-endings.md`) |
| `rev` | A full commit id: 40 hexadecimal characters, or 64 in a SHA-256 repository. `epistem stem add` writes it from any revision |
| `path` | Relative to the repository root, with no `..` component, spelled in the letter case of the file's name. Not in the store, in `.git/`, ignored by git, or behind a symbolic link that leaves the repository, since no commit can hold those |
| `artifact` | Relative to the store directory, under `.artifacts/` |
| Every other field | A string that is not empty |

## Confidence

- The writer assigns it, and no rule ties the value to the provenances of the stems
  (`epistem/eval-confidence-follows-source.md`). The body states the reason at every
  level. Asking for a reason only below `high` would make `high` the cheapest value.
- `confidence-unchanged` (`Decided`): a record whose stems differ from the record at
  `--base`, by default `HEAD`, while `confidence` and `assessed` are both as they were,
  is an error (`epistem/eval-confidence-left-unchanged.md`). Adding `assessed` is a
  change. Reordering stems is not, and neither is a stem that differs only in `observed`
  and `expires`. A record that is not in the base is not compared.
- A record with `judged` is held to it and not compared with the base: it passes when
  the digest matches its stems as they are, and fails when it does not, whatever
  `assessed` says (`epistem/judged-is-binding.md`). `assessed` is a day, so it cannot
  show that a record was judged and changed again within one. The digest leaves out
  stem order, `observed`, and `expires`.
- A recheck that confirms a stem moves `assessed` to that day only when the judgment
  covers the record's stems: `judged` matches them, or without `judged` they are the
  stems at `HEAD`. Such a judgment is carried over a quoted file cited at another
  `path` and a premise under another id: `judged` gets the new digest (`Proposed`).
- `confidence-outdated`: `assessed` is before the `observed` of a stem. `source` and
  `record` stems have no `observed`, so only the comparison with the base covers them.

## State

No status is stored. `epistem list` and `epistem show` compute it from the stems.

| State | Computed when |
| --- | --- |
| `needs-recheck` | A `source` stem no longer matches what it cites or the clone lacks its commit, a stem is past `expires`, or a `record` stem's premise is missing, invalid, or `needs-recheck` |
| `hypothesis` | The record does not need a recheck and is not grounded |
| `supported` | The record is grounded and no stem is stale |
| `invalid` | `epistem check` reports a `record-format` or `stem-field` error in the record |

- A record is grounded when it has at least one stem and every record that its `record`
  stems name is grounded. Records that cite only each other, or themselves, never are,
  so a second record citing a guess does not make the guess supported.
- A record that is no longer true is corrected in place or removed. A dead end worth
  keeping is written as a current fact about what fails.
- A premise whose text changed while it stayed `supported` is not detected.

## Artifacts

`Decided` unless marked.

- The path and key of an artifact are in git with the records, and the bytes are in
  git-annex remotes. A stem cites both. The key is `SHA256E-s<size>--<sha256>.<ext>`.
- Artifacts stay locked. A locked file whose content is absent is a dangling symbolic
  link and fails to open, where an unlocked one is pointer text that reads like content.
- `epistem init` sets [`annex.dotfiles`](https://git-annex.branchable.com/git-annex-config/)
  for every clone. Without it git-annex adds a file under a dot directory to git as an
  ordinary blob.
- The minimum git-annex is 10.20261026 (`epistem/annex-min-version.md`). It is needed
  only when the store has artifacts, and an older one is never run on the repository.
- A record keeps a text reading of each artifact: the values taken from it and how they
  were derived. A reader may be unable to fetch the bytes or to open the format.
- Not `Decided`: `epistem artifact add` passes `--backend=SHA256E`, `--force-large`, and
  `annex.addunlocked=false`, so a clone's settings cannot change the result. On Linux
  every git-annex process gets `LC_ALL=C.UTF-8` (`epistem/annex-c-locale.md`).
- Not `Decided`: a stem may cite an artifact that another record's directory holds, so
  that a document several records quote is stored once. `epistem artifact add` on the
  stored file, with `--record` and `--stem`, writes its path and key into that stem.
- epistem does not create or configure remotes. A remote whose address is private is
  created with [`git annex initremote --private`](https://git-annex.branchable.com/git-annex-initremote/).
  A GitHub repository can hold the bytes itself as a git-lfs special remote, and a fresh
  clone then needs no setup (`epistem/annex-git-lfs-github.md`).

## AGENTS.md block

`epistem index` and `epistem new` write the block between `<!-- epistem:begin -->` and
`<!-- epistem:end -->`: the wording in `src/agents_block.md`, with one line per record in
id order. Text outside the markers is kept, a file without them gets the block appended,
and marker lines inside a fenced code block are not markers.

What each sentence of the wording did in the eval is in the `eval-*` records and
`epistem/live-run-recheck-by-rewrite.md`. The sentence that says which facts need a
record is `Proposed`: the eval ran with an earlier one (`epistem/eval-write-gate.md`).
Which harness layouts load the block is in `epistem/agents-md-loading.md`.

## Commands that write

- A command that writes a record runs the checks on what it is about to write. It
  refuses, with exit code 2 and nothing written, when the record would have an error
  that it does not have now. An error whose stem number, size, or line number moved is
  the same error (`epistem/write-gate.md`). `epistem new --draft` skips this, and
  `confidence-outdated` does not block, since new evidence is newer than the judgment by
  its nature.
- A writing command holds one lock for the store, `epistem.lock` in the git directory.
  A command that waits for it says so on standard error after 2 seconds, and exits with
  2 after 30 seconds or the number of seconds in `EPISTEM_LOCK_TIMEOUT`.
- `EPISTEM_TODAY=YYYY-MM-DD` overrides today's date, which decides expiry.
- `epistem new` wraps a `--claim` or `--reason` paragraph that was given as one line at
  88 characters. Lines that the writer broke are kept.
- `epistem revise` takes the reason to be the last paragraph of a body that has several,
  and the claim to be the paragraphs before it. A body with a code block is replaced
  only whole, by `--claim` and `--reason` together (`Proposed`).
- `epistem stem remove` moves the later stems up by one. It, `epistem remove`,
  `epistem rename`, and `epistem merge` leave artifacts where they are (`Proposed`).

## Limits

- A store holds only what can be committed to its repository. A fact that cannot be,
  such as a private host or a site's setup, goes in the user's global store when there
  is one, and is otherwise not recorded (`Decided`). A global store is a store in a
  private repository of its own, for findings that belong to no one project. `--root`
  selects it for any command (`epistem/global-store-private-facts.md`).
- The eval covered two models of one family on one harness and a synthetic project.
- git-annex replaces a linked worktree's `.git` file with a symbolic link
  ([tip](https://git-annex.branchable.com/tips/Using_git-worktree_with_annex/)). The tests
  cover that. Tools that manage worktrees are untested. `epistem init` in a linked
  worktree runs `git annex init` in the main one, where git reads the hooks
  (`epistem/annex-init-linked-worktree.md`).
- git-annex records a `user@host:path` description of each clone, and initializes a
  clone by itself the first time `check` or `artifact get` needs the annex
  (`epistem/annex-auto-init.md` and the records that cite it). Left as it is (`Decided`).

## Open questions

| Question | Version 0.1 |
| --- | --- |
| Hypothesis as a record with no stems, or as a stem provenance | A record with no stems. `hypothesis` is rejected as a provenance |
| The directory name, and stores in a monorepo | `epistem/` at the repository root, one store per repository |
| A global store's location, a short flag for it, and loading its index in every session | No support beyond `--root <dir>` |
| Default expiry periods per provenance | `stem add` writes 30 days for `message`, `post`, and `command`. No period is enforced |
| Whether `check` scans for secrets itself or calls an existing scanner | A built-in scan with a short list of patterns |
| Distribution | crates.io, published from a GitHub Release, and from a checkout by `cargo install` or pre-commit. No prebuilt binaries |
| Whether records are marked `linguist-generated` in pull request diffs | Not addressed |
| A line limit for `output` | Not set. The record size limit bounds it |

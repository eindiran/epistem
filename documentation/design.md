# epistem design

The contract of `epistem` 0.1.0: the record format, what `epistem check` reports, and the
limits. `epistem <command> --help` is the command reference, and [hooks.md](hooks.md)
covers hooks and CI. The findings behind the choices are records in `epistem/`.

An item marked `Decided` is settled. Everything else is a default that has not been
reviewed, built as written here.

## Layout

```
<repo>/
├── AGENTS.md                      holds the generated epistem block
└── epistem/
    ├── <record-id>.md             one record per file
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
| `document` | Documentation, a spec, a datasheet, a paper | `title`, `revision`, `locator`, `quote`, `observed` | A new revision |
| `source` | A direct read of code or data in the repository | `path`, and `quote` or `sha256` | The quote leaves the file, or the hash changes |
| `command` | Output of a command, tool, or script | `run`, `output`, `observed`, `expires` | The expiry date passes, or the environment changes |
| `measurement` | A measurement by an agent or a person | `instrument`, `method`, `value`, `uncertainty`, `samples`, `by`, `observed` | The hardware or firmware revision changes |
| `record` | An inference from another record | `id` of the premise | The premise changes |

- Any stem may also carry `artifact` and `key`, given together, and any field the table
  lists for another provenance, such as `expires`. Any other field name is an error.
- A `quote` is verbatim. `epistem check` compares a `source` quote with its file after
  collapsing each run of whitespace to one space. `sha256` stands in for `quote` for a
  file that cannot be quoted, and a stem with both is checked against both.
- `run` is one command: the exact command line that printed `output`, written so that it
  can be run again. A method with several steps goes in a committed script that prints
  what `output` quotes, with values that differ between runs masked.
- epistem never runs the command in `run`. The writer runs it, where an agent's harness
  shows the command and can refuse it, and pipes the output in.
- Provenances are not ranked. A datasheet outranks a measurement for a rated limit, and
  a measurement outranks a datasheet for what one board does.

| Field | Value |
| --- | --- |
| `observed`, `expires` | A date as `YYYY-MM-DD`, in a string or as a bare TOML date. A stem is valid through `expires`, which may not be before `observed`. `observed` may be at most one day after today, for a writer whose time zone is ahead of the checker's |
| `assessed` | A date in the same form, at most one day after today and not before the `observed` of a stem |
| `samples` | An integer of at least 1 |
| `sha256` | 64 hexadecimal characters, in either case |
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
- `confidence-outdated`: `assessed` is before the `observed` of a stem. `source` and
  `record` stems have no `observed`, so only the comparison with the base covers them.

## State

No status is stored. `epistem list` and `epistem show` compute it from the stems.

| State | Computed when |
| --- | --- |
| `needs-recheck` | A `source` stem's quote is gone or its hash differs, a stem is past `expires`, or a `record` stem's premise is missing, invalid, or `needs-recheck` |
| `hypothesis` | The record does not need a recheck and is not grounded |
| `supported` | The record is grounded and no stem is stale |
| `invalid` | The file is not a well-formed record |

- A record is grounded when it has at least one stem and every record that its `record`
  stems name is grounded. Records that cite only each other, or themselves, never are,
  so a second record citing a guess does not make the guess supported.
- A record that is no longer true is corrected in place or deleted. A dead end worth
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
- epistem does not create or configure remotes. A remote whose address is private is
  created with [`git annex initremote --private`](https://git-annex.branchable.com/git-annex-initremote/).

## AGENTS.md block

`epistem index` and `epistem new` write the block between `<!-- epistem:begin -->` and
`<!-- epistem:end -->`: the wording in `src/agents_block.md`, with one line per record in
id order. Text outside the markers is kept, a file without them gets the block appended,
and marker lines inside a fenced code block are not markers.

What each sentence of the wording did in the eval is in the `eval-*` records and
`epistem/live-run-recheck-by-rewrite.md`. Which harness layouts load the block is in
`epistem/agents-md-loading.md`.

## Commands that write

- A command that writes a record runs the checks on what it is about to write. It
  refuses, with exit code 2 and nothing written, when the store would have an error that
  it does not have now. `epistem new --draft` skips this, and `confidence-outdated` does
  not block, since new evidence is newer than the judgment by its nature.
- A writing command holds one lock for the store, `epistem.lock` in the git directory.
  A command that waits for it says so on standard error after 2 seconds, and exits with
  2 after 30 seconds or the number of seconds in `EPISTEM_LOCK_TIMEOUT`.
- `EPISTEM_TODAY=YYYY-MM-DD` overrides today's date, which decides expiry.

## Checks

`epistem check` prints one line per finding, in record id order, then a count. It exits
with 1 when it found an error. Any command exits with 2 when it could not be carried out.

```text
epistem/batch-limit.md: error: stem 1 (source): the quote is not in `src/limits.py` [source-drift]
1 error, 0 warnings
```

| Name | Reports | Result |
| --- | --- | --- |
| `record-format` | No front matter, invalid TOML, a missing or invalid record field, an empty body, or a file name that is not UTF-8 | Error |
| `record-location` | A Markdown file in a subdirectory of the store other than `.artifacts/` | Error |
| `stem-field` | A required stem field is missing, or a stem field is invalid | Error |
| `source-drift` | A `source` stem's quote is not in its file, or its hash differs | Error |
| `premise-missing` | A `record` stem names a record that does not exist | Error |
| `stem-expired` | A stem is past its `expires` date | Warning |
| `confidence-unchanged` | A record's stems changed and neither its `confidence` nor its `assessed` did | Error, `Decided` |
| `confidence-outdated` | `assessed` is before the `observed` of a stem | Error |
| `index-block` | The `AGENTS.md` block differs from what `epistem index` would write | Error |
| `budget` | The store, a record, or a topic is over its limit | Error |
| `secret` | A record contains something that looks like a secret | Error |
| `temporary-file` | A `.epistem-*.tmp` file that a stopped command left beside `AGENTS.md` or in the store | Warning, error when staged |
| `annex-version` | git-annex is missing or older than the minimum, in a store that has artifacts | Error, `Decided` |
| `artifact-key` | A cited key does not match its file, or the cited file is not an annexed artifact | Error, `Decided` |
| `artifact-blob` | A file under `.artifacts/` is tracked as anything other than a locked annexed file | Error |
| `artifact-copies` | An artifact has no known copy | Warning, `Decided` |
| `artifact-uncited` | No stem cites an artifact | Warning |

- A quote that is gone is an error so that the agent making the change rechecks the
  record in that change. An expired stem only warns, since a date passing is unrelated
  to the commit being checked.
- The secret scan matches private key blocks, passwords inside URLs, and the token
  formats of AWS, GitHub, Slack, Google, JSON Web Tokens, and keys with an `sk-` prefix.
  It has no rule for a generic `password = ...` assignment, which a quote of
  configuration code would match, and no way to suppress a finding. A URL passes when
  its password part is a placeholder such as `PASSWORD`, `<password>`, or `$NAME`.

## Budget

`epistem check` enforces these, and the block does not state them. The numbers are
placeholders (`epistem/survey-store-size.md`).

- At most 40 records in a store
- At most 4096 bytes per record file
- At most 80 characters in a `topic`, not counting the rest of its index line

## Limits

- The store holds only what can be committed to its repository. A fact that cannot be,
  such as a private host or a site's setup, has no place in it (`Decided`).
- The eval covered two models of one family on one harness and a synthetic project.
- git-annex replaces a linked worktree's `.git` file with a symbolic link
  ([tip](https://git-annex.branchable.com/tips/Using_git-worktree_with_annex/)). The tests
  cover that. Tools that manage worktrees are untested.
- git-annex records a `user@host:path` description of each clone, and initializes a
  clone by itself the first time `check` or `artifact get` needs the annex
  (`epistem/annex-auto-init.md` and the records that cite it). Left as it is (`Decided`).

## Open questions

| Question | Version 0.1 |
| --- | --- |
| Hypothesis as a record with no stems, or as a stem provenance | A record with no stems. `hypothesis` is rejected as a provenance |
| The directory name, and stores in a monorepo | `epistem/` at the repository root, one store per repository |
| Default expiry periods per provenance | `stem add` writes 30 days for `message`, `post`, and `command`. No period is enforced |
| Whether `check` scans for secrets itself or calls an existing scanner | A built-in scan with a short list of patterns |
| Distribution | Built from a checkout, by `cargo install` or by pre-commit. No prebuilt binaries |
| Whether records are marked `linguist-generated` in pull request diffs | Not addressed |
| A line limit for `output` | Not set. The record size limit bounds it |

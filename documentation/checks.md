# epistem checks

What `epistem check` reports, its exit codes, and the size limits it enforces. The record
format is in [design.md](design.md), where `Decided` and `Proposed` are explained, and
[hooks.md](hooks.md) covers running the check from hooks and CI.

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
| `source-drift` | A `source` stem's quote is not in what it cites, its hash differs, or its `absent` text is there | Error |
| `commit-missing` | The clone does not have the commit of a `source` stem's `rev`, as in a shallow clone, so the stem is not compared | Warning, `Proposed` |
| `content-missing` | The clone does not have the content of an annexed file that a `source` stem cites, so the stem is not compared | Warning, `Proposed` |
| `premise-missing` | A `record` stem names a record that does not exist | Error |
| `stem-expired` | A stem is past its `expires` date | Warning |
| `document-copy` | A `document` stem has a `url` that ends in `.pdf` and no `artifact` | Warning, `Proposed` |
| `confidence-unchanged` | A record's `judged` does not match its stems. Without `judged`: its stems changed, and neither its `confidence` nor its `assessed` did | Error, `Decided` |
| `confidence-outdated` | `assessed` is before the `observed` of a stem | Error |
| `index-block` | The `AGENTS.md` block differs from what `epistem index` would write | Error |
| `budget` | A record or a topic is over its limit. As a warning: the epistem block is over its line limit (`Proposed`) | Error |
| `secret` | A record contains something that looks like a secret | Error |
| `temporary-file` | A `.epistem-*.tmp` file that a stopped command left beside `AGENTS.md` or in the store | Warning, error when staged |
| `annex-version` | git-annex is missing or older than the minimum, in a store that has artifacts | Error, `Decided` |
| `artifact-key` | A cited key does not match its file, or the cited file is not an annexed artifact | Error, `Decided` |
| `artifact-blob` | A file under `.artifacts/` is tracked as anything other than a locked annexed file | Error |
| `artifact-copies` | An artifact has no known copy | Warning, `Decided` |
| `artifact-uncited` | No stem cites an artifact | Warning |
| `doc-size` | A Markdown file outside the store is over its line limit | Error when the file is new or has more lines than at `--base`, warning otherwise, `Proposed` |
| `ignore-tag` | An `epistem:ignore` tag names another check than `doc-size` or gives no reason. As a warning: too many docs are exempt | Error, `Proposed` |
| `dangling-pointer` | A tracked file outside the store names `epistem/<id>.md`, and the store has no such record | Warning, `Proposed` |

- A quote that is gone is an error so that the agent making the change rechecks the
  record in that change. An expired stem only warns, since a date passing is unrelated
  to the commit being checked, and so does a commit or the content of an annexed file
  that the clone lacks, since the stem is not known to be wrong.
- The secret scan matches private key blocks, passwords inside URLs, and the token
  formats of AWS, GitHub, Slack, Google, JSON Web Tokens, and keys with an `sk-` prefix.
  It has no rule for a generic `password = ...` assignment, which a quote of
  configuration code would match, and no way to suppress a finding. A URL passes when
  its password part is a placeholder such as `PASSWORD`, `<password>`, `$NAME`,
  `{password}`, or `%s`.

## Budget

`epistem check` enforces these, and the block does not state them. The numbers are
placeholders (`epistem/survey-store-size.md`).

- At most 4096 bytes per record file
- At most 80 characters in a `topic`, not counting the rest of its index line
- A warning when the epistem block in `AGENTS.md` is over 250 lines, markers included
  (`Proposed`). The number of records has no limit. The 250 is not measured
  (`epistem/index-size-limit.md`) and is to be evaluated as stores grow.
- `index_lines` under `[budget]` in `epistem/config.toml` replaces the 250. The file is
  optional and committed with the store; a staged run reads the staged one. A key or
  value that is not a setting stops the check with exit code 2.

## Docs

`Proposed`. `doc-size` covers the Markdown files that git tracks, other than the store,
`AGENTS.md` and `CLAUDE.md` in any directory, and files under a directory whose name
starts with a dot. A staged run reads them from the index.

- A `README.md` has at most 100 lines, and any other file 250.
- A file over its limit that did not grow since `--base`, by default `HEAD`, is a
  warning, so that a doc that was long already does not fail every run. A file that
  was moved since is compared with the file it was there.
- `skip` under `[docs]` in `epistem/config.toml` lists files and directories, relative
  to the repository root, that have no limit: `skip = ["vendor/"]` for Markdown that
  the repository holds and does not write.
- A file with the line `<!-- epistem:ignore doc-size: <reason> -->` is exempt. The tag is
  for one procedure or reference that has to be read whole, where parts read in sequence
  would be worse than the length. A tag in a code block is an example.
- `epistem:ignore <check>: <reason>` is the form, and `doc-size` is the only check it
  can name. The reason may not be blank.
- The count line says how many docs are exempt, and `--format json` lists each one in
  `exempt` with its `path`, `check`, `lines`, and `reason`.
- More than 3 exempt docs is a warning. So is more than one, when they are over a
  quarter of the docs checked.

## Pointers

`Proposed`. `dangling-pointer` searches the files that git tracks, other than the store
and `AGENTS.md`, for `epistem/<id>.md`. A staged run reads them from the index.

- A name directly after a quote mark, at the end of a longer path such as
  `docs/epistem/<id>.md`, or in a Markdown code block is data or an example, and is not
  reported (`epistem/dangling-pointer-rule.md`). A relative link such as
  `../epistem/<id>.md` is a pointer.
- `skip` under `[pointers]` in `epistem/config.toml` lists files and directories,
  relative to the repository root, that are not searched: `skip = ["tests/"]` for
  fixtures that name records.
- `epistem rename` and `epistem merge` rewrite the pointers to a record, by the same
  rule and in skipped files too, with the `record` stems that cite it. `epistem remove`
  lists the pointers to the record it removed and leaves them.

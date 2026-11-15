//! Size limits for a store, enforced by `epistem check`. The numbers are placeholders.
//! See epistem/survey-store-size.md and epistem/eval-budget-in-block.md

pub(crate) const MAX_RECORD_BYTES: usize = 4096;
/// On the topic alone: a limit on the whole index line would leave a long id a short
/// topic.
pub(crate) const MAX_TOPIC_CHARS: usize = 80;
/// Lines of the epistem block in `AGENTS.md`, markers included, past which the check
/// warns. `index_lines` under `[budget]` in `epistem/config.toml` replaces it. Not
/// measured: epistem/index-size-limit.md
pub(crate) const DEFAULT_MAX_INDEX_LINES: usize = 250;

// Line limits for the Markdown files outside the store, which `epistem check` reports as
// `doc-size`. A file with an `epistem:ignore doc-size` tag is exempt.
pub(crate) const MAX_README_LINES: usize = 100;
pub(crate) const MAX_DOC_LINES: usize = 250;
/// More exempt docs than this is a warning.
pub(crate) const MAX_EXEMPT_DOCS: usize = 3;
/// So is more than one exempt doc when they are more than one in this many of the
/// checked docs. One exempt doc alone never is, however few docs there are.
pub(crate) const MAX_EXEMPT_DOCS_ONE_IN: usize = 4;

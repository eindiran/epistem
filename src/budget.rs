//! Size limits for a store. `epistem check` enforces them.
//!
//! The numbers are placeholders from `documentation/design.md`. The `AGENTS.md` block
//! does not state them: in the eval, a stated limit suppressed note writing.

/// Most records a store may hold.
pub(crate) const MAX_RECORDS: usize = 40;
/// Largest record file, in bytes (4 KB).
pub(crate) const MAX_RECORD_BYTES: usize = 4096;
/// Longest line of the index in the `AGENTS.md` block, in characters.
pub(crate) const MAX_INDEX_LINE_CHARS: usize = 100;

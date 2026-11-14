//! Size limits for a store. `epistem check` enforces them.
//!
//! The numbers are placeholders from `documentation/design.md`. The `AGENTS.md` block
//! does not state them: in the eval, a stated limit suppressed note writing.

/// Most records a store may hold.
pub(crate) const MAX_RECORDS: usize = 40;
/// Largest record file, in bytes (4 KB).
pub(crate) const MAX_RECORD_BYTES: usize = 4096;
/// Longest `topic`, in characters. The rest of a record's index line is its path, which
/// the id fixes, so a limit on the whole line would leave a long id a short topic.
pub(crate) const MAX_TOPIC_CHARS: usize = 80;

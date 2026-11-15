//! Size limits for a store, enforced by `epistem check`. The numbers are placeholders.
//! See epistem/survey-store-size.md and epistem/eval-budget-in-block.md

pub(crate) const MAX_RECORDS: usize = 40;
pub(crate) const MAX_RECORD_BYTES: usize = 4096;
/// On the topic alone: a limit on the whole index line would leave a long id a short
/// topic.
pub(crate) const MAX_TOPIC_CHARS: usize = 80;

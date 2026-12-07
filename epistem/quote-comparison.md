+++
id = "quote-comparison"
topic = "how a source quote is compared with its file: whole lines or whole words"
confidence = "high"
assessed = "2026-12-07"
judged = "ab3f61bb4e3ef340"
recheck = "Ask the owner whether the decision stands. For the rule, run cargo test --lib state:: and read the cases of the tests named a_quote_of_code and a_quote_of_prose."

[[stem]]
provenance = "message"
who = "the repository's owner"
where = "answer to the question how strict a match should be, among whole lines, whole words, and lines for code with words for Markdown, 2026-12-07"
quote = "Lines for code, words for Markdown"
observed = "2026-12-07"
expires = "2027-12-07"

[[stem]]
provenance = "source"
path = "src/state.rs"
quote = '''
    /// How a quote of what is cited is compared with it. A file that can change is
    /// quoted in whole lines, unless it holds prose. What a commit holds cannot change,
    /// so part of a line may be quoted from it.
    pub(crate) fn comparison(self) -> Comparison {
        match self {
            Self::File(path) if !is_prose(path) => Comparison::Lines,
            Self::File(_) | Self::FileAt { .. } | Self::Message(_) => Comparison::Words,
        }
    }

'''

[[stem]]
provenance = "measurement"
instrument = "a script that compares each quote of a path with the lines of its file"
method = "over the source stems of this store that have a path and a quote and no rev, on 2026-12-07"
value = "25 of 26 quotes are whole lines of their file; the other is a quote of a Markdown file across a line break"
uncertainty = "none, a count"
samples = 1
by = "agent"
observed = "2026-12-07"

[[stem]]
provenance = "source"
path = "tests/cli/refresh.rs"
quote = '''
        ("MAX_BATCH = 50 if FAST else 5\n", "not whole lines of"),
        ("MAX_BATCH = 500\n", "not in"),
        ("OLD_MAX_BATCH = 50\n", "not in"),
'''
+++

A source quote has to be whole lines of a file that can change, and whole words of a .md
or .txt file, of a file at a rev, and of a commit message. Until 0.1.0 a quote matched
wherever the file contained it once whitespace was collapsed, so epistem check passed
after a quoted MAX_BATCH = 50 became MAX_BATCH = 500, OLD_MAX_BATCH = 50, or MAX_BATCH =
50 if FAST else 5. Whole lines catch all three. Prose is wrapped again without a change
to what it says, so whole lines would fail every quote of a reflowed doc, and whole
words still catch a word or a number that grew. What a commit holds cannot change, and
part of a line may be quoted from it. The owner chose this split by file extension on
2026-12-07.

High: the decision is the owner's word, the three cases are in the test quoted here, and
the count of this store's quotes was taken on the day recorded.

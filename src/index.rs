//! The generated block in `AGENTS.md`: fixed guidance and one index line per record.
//!
//! The block's wording is in `agents_block.md` and nowhere else. What each sentence did in
//! the eval is in the `eval-*` records in `epistem/`.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};

use crate::config;
use crate::edit;
use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::layout::{AGENTS_FILE, STORE_DIR};
use crate::store::{RecordFile, Store, link_target, record_id, record_rel_path, replace_file};

pub(crate) const BEGIN: &str = "<!-- epistem:begin -->";
pub(crate) const END: &str = "<!-- epistem:end -->";

const TEMPLATE: &str = include_str!("agents_block.md");
const DIR_PLACEHOLDER: &str = "{{dir}}";
/// Stands on a line of its own in the template, followed by a blank line.
const INDEX_PLACEHOLDER: &str = "{{index}}\n\n";

pub(crate) fn line(file_id: &str, topic: &str) -> String {
    format!("- `{}`: {topic}", record_rel_path(file_id))
}

/// The index lines for `files`, in the order given. Fails on the first record whose
/// topic cannot be read, since an index that left it out would hide the record.
pub(crate) fn lines(files: &[RecordFile]) -> Result<Vec<String>, Error> {
    files
        .iter()
        .map(|file| {
            let unusable = |message: &str| Error::Record {
                path: file.rel_path(),
                message: message.to_owned(),
            };
            let record = match &file.parsed {
                Ok(parsed) => &parsed.record,
                Err(message) => return Err(unusable(message)),
            };
            if record.topic.is_empty() || record.topic.contains('\n') {
                return Err(unusable("`topic` is missing or is not a single line"));
            }
            Ok(line(&file.file_id, &record.topic))
        })
        .collect()
}

/// The ids of the records that the index lines of `block` list.
pub(crate) fn listed(block: &str) -> Vec<&str> {
    block
        .lines()
        .filter_map(|line| {
            let (path, _) = line.strip_prefix("- `")?.split_once("`: ")?;
            record_id(path)
        })
        .collect()
}

/// The whole block, from [`BEGIN`] to [`END`], without a trailing newline.
pub(crate) fn render(index_lines: &[String]) -> String {
    let index = if index_lines.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", index_lines.join("\n"))
    };
    let body = TEMPLATE
        .replace(DIR_PLACEHOLDER, STORE_DIR)
        .replace(INDEX_PLACEHOLDER, &index);
    format!("{BEGIN}\n{}\n{END}", body.trim_end())
}

/// A Markdown code fence line: three or more backticks or tildes after at most three
/// spaces. Returns the fence character, the length of the run, and the rest of the line.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let marker = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = rest.chars().take_while(|c| *c == marker).count();
    (length >= 3).then(|| (marker, length, &rest[length..]))
}

/// Which lines of a Markdown text are code: a fence line, or a line of a fenced block.
#[derive(Debug, Default)]
pub(crate) struct Fences {
    /// The character and length of the fence that is open. Markdown closes a fence only
    /// with the same character, at least as long, and nothing after it.
    open: Option<(char, usize)>,
}

impl Fences {
    /// Whether `line` is code. The lines of a text are given in order, one per call.
    pub(crate) fn is_code(&mut self, line: &str) -> bool {
        let Some((marker, length, rest)) = fence(line) else {
            return self.open.is_some();
        };
        match self.open {
            // Backticks after the run make it inline code, which opens nothing.
            None if marker == '~' || !rest.contains('`') => {
                self.open = Some((marker, length));
            }
            Some((opened, opened_length))
                if marker == opened && length >= opened_length && rest.trim().is_empty() =>
            {
                self.open = None;
            }
            _ => {}
        }
        true
    }
}

/// The line, counted from 1, of a code fence in `text` that is never closed. Such a fence
/// runs to the end of the file, so a block written after it is code: its markers are
/// not found, and each write would append another block.
pub(crate) fn open_fence(text: &str) -> Option<usize> {
    let mut fences = Fences::default();
    let mut opened = None;
    for (index, line) in text.lines().enumerate() {
        let was_open = fences.open.is_some();
        fences.is_code(line);
        if !was_open && fences.open.is_some() {
            opened = Some(index + 1);
        }
    }
    fences.open.and(opened)
}

/// The byte range of the block in `text`, from the start of the [`BEGIN`] line to the
/// end of the [`END`] marker. `None` when `text` has neither marker.
///
/// Marker lines inside a fenced code block are not markers. A file that shows the
/// markers as an example would otherwise have its example overwritten.
fn find(text: &str) -> Result<Option<(usize, usize)>, String> {
    let mut begin = None;
    let mut end = None;
    let mut fences = Fences::default();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if fences.is_code(line) {
            continue;
        }
        let trimmed = line.trim();
        if trimmed == BEGIN {
            if begin.is_some() {
                return Err(format!("{AGENTS_FILE} has more than one `{BEGIN}` line"));
            }
            begin = Some(start);
        } else if trimmed == END {
            if end.is_some() {
                return Err(format!("{AGENTS_FILE} has more than one `{END}` line"));
            }
            end = Some(start + line.trim_end().len());
        }
    }
    match (begin, end) {
        (None, None) => Ok(None),
        (Some(begin), Some(end)) if begin < end => Ok(Some((begin, end))),
        (Some(_), Some(_)) => Err(format!("{AGENTS_FILE} has `{END}` before `{BEGIN}`")),
        (Some(_), None) => Err(format!("{AGENTS_FILE} has `{BEGIN}` without `{END}`")),
        (None, Some(_)) => Err(format!("{AGENTS_FILE} has `{END}` without `{BEGIN}`")),
    }
}

/// The block as it stands in `text`, or `None` when there is none.
pub(crate) fn current(text: &str) -> Result<Option<&str>, String> {
    Ok(find(text)?.map(|(begin, end)| &text[begin..end]))
}

/// Whether `text` holds exactly `block`. Line endings are not compared, so a file with
/// Windows line endings is not reported as out of date.
pub(crate) fn is_current(text: &str, block: &str) -> Result<bool, String> {
    Ok(current(text)?.is_some_and(|found| found.replace("\r\n", "\n") == block))
}

/// `text` with its block replaced by `block`. A text without a block gets it appended
/// after a blank line. Everything outside the block is kept as it is.
pub(crate) fn replace(text: &str, block: &str) -> Result<String, String> {
    // The block is written with the line ending the file has.
    let eol = edit::line_ending(text);
    let block = block.replace('\n', eol);
    Ok(match find(text)? {
        Some((begin, end)) => format!("{}{block}{}", &text[..begin], &text[end..]),
        None if text.trim().is_empty() => format!("{block}{eol}"),
        None => {
            if let Some(line) = open_fence(text) {
                return Err(format!(
                    "{AGENTS_FILE} has a code fence, opened on line {line}, that is never closed, and the block would be written inside it: close the fence"
                ));
            }
            format!("{}{eol}{eol}{block}{eol}", text.trim_end())
        }
    })
}

/// The content of `AGENTS.md`, or an empty string when the file does not exist.
pub(crate) fn read_agents(store: &Store) -> Result<String, Error> {
    let path = store.agents_path();
    match fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(Error::Read { path, source }),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Unchanged,
    Written,
}

/// Regenerates the block in `AGENTS.md` from the records in the store, creating the file
/// when it does not exist.
pub(crate) fn write(store: &Store) -> Result<Outcome, Error> {
    let block = render(&lines(&store.load()?)?);
    let before = read_agents(store)?;
    if is_current(&before, &block).map_err(Error::Invalid)? {
        return Ok(Outcome::Unchanged);
    }
    let after = replace(&before, &block).map_err(Error::Invalid)?;
    replace_file(&store.agents_path(), &after)?;
    Ok(Outcome::Written)
}

/// [`write`], then a line on `out` that says whether the file changed.
pub(crate) fn write_and_say(store: &Store, out: &mut dyn Write) -> Result<(), Error> {
    let message = match write(store)? {
        Outcome::Written => format!("wrote the epistem block to {AGENTS_FILE}"),
        Outcome::Unchanged => format!("the epistem block in {AGENTS_FILE} is up to date"),
    };
    writeln!(out, "{message}").map_err(Error::Output)
}

/// `epistem index`.
pub(crate) fn index(store: &Store, out: &mut dyn Write) -> Result<(), Error> {
    let _lock = store.lock()?;
    write_and_say(store, out)
}

/// The block that `epistem index` would write, when it has more lines than `max`. A
/// warning: the limit is not measured, and a long index does not make a record wrong.
pub(crate) fn check_size(files: &[RecordFile], max: usize) -> Vec<Finding> {
    // A record without a usable topic has a finding of its own, and no block can be
    // generated to count until it is fixed.
    let Ok(lines) = lines(files) else {
        return Vec::new();
    };
    let count = render(&lines).lines().count();
    if count <= max {
        return Vec::new();
    }
    vec![Finding::warning(
        Check::Budget,
        AGENTS_FILE,
        format!(
            "the epistem block is {count} lines, over the limit of {max}: delete or merge records that are no longer needed, or set a higher `index_lines` under `[budget]` in `{STORE_DIR}/{}`",
            config::CONFIG_FILE
        ),
    )]
}

/// The block in `AGENTS.md` against what `epistem index` would write.
pub(crate) fn check_block(files: &[RecordFile], agents: &str) -> Vec<Finding> {
    // A record without a usable topic already has a finding, and no index can be
    // generated to compare against until it is fixed.
    let Ok(lines) = lines(files) else {
        return Vec::new();
    };
    let message = match is_current(agents, &render(&lines)) {
        Ok(true) => return Vec::new(),
        Ok(false) => match current(agents) {
            Ok(None) => match open_fence(agents) {
                Some(line) => format!(
                    "there is no epistem block outside the code fence that is opened on line {line} and never closed: close the fence, delete any block inside it, then run `epistem index`"
                ),
                None => "there is no epistem block: run `epistem index`".to_owned(),
            },
            _ => "the epistem block is out of date: run `epistem index`".to_owned(),
        },
        Err(message) => message,
    };
    vec![Finding::error(Check::IndexBlock, AGENTS_FILE, message)]
}

/// [`index_block`] for a staged run, where `files` and `agents` are from the index and
/// `repo` is the work tree. The two can differ because one was staged without the other.
/// `epistem index` would then write the block that the work tree already has, so the
/// finding names the file to stage.
pub(crate) fn check_staged_block(
    files: &[RecordFile],
    agents: &str,
    repo: &Store,
) -> Result<Vec<Finding>, Error> {
    let found = check_block(files, agents);
    let (false, Ok(lines), Ok(staged_block)) = (found.is_empty(), lines(files), current(agents))
    else {
        return Ok(found);
    };
    let staged: BTreeSet<&str> = files.iter().map(|file| file.file_id.as_str()).collect();
    let not_staged: Vec<Finding> = staged_block
        .map_or_default(listed)
        .into_iter()
        // A record added with `git add --intent-to-add` is one of these: the index
        // names it and holds none of it.
        .filter(|id| !staged.contains(id) && repo.has_record(id))
        .map(|id| {
            let path = record_rel_path(id);
            let message = format!(
                "the staged block lists `{id}`, and `{path}` is not staged: run `git add {path}`"
            );
            Finding::error(Check::IndexBlock, AGENTS_FILE, message)
        })
        .collect();
    if !not_staged.is_empty() {
        return Ok(not_staged);
    }
    if is_current(&read_agents(repo)?, &render(&lines)) != Ok(true) {
        return Ok(found);
    }
    // Through a symbolic link the block is in the file that the link names, and that
    // file is the one to stage.
    let holder = link_target(repo.root(), AGENTS_FILE).unwrap_or_else(|| AGENTS_FILE.to_owned());
    let message = match staged_block {
        Some(_) => format!(
            "the staged block does not match the staged records, and the block in the work tree does: run `git add {holder}`"
        ),
        None => format!(
            "the index has no epistem block in `{AGENTS_FILE}`, and the block in the work tree matches the staged records: run `git add {holder}`"
        ),
    };
    Ok(vec![Finding::error(
        Check::IndexBlock,
        AGENTS_FILE,
        message,
    )])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::Severity;
    use crate::finding::testing::summary;
    use crate::store::testing::plain;

    fn sample_lines() -> Vec<String> {
        vec![
            line("a-first", "the first topic"),
            line("b-second", "the second topic"),
        ]
    }

    #[test]
    fn a_block_is_not_written_inside_a_code_fence_that_is_never_closed() {
        let block = render(&sample_lines());
        let open = "# Agents\n\nRun this first:\n\n```sh\nmake check\n";
        assert_eq!(open_fence(open), Some(5));
        assert_eq!(
            replace(open, &block).unwrap_err(),
            "AGENTS.md has a code fence, opened on line 5, that is never closed, and the block would be written inside it: close the fence"
        );

        // A fence that is closed, and one that is opened after the block, change nothing.
        let closed = format!("{open}```\n");
        assert_eq!(open_fence(&closed), None);
        let written = replace(&closed, &block).unwrap();
        assert!(written.ends_with(&format!("```\n\n{block}\n")), "{written}");
        let after = format!("{written}\n~~~\nan example\n");
        assert_eq!(
            open_fence(&after),
            Some(closed.lines().count() + block.lines().count() + 3)
        );
        assert_eq!(replace(&after, &block).unwrap(), after);
        assert_eq!(open_fence("no fence\n"), None);
    }

    #[test]
    fn the_listed_ids_are_read_back_from_a_block() {
        let block = render(&[
            line("a-first", "the first topic"),
            line("b-second", "a topic with `code`: and a colon"),
        ]);
        assert_eq!(listed(&block), ["a-first", "b-second"]);
        assert_eq!(listed(&render(&[])), Vec::<&str>::new());
        // A line of the same shape that names no record is not an index line.
        assert_eq!(
            listed("- `docs/notes.md`: elsewhere\n- plain\n"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn the_block_lists_records_between_the_fixed_paragraphs() {
        let block = render(&sample_lines());
        let expected_middle = "on what it covers.\n\n\
             - `epistem/a-first.md`: the first topic\n\
             - `epistem/b-second.md`: the second topic\n\n\
             Record what you learn";
        assert!(block.contains(expected_middle), "{block}");
        assert!(block.starts_with("<!-- epistem:begin -->\n## Project knowledge\n\n"));
        // The invitation to write stays word for word as it was measured. The sentence
        // after it says which facts need a record, and the commands that write evidence
        // are named last.
        assert!(block.contains(
            "Record what you learn while working on a task so that later agents do not have to\n\
             rediscover it. A fact needs a record when it took investigation to establish or can stop\n\
             being true, including a result seen during the task, and `epistem new` creates one. What\n\
             a tool's own documentation states gets a link. Evidence is added with `epistem stem add`\n"
        ));
        assert!(!block.contains("Add a record only for"), "{block}");
        assert!(block.ends_with("is recorded is what was printed.\n<!-- epistem:end -->"));
        assert!(block.contains("Records are in `epistem/`, one file per topic."));
        assert!(!block.contains("{{"), "{block}");
    }

    #[test]
    fn an_empty_store_leaves_no_gap_in_the_block() {
        let block = render(&[]);
        assert!(
            block.contains("on what it covers.\n\nRecord what you learn"),
            "{block}"
        );
    }

    #[test]
    fn the_block_does_not_state_the_budget() {
        let block = render(&sample_lines());
        let limits = [
            crate::budget::DEFAULT_MAX_INDEX_LINES,
            crate::budget::MAX_RECORD_BYTES,
            crate::budget::MAX_TOPIC_CHARS,
        ];
        for limit in limits {
            assert!(
                !block.contains(&limit.to_string()),
                "the block mentions {limit}"
            );
        }
    }

    #[test]
    fn windows_line_endings_do_not_make_the_block_stale() {
        let block = render(&sample_lines());
        let text = format!("# Agents\n\n{block}\n").replace('\n', "\r\n");
        assert_eq!(is_current(&text, &block), Ok(true));
        assert_eq!(is_current(&text, &render(&[])), Ok(false));
        assert_eq!(is_current("# Agents\n", &block), Ok(false));
    }

    #[test]
    fn replacing_keeps_the_text_around_the_block() {
        let old = render(&[]);
        let text = format!("# Agents\n\nBuild with make.\n\n{old}\n\n## Style\n\nTabs.\n");
        let new = render(&sample_lines());
        let replaced = replace(&text, &new).unwrap();
        assert_eq!(
            replaced,
            format!("# Agents\n\nBuild with make.\n\n{new}\n\n## Style\n\nTabs.\n")
        );
        assert_eq!(current(&replaced).unwrap(), Some(new.as_str()));
    }

    #[test]
    fn the_block_takes_the_line_ending_of_the_file() {
        let block = render(&sample_lines());
        let windows = "# Agents\r\n\r\nBuild with make.\r\n";
        let appended = replace(windows, &block).unwrap();
        assert_eq!(
            appended,
            format!("{windows}\r\n{}\r\n", block.replace('\n', "\r\n"))
        );
        // Replaced in place, the lines outside the block are left as they are.
        let replaced = replace(&appended, &render(&[])).unwrap();
        assert!(!replaced.replace("\r\n", "").contains('\n'), "{replaced:?}");
        assert_eq!(is_current(&replaced, &render(&[])), Ok(true));
    }

    #[test]
    fn replacing_is_idempotent() {
        let block = render(&sample_lines());
        let once = replace("# Agents\n", &block).unwrap();
        assert_eq!(replace(&once, &block).unwrap(), once);
    }

    #[test]
    fn a_file_without_a_block_gets_it_appended() {
        let block = render(&[]);
        assert_eq!(replace("", &block).unwrap(), format!("{block}\n"));
        assert_eq!(
            replace("# Agents\n\n\n", &block).unwrap(),
            format!("# Agents\n\n{block}\n")
        );
        assert_eq!(current("# Agents\n").unwrap(), None);
    }

    #[test]
    fn broken_markers_are_errors() {
        let cases = [
            (
                format!("{BEGIN}\ntext\n"),
                "has `<!-- epistem:begin -->` without",
            ),
            (
                format!("text\n{END}\n"),
                "has `<!-- epistem:end -->` without",
            ),
            (format!("{END}\n{BEGIN}\n"), "before"),
            (format!("{BEGIN}\n{BEGIN}\n{END}\n"), "more than one"),
            (format!("{BEGIN}\n{END}\n{END}\n"), "more than one"),
        ];
        for (text, expected) in cases {
            let err = replace(&text, "block").unwrap_err();
            assert!(err.contains(expected), "{err}");
            assert!(current(&text).is_err());
        }
    }

    #[test]
    fn markers_shown_in_a_code_fence_are_not_the_block() {
        let block = render(&sample_lines());
        for (open, close) in [("```", "```"), ("~~~", "~~~"), ("````markdown", "`````")] {
            let text = format!(
                "# Agents\n\nThe block looks like this:\n\n{open}\n{BEGIN}\n- records\n{END}\n{close}\n"
            );
            assert_eq!(current(&text), Ok(None), "{open}");
            assert_eq!(
                replace(&text, &block),
                Ok(format!("{text}\n{block}\n")),
                "{open}"
            );
        }
    }

    #[test]
    fn a_block_after_a_closed_fence_is_found() {
        let block = render(&[]);
        let text = format!("```\n{BEGIN}\n{END}\n```\n\n{block}\n");
        assert_eq!(current(&text), Ok(Some(block.as_str())));
    }

    #[test]
    fn only_a_matching_fence_line_closes_a_fence() {
        // Each line after the opening fence looks like a fence and does not close it:
        // too short, the other character, or followed by text.
        for not_a_close in ["```", "~~~~", "```` and text"] {
            let text = format!("````\n{not_a_close}\n{BEGIN}\n{END}\n````\n");
            assert_eq!(current(&text), Ok(None), "{not_a_close}");
        }
        // A longer run of the same character does close it.
        let closed = format!("````\n`````\n{BEGIN}\n{END}\n");
        assert!(current(&closed).unwrap().is_some());
        // A line of backticks with more backticks in it is inline code and opens nothing.
        let inline = format!("```code``` in a sentence\n{BEGIN}\n{END}\n");
        assert!(current(&inline).unwrap().is_some());
    }

    #[test]
    fn a_marker_inside_a_sentence_is_not_a_marker() {
        let text = format!("The block starts at `{BEGIN}` and is generated.\n");
        assert_eq!(current(&text).unwrap(), None);
    }

    #[test]
    fn a_record_without_a_usable_topic_stops_the_index() {
        let unreadable = RecordFile::from_bytes("broken".to_owned(), b"no front matter\n");
        let err = lines(&[unreadable]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "epistem/broken.md: the file does not start with a `+++` front matter line"
        );
    }

    #[test]
    fn the_block_is_a_warning_past_its_line_limit() {
        let many: Vec<RecordFile> = (0..300).map(|n| plain(&format!("r{n}"))).collect();
        let lines = render(&lines(&many).unwrap()).lines().count();
        assert_eq!(check_size(&many, lines), []);
        let over = check_size(&many, lines - 1);
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].severity, Severity::Warning);
        assert!(
            over[0].message.starts_with(&format!(
                "the epistem block is {lines} lines, over the limit of {}: ",
                lines - 1
            )),
            "{over:?}"
        );
        // No block can be generated while a record has no topic.
        let broken = [RecordFile::from_bytes(
            "broken".to_owned(),
            b"# no front matter\n",
        )];
        assert_eq!(check_size(&broken, 1), []);
    }

    #[test]
    fn the_block_has_to_match_the_records() {
        let files = [plain("r")];
        let block = render(&lines(&files).unwrap());
        assert_eq!(check_block(&files, &format!("# Agents\n\n{block}\n")), []);

        let stale = render(&[]);
        assert_eq!(
            summary(&check_block(&files, &format!("{stale}\n"))),
            [
                "AGENTS.md: error: the epistem block is out of date: run `epistem index` [index-block]"
            ]
        );
        assert_eq!(
            summary(&check_block(&files, "# Agents\n")),
            ["AGENTS.md: error: there is no epistem block: run `epistem index` [index-block]"]
        );
        let unclosed = format!("{BEGIN}\n");
        assert_eq!(
            summary(&check_block(&files, &unclosed)),
            [
                "AGENTS.md: error: AGENTS.md has `<!-- epistem:begin -->` without `<!-- epistem:end -->` [index-block]"
            ]
        );
    }

    #[test]
    fn the_block_is_not_compared_while_a_record_has_no_topic() {
        let files = [RecordFile::from_bytes(
            "broken".to_owned(),
            b"# no front matter\n",
        )];
        assert_eq!(check_block(&files, ""), []);
    }
}

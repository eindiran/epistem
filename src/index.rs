//! The generated block in `AGENTS.md`: fixed guidance and one index line per record.
//!
//! The block's wording is in `agents_block.md` and nowhere else, so it can change
//! without touching logic. Its last paragraph, the write gate, is provisional: in the
//! eval it stopped agents from recording a finding that took one command to establish,
//! and it has not been tested on a finding that took effort.

use std::fs;
use std::io;

use crate::error::Error;
use crate::store::{AGENTS_FILE, RecordFile, STORE_DIR, Store, record_rel_path};

/// The line that opens the block.
pub(crate) const BEGIN: &str = "<!-- epistem:begin -->";
/// The line that closes the block.
pub(crate) const END: &str = "<!-- epistem:end -->";

const TEMPLATE: &str = include_str!("agents_block.md");
const DIR_PLACEHOLDER: &str = "{{dir}}";
/// Stands on a line of its own in the template, followed by a blank line.
const INDEX_PLACEHOLDER: &str = "{{index}}\n\n";

/// The index line for a record.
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

/// The byte range of the block in `text`, from the start of the [`BEGIN`] line to the
/// end of the [`END`] marker. `None` when `text` has neither marker.
fn find(text: &str) -> Result<Option<(usize, usize)>, String> {
    let mut begin = None;
    let mut end = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == BEGIN {
            if begin.is_some() {
                return Err(format!("{AGENTS_FILE} has more than one `{BEGIN}` line"));
            }
            begin = Some(offset);
        } else if trimmed == END {
            if end.is_some() {
                return Err(format!("{AGENTS_FILE} has more than one `{END}` line"));
            }
            end = Some(offset + line.trim_end().len());
        }
        offset += line.len();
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
    Ok(match find(text)? {
        Some((begin, end)) => format!("{}{block}{}", &text[..begin], &text[end..]),
        None if text.trim().is_empty() => format!("{block}\n"),
        None => format!("{}\n\n{block}\n", text.trim_end()),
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

/// What rewriting the block did.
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
    let path = store.agents_path();
    fs::write(&path, after).map_err(|source| Error::Write { path, source })?;
    Ok(Outcome::Written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_lines() -> Vec<String> {
        vec![
            line("a-first", "the first topic"),
            line("b-second", "the second topic"),
        ]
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
        assert!(block.ends_with("`epistem new` creates one.\n<!-- epistem:end -->"));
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
            crate::budget::MAX_RECORDS,
            crate::budget::MAX_RECORD_BYTES,
            crate::budget::MAX_INDEX_LINE_CHARS,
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
}

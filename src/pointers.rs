//! The `dangling-pointer` check: a tracked file outside the store names `epistem/<id>.md`
//! and the store has no such record.
//!
//! A pointer is that name in a doc or a comment. The same text directly after a quote
//! mark, as the end of a longer path, or in a Markdown code block is data or an example,
//! and is not reported.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::git;
use crate::index::Fences;
use crate::layout::{AGENTS_FILE, STORE_DIR};
use crate::store::{self};

/// `epistem/<id>.md`, capturing the id.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"{STORE_DIR}/([a-z0-9]+(?:-[a-z0-9]+)*)\.md"))
        .expect("the name pattern is a valid regex")
});

/// Whether a name with the text `before` and `after` it on its line is a pointer.
fn is_pointer(before: &str, after: &str) -> bool {
    let data = match before.chars().next_back() {
        Some('"' | '\'') => true,
        // A longer path, unless it is a relative link such as `../epistem/<id>.md`.
        Some('/') => !before.ends_with("./"),
        Some(character) => character.is_alphanumeric() || matches!(character, '_' | '-' | '.'),
        None => false,
    };
    !data && !after.starts_with(char::is_alphanumeric)
}

/// The record ids that `line` points to.
pub(crate) fn pointed(line: &str) -> impl Iterator<Item = &str> {
    NAME.captures_iter(line).filter_map(|found| {
        let (name, id) = (found.get(0)?, found.get(1)?);
        is_pointer(&line[..name.start()], &line[name.end()..]).then_some(id.as_str())
    })
}

/// `line` with each pointer to the record `from` changed to name the record `to`, or
/// `None` when the line has none. What [`pointed`] does not take for a pointer stays.
pub(crate) fn repointed(line: &str, from: &str, to: &str) -> Option<String> {
    let mut rewritten = String::new();
    let mut copied = 0;
    for found in NAME.captures_iter(line) {
        let (Some(name), Some(id)) = (found.get(0), found.get(1)) else {
            continue;
        };
        if id.as_str() == from && is_pointer(&line[..name.start()], &line[name.end()..]) {
            rewritten.push_str(&line[copied..id.start()]);
            rewritten.push_str(to);
            copied = id.end();
        }
    }
    if copied == 0 {
        return None;
    }
    rewritten.push_str(&line[copied..]);
    Some(rewritten)
}

/// The numbers of the lines of the Markdown `text`, counted from 1, that are code.
fn code_lines(text: &str) -> BTreeSet<usize> {
    let mut fences = Fences::default();
    text.lines()
        .enumerate()
        .filter_map(|(index, line)| fences.is_code(line).then_some(index + 1))
        .collect()
}

/// A place where a file names a record as `epistem/<id>.md`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pointer {
    /// The file, relative to the repository root.
    pub(crate) path: String,
    /// The line in the file, counted from 1.
    pub(crate) line: usize,
    pub(crate) id: String,
}

/// Every pointer in the files that git tracks in the repository at `repo` outside the
/// store, `AGENTS.md`, and the paths in `skip`, by file and line. A `staged` run reads
/// the files from the index.
pub(crate) fn scan(repo: &Path, staged: bool, skip: &[String]) -> Result<Vec<Pointer>, Error> {
    let pattern = format!("{STORE_DIR}/[a-z0-9-]+\\.md");
    let mut excluded = vec![
        format!(":(exclude,top){STORE_DIR}/"),
        // The block in it names every record, and `index-block` checks the block.
        format!(":(exclude,top){AGENTS_FILE}"),
    ];
    excluded.extend(
        skip.iter()
            .map(|path| format!(":(exclude,top,literal){path}")),
    );
    let mut args = vec!["-n", "-I", "-z"];
    if staged {
        args.push("--cached");
    }
    args.extend(["-E", "-e", pattern.as_str(), "--", "."]);
    args.extend(excluded.iter().map(String::as_str));
    let stdout = git::grep(repo, &args)?;

    // Each entry is `<path> NUL <line number> NUL <line>`.
    let mut named: BTreeMap<&str, Vec<(usize, &str)>> = BTreeMap::new();
    for entry in stdout.lines() {
        let mut parts = entry.splitn(3, '\0');
        let (Some(path), Some(number), Some(line)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(number) = number.parse::<usize>() else {
            continue;
        };
        named
            .entry(path)
            .or_default()
            .extend(pointed(line).map(|id| (number, id)));
    }

    let mut pointers = Vec::new();
    for (path, mut names) in named {
        if !names.is_empty() && store::is_markdown(path) {
            let bytes = if staged {
                git::blob_at(repo, "", path)?
            } else {
                fs::read(repo.join(path)).ok()
            };
            let code = code_lines(&String::from_utf8_lossy(&bytes.unwrap_or_default()));
            names.retain(|(number, _)| !code.contains(number));
        }
        pointers.extend(names.into_iter().map(|(line, id)| Pointer {
            path: path.to_owned(),
            line,
            id: id.to_owned(),
        }));
    }
    Ok(pointers)
}

/// The pointers to records that are not among `ids`: one finding for each such record
/// that a file names, at the first line that names it. See [`scan`] for the files.
pub(crate) fn check(
    repo: &Path,
    staged: bool,
    ids: &BTreeSet<&str>,
    skip: &[String],
) -> Result<Vec<Finding>, Error> {
    let mut reported = BTreeSet::new();
    Ok(scan(repo, staged, skip)?
        .into_iter()
        .filter(|pointer| !ids.contains(pointer.id.as_str()))
        .filter(|pointer| reported.insert((pointer.path.clone(), pointer.id.clone())))
        .map(|Pointer { path, line, id }| {
            Finding::warning(
                Check::DanglingPointer,
                path,
                format!(
                    "line {line} names `{STORE_DIR}/{id}.md`, and the store has no such record: correct the name, or write the record"
                ),
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(line: &str) -> Vec<&str> {
        pointed(line).collect()
    }

    #[test]
    fn a_name_in_prose_a_comment_or_a_link_is_a_pointer() {
        assert_eq!(ids("// See epistem/retry-limit.md"), ["retry-limit"]);
        assert_eq!(ids("epistem/retry-limit.md says why."), ["retry-limit"]);
        assert_eq!(
            ids("the limit (`epistem/retry-limit.md`) and [why](../epistem/batch-size.md)."),
            ["retry-limit", "batch-size"]
        );
        assert_eq!(ids("[why](./epistem/retry-limit.md)"), ["retry-limit"]);
    }

    #[test]
    fn a_name_in_a_string_or_a_longer_path_is_data() {
        for line in [
            r#"repo.read("epistem/retry-limit.md")"#,
            "open('epistem/retry-limit.md')",
            "see docs/epistem/retry-limit.md",
            "https://example.com/epistem/retry-limit.md",
            "my-epistem/retry-limit.md",
            "epistem/retry-limit.mdx",
        ] {
            assert_eq!(ids(line), Vec::<&str>::new(), "{line}");
        }
    }

    #[test]
    fn a_name_that_is_not_a_record_id_is_left_alone() {
        for line in [
            "epistem/<id>.md and epistem/.artifacts/a.md",
            "epistem/Retry.md and epistem/-a.md",
        ] {
            assert_eq!(ids(line), Vec::<&str>::new(), "{line}");
        }
    }

    #[test]
    fn a_pointer_is_rewritten_and_data_is_not() {
        assert_eq!(
            repointed("See epistem/a.md and [why](../epistem/a.md).", "a", "b-c").as_deref(),
            Some("See epistem/b-c.md and [why](../epistem/b-c.md).")
        );
        // Another record, a string, and a longer path stay.
        assert_eq!(repointed("See epistem/a-b.md.", "a", "c"), None);
        assert_eq!(repointed(r#"read("epistem/a.md")"#, "a", "c"), None);
        assert_eq!(
            repointed("docs/epistem/a.md, then epistem/a.md", "a", "c").as_deref(),
            Some("docs/epistem/a.md, then epistem/c.md")
        );
    }

    #[test]
    fn the_lines_of_a_fenced_block_are_code() {
        let text = "Prose.\n\n```text\nepistem/a.md: error\n```\n\nMore prose.\n";
        assert_eq!(code_lines(text), BTreeSet::from([3, 4, 5]));
    }
}

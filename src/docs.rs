//! The `doc-size` check: line limits for the Markdown files of a repository outside its
//! store, and the `epistem:ignore` tag that exempts a file from them.
//!
//! A doc over its limit is an error when it has more lines than at the base commit, and
//! a warning when it does not. An error on every doc that was long already would get
//! them all tagged.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::budget::{MAX_DOC_LINES, MAX_EXEMPT_DOCS, MAX_EXEMPT_DOCS_ONE_IN, MAX_README_LINES};
use crate::error::Error;
use crate::finding::{Check, Finding};
use crate::git;
use crate::index::Fences;
use crate::layout::{AGENTS_FILE, STORE_DIR};

// Check names.
/// The name of the check, for the messages that spell it.
pub(crate) const DOC_SIZE: &str = Check::DocSize.name();

/// A file that an `epistem:ignore` tag exempts from a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Exempt {
    /// Relative to the repository root.
    pub(crate) path: String,
    pub(crate) check: Check,
    pub(crate) lines: usize,
    pub(crate) reason: String,
}

/// The findings about the docs, and the docs that a tag exempts.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    pub(crate) findings: Vec<Finding>,
    pub(crate) exempt: Vec<Exempt>,
}

/// Files that hold instructions for agents. They are loaded whole and have no limit here.
const AGENT_FILES: [&str; 2] = [AGENTS_FILE, "CLAUDE.md"];

/// Whether the limits apply to the Markdown file at `path`, which is relative to the
/// repository root: not to a file of the store, a file for agents, or a file under a
/// directory whose name starts with a dot.
fn is_doc(path: &str) -> bool {
    let mut dirs: Vec<&str> = path.split('/').collect();
    let name = dirs.pop().unwrap_or_default();
    !AGENT_FILES.contains(&name)
        && dirs.first() != Some(&STORE_DIR)
        && !dirs.iter().any(|dir| dir.starts_with('.'))
}

/// The Markdown files that git tracks, as a glob pattern.
const MARKDOWN: &str = "**/*.md";

/// The docs that git tracks in the repository at `root`, as paths relative to it. The
/// files at or under a path in `skip` are left out.
pub(crate) fn tracked(root: &Path, skip: &[String]) -> Result<Vec<String>, Error> {
    let mut paths: Vec<String> = git::tracked_matching(root, &[MARKDOWN], skip)?
        .into_iter()
        // A regular file with no merge to resolve. A symbolic link would count the
        // lines of the file it leads to a second time.
        .filter(|file| file.stage == 0 && file.utf8 && file.mode.starts_with("100"))
        .map(|file| file.path)
        .filter(|path| is_doc(path))
        .collect();
    paths.sort();
    Ok(paths)
}

/// The line limit of the doc at `path`, and what a message calls such a file.
fn limit(path: &str) -> (usize, &'static str) {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.eq_ignore_ascii_case("README.md") {
        (MAX_README_LINES, "a README")
    } else {
        (MAX_DOC_LINES, "a doc")
    }
}

/// The lines of a file, counting a last line that no newline ends.
fn line_count(bytes: &[u8]) -> usize {
    String::from_utf8_lossy(bytes).lines().count()
}

const TAG: &str = "epistem:ignore";
const TAG_FORM: &str = "<!-- epistem:ignore doc-size: <reason> -->";

/// What a line that is an `epistem:ignore` comment says: the reason for an exemption
/// from `doc-size`, or what is wrong with the tag. `None` for any other line.
fn tag(line: &str) -> Option<Result<&str, String>> {
    // Indented further, the line is code that shows a tag.
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let comment = line.trim().strip_circumfix("<!--", "-->")?;
    let rest = comment.trim().strip_prefix(TAG)?;
    // `epistem:ignored` is another word.
    if !rest.is_empty() && !rest.starts_with([' ', ':']) {
        return None;
    }
    let (check, reason) = rest
        .split_once(':')
        .map_or((rest, ""), |(check, reason)| (check, reason.trim()));
    let check = check.trim();
    Some(if check.is_empty() {
        Err(format!(
            "the `{TAG}` tag names no check: write it as `{TAG_FORM}`"
        ))
    } else if check != DOC_SIZE {
        Err(format!(
            "the `{TAG}` tag names `{check}`, and `{DOC_SIZE}` is the only check that a tag can exempt a file from"
        ))
    } else if reason.is_empty() {
        Err(format!(
            "the `{TAG} {DOC_SIZE}` tag gives no reason: write it as `{TAG_FORM}`"
        ))
    } else {
        Ok(reason)
    })
}

/// The reason of the first valid tag in `text`, and a message for each tag that is not
/// valid. A tag in a code block is an example.
fn tags(text: &str) -> (Option<&str>, Vec<String>) {
    let mut fences = Fences::default();
    let mut reason = None;
    let mut problems = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if fences.is_code(line) {
            continue;
        }
        match tag(line) {
            Some(Ok(found)) => reason = reason.or(Some(found)),
            Some(Err(problem)) => problems.push(format!("line {}: {problem}", index + 1)),
            None => {}
        }
    }
    (reason, problems)
}

/// What to do about a doc that is over its limit, in the order to try it.
const ADVICE: &str = "cut repetition, rationale, and history, and move findings to records. If it is one procedure or reference that has to be read whole, add the line `<!-- epistem:ignore doc-size: <reason> -->` to it. Do not split it into parts that are read in sequence";

/// Whether `exempt` docs out of `checked` are more than the tag is meant for.
fn too_many(exempt: usize, checked: usize) -> bool {
    exempt > MAX_EXEMPT_DOCS || (exempt > 1 && exempt * MAX_EXEMPT_DOCS_ONE_IN > checked)
}

/// How long a doc was at the base commit.
struct Before<'a> {
    lines: usize,
    rev: &'a str,
    /// The path it had there, when it was moved since.
    moved_from: Option<String>,
}

/// Checks the docs at `paths`. Each is read under `files`, which is the work tree, or a
/// copy of the index when `staged`, and compared with what the commit `base` of the
/// repository at `repo` has. A doc that was moved since `base` is compared with the file
/// it was there. `base` is `None` in a repository with no such commit, where every doc
/// is new.
pub(crate) fn check(
    files: &Path,
    repo: &Path,
    paths: &[String],
    base: Option<&str>,
    staged: bool,
) -> Result<Checked, Error> {
    let mut checked = Checked::default();
    let mut read = 0;
    // The new path of each moved doc and its old one. git is asked only when a doc over
    // its limit is not at `base` under its own path.
    let mut moved: Option<BTreeMap<String, String>> = None;
    for path in paths {
        // A tracked file that the work tree no longer has is not there to be long.
        let Ok(bytes) = fs::read(files.join(path)) else {
            continue;
        };
        read += 1;
        let lines = line_count(&bytes);
        let text = String::from_utf8_lossy(&bytes);
        let (reason, problems) = tags(&text);
        checked.findings.extend(
            problems
                .into_iter()
                .map(|problem| Finding::error(Check::IgnoreTag, path.as_str(), problem)),
        );
        if let Some(reason) = reason {
            checked.exempt.push(Exempt {
                path: path.clone(),
                check: Check::DocSize,
                lines,
                reason: reason.to_owned(),
            });
            continue;
        }
        let (limit, kind) = limit(path);
        if lines <= limit {
            continue;
        }
        let over = format!("over the limit of {limit} for {kind}");
        let mut before = None;
        if let Some(rev) = base {
            let mut moved_from = None;
            let mut bytes = git::blob_at(repo, rev, path)?;
            if bytes.is_none() {
                if moved.is_none() {
                    moved = Some(
                        git::renamed_since(repo, rev, &[MARKDOWN], staged)?
                            .into_iter()
                            .map(|(old, new)| (new, old))
                            .collect(),
                    );
                }
                moved_from = moved.as_ref().and_then(|moved| moved.get(path)).cloned();
                if let Some(old) = &moved_from {
                    bytes = git::blob_at(repo, rev, old)?;
                }
            }
            before = bytes.map(|bytes| Before {
                lines: line_count(&bytes),
                rev,
                moved_from,
            });
        }
        checked.findings.push(match before {
            Some(before) if lines > before.lines => {
                let was = before
                    .moved_from
                    .map_or_default(|old| format!(" as `{old}`"));
                Finding::error(
                    Check::DocSize,
                    path.as_str(),
                    format!(
                        "{lines} lines, {over}, up from {}{was} at {}: {ADVICE}",
                        before.lines, before.rev
                    ),
                )
            }
            Some(before) => {
                let was = before
                    .moved_from
                    .map_or_default(|old| format!(", where it was `{old}`"));
                Finding::warning(
                    Check::DocSize,
                    path.as_str(),
                    format!(
                        "{lines} lines, {over}. It did not grow since {}{was}, and adding to it is an error: {ADVICE}",
                        before.rev
                    ),
                )
            }
            None => Finding::error(
                Check::DocSize,
                path.as_str(),
                format!("a new file of {lines} lines, {over}: {ADVICE}"),
            ),
        });
    }
    let exempt = checked.exempt.len();
    if too_many(exempt, read) {
        checked.findings.push(Finding::warning(
            Check::IgnoreTag,
            ".",
            format!(
                "{exempt} of {read} docs carry an `{TAG} {DOC_SIZE}` tag, which is for a procedure or reference that has to be read whole: read each reason again, and take the tag off a doc that can be cut"
            ),
        ));
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_apply_to_docs_outside_the_store_and_dot_directories() {
        for doc in [
            "README.md",
            "documentation/design.md",
            "tools/README.md",
            "src/agents_block.md",
            "epistemology/notes.md",
            "docs/epistem/notes.md",
        ] {
            assert!(is_doc(doc), "{doc}");
        }
        for other in [
            "AGENTS.md",
            "CLAUDE.md",
            "services/api/AGENTS.md",
            "epistem/a-record.md",
            "epistem/sub/misplaced.md",
            ".github/pull_request_template.md",
            "docs/.drafts/plan.md",
        ] {
            assert!(!is_doc(other), "{other}");
        }
    }

    #[test]
    fn a_readme_in_any_directory_has_the_smaller_limit() {
        assert_eq!(limit("README.md"), (MAX_README_LINES, "a README"));
        assert_eq!(limit("tools/readme.md"), (MAX_README_LINES, "a README"));
        assert_eq!(limit("docs/README-old.md"), (MAX_DOC_LINES, "a doc"));
        assert_eq!(limit("docs/guide.md"), (MAX_DOC_LINES, "a doc"));
    }

    #[test]
    fn lines_are_counted_with_or_without_a_final_newline() {
        assert_eq!(line_count(b""), 0);
        assert_eq!(line_count(b"a\n"), 1);
        assert_eq!(line_count(b"a\nb"), 2);
        assert_eq!(line_count(b"a\r\nb\r\n"), 2);
        assert_eq!(line_count(b"\n\n"), 2);
    }

    #[test]
    fn a_tag_names_the_check_and_gives_a_reason() {
        assert_eq!(
            tag("<!-- epistem:ignore doc-size: one procedure, read whole -->"),
            Some(Ok("one procedure, read whole"))
        );
        assert_eq!(
            tag("   <!--epistem:ignore doc-size:a reason: with a colon-->  "),
            Some(Ok("a reason: with a colon"))
        );
        let no_reason = "the `epistem:ignore doc-size` tag gives no reason: write it as `<!-- epistem:ignore doc-size: <reason> -->`";
        for line in [
            "<!-- epistem:ignore doc-size -->",
            "<!-- epistem:ignore doc-size: -->",
            "<!-- epistem:ignore doc-size:    -->",
        ] {
            assert_eq!(tag(line), Some(Err(no_reason.to_owned())), "{line}");
        }
        assert_eq!(
            tag("<!-- epistem:ignore budget: the record is long -->"),
            Some(Err(
                "the `epistem:ignore` tag names `budget`, and `doc-size` is the only check that a tag can exempt a file from"
                    .to_owned()
            ))
        );
        for line in [
            "<!-- epistem:ignore -->",
            "<!-- epistem:ignore: a reason -->",
        ] {
            assert_eq!(
                tag(line),
                Some(Err(
                    "the `epistem:ignore` tag names no check: write it as `<!-- epistem:ignore doc-size: <reason> -->`"
                        .to_owned()
                )),
                "{line}"
            );
        }
        for other in [
            "<!-- epistem:begin -->",
            "<!-- epistem:ignored doc-size: x -->",
            "epistem:ignore doc-size: not a comment",
            "The tag is `<!-- epistem:ignore doc-size: <reason> -->` on a line of its own.",
            "    <!-- epistem:ignore doc-size: indented as code -->",
        ] {
            assert_eq!(tag(other), None, "{other}");
        }
    }

    #[test]
    fn a_tag_in_a_code_block_is_an_example() {
        let shown = "```markdown\n<!-- epistem:ignore doc-size: shown -->\n```\n";
        assert_eq!(tags(shown), (None, Vec::new()));
        let both = format!(
            "{shown}\n<!-- epistem:ignore doc-size: real -->\n<!-- epistem:ignore x: y -->\n"
        );
        let (reason, problems) = tags(&both);
        assert_eq!(reason, Some("real"));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("line 6: "), "{problems:?}");
    }

    #[test]
    fn one_exempt_doc_is_never_too_many_and_four_always_are() {
        assert!(!too_many(0, 0));
        assert!(!too_many(1, 1));
        assert!(!too_many(1, 2));
        assert!(too_many(2, 7));
        assert!(!too_many(2, 8));
        assert!(!too_many(3, 12));
        assert!(too_many(3, 11));
        assert!(too_many(4, 100));
    }
}

//! The name a file has on disk when a path names it in another letter case.
//!
//! The default file systems of macOS and Windows open `docs/notes.txt` when the file is
//! `docs/Notes.txt`. git and Linux do not, so a stem that cites the first name would pass
//! the check on one machine and fail it on another. The directory listing holds the real
//! name on every system, and that is what a cited path is compared with.

use std::fs;
use std::path::Path;

/// The entry among `names` that `wanted` names: itself when it is listed, and otherwise
/// an entry that differs from it only in letter case. With several of those, the first
/// in sorted order, so that the answer does not depend on the order of the listing.
fn entry_for<'a>(names: &'a [String], wanted: &str) -> Option<&'a str> {
    if let Some(exact) = names.iter().find(|name| *name == wanted) {
        return Some(exact);
    }
    let folded = wanted.to_lowercase();
    names
        .iter()
        .filter(|name| name.to_lowercase() == folded)
        .min()
        .map(String::as_str)
}

/// How the file at `path`, which is relative to `root` and separated by `/`, is spelled
/// on disk, when that differs from `path` in letter case. `None` when the path is spelled
/// as on disk, and when no file has the name in any letter case.
fn on_disk(root: &Path, path: &str) -> Option<String> {
    let mut dir = root.to_path_buf();
    let mut real = Vec::new();
    for wanted in path.split('/') {
        let names: Vec<String> = fs::read_dir(&dir)
            .ok()?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        let name = entry_for(&names, wanted)?;
        dir.push(name);
        real.push(name.to_owned());
    }
    let real = real.join("/");
    (real != path).then_some(real)
}

/// Why a stem must not cite `path`, which is relative to the repository at `root`, when
/// the file's name differs from it in letter case. `None` for a path that is spelled as
/// the file is, and for one that names no file.
pub(crate) fn misspelled(root: &Path, path: &str) -> Option<String> {
    let real = on_disk(root, path)?;
    Some(format!(
        "`{path}` is spelled `{real}` in the repository: cite it under that name"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(listed: &[&str]) -> Vec<String> {
        listed.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn an_entry_is_found_by_its_own_name_before_any_other_letter_case() {
        let listed = names(&["README.md", "Notes.txt", "notes.txt", "src"]);
        assert_eq!(entry_for(&listed, "notes.txt"), Some("notes.txt"));
        assert_eq!(entry_for(&listed, "Notes.txt"), Some("Notes.txt"));
        // Neither spelling is listed: the first in sorted order, whatever the listing's.
        assert_eq!(entry_for(&listed, "NOTES.TXT"), Some("Notes.txt"));
        assert_eq!(entry_for(&listed, "readme.md"), Some("README.md"));
        assert_eq!(entry_for(&listed, "notes"), None);
        // Letters outside ASCII fold as well.
        assert_eq!(
            entry_for(&names(&["\u{c9}t\u{e9}.md"]), "\u{e9}t\u{e9}.md"),
            Some("\u{c9}t\u{e9}.md")
        );
    }

    #[test]
    fn a_path_in_another_letter_case_gets_the_names_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("Docs/deep")).unwrap();
        fs::write(temp.path().join("Docs/deep/Notes.txt"), "a fact\n").unwrap();

        let root = temp.path();
        assert_eq!(on_disk(root, "Docs/deep/Notes.txt"), None);
        assert_eq!(
            on_disk(root, "docs/deep/notes.txt"),
            Some("Docs/deep/Notes.txt".to_owned())
        );
        assert_eq!(on_disk(root, "docs/deep/absent.txt"), None);
        assert_eq!(on_disk(root, "docs/../Docs/deep/Notes.txt"), None);
        assert_eq!(
            misspelled(root, "Docs/DEEP/Notes.txt").unwrap(),
            "`Docs/DEEP/Notes.txt` is spelled `Docs/deep/Notes.txt` in the repository: cite it under that name"
        );
        assert_eq!(misspelled(root, "Docs/deep/Notes.txt"), None);
    }
}

//! `epistem/config.toml`: the settings a repository commits for its store. The file is
//! optional, and a setting it does not give keeps its default.

use std::fs;
use std::io;

use crate::budget::DEFAULT_MAX_INDEX_LINES;
use crate::error::Error;
use crate::layout::STORE_DIR;
use crate::store::Store;

/// The config file's name in the store directory.
pub(crate) const CONFIG_FILE: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Config {
    /// Lines of the epistem block in `AGENTS.md` past which `epistem check` warns.
    pub(crate) max_index_lines: usize,
    /// Files and directories, relative to the repository root, that `dangling-pointer`
    /// does not search: the ones that hold names of records as data, such as test
    /// fixtures.
    pub(crate) pointer_skip: Vec<String>,
    /// Files and directories, relative to the repository root, that `doc-size` leaves
    /// out: Markdown that the repository holds and does not write, such as a vendored
    /// library's.
    pub(crate) doc_skip: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_index_lines: DEFAULT_MAX_INDEX_LINES,
            pointer_skip: Vec::new(),
            doc_skip: Vec::new(),
        }
    }
}

/// The config of `store`: its `config.toml`, or the defaults when there is none.
///
/// # Errors
///
/// Fails when the file cannot be read, is not valid TOML, or has a key or value that is
/// not a setting, so that a misspelled setting does not leave the default in force.
pub(crate) fn load(store: &Store) -> Result<Config, Error> {
    let path = store.dir().join(CONFIG_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text).map_err(Error::Invalid),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(source) => Err(Error::Read { path, source }),
    }
}

/// The config that `text` gives. The message of an error names the file.
fn parse(text: &str) -> Result<Config, String> {
    let file = format!("{STORE_DIR}/{CONFIG_FILE}");
    let table: toml::Table = text
        .parse()
        .map_err(|err: toml::de::Error| format!("{file}: not valid TOML: {}", err.message()))?;
    let mut config = Config::default();
    for (name, value) in &table {
        let toml::Value::Table(settings) = value else {
            return Err(format!(
                "{file}: `{name}` must be a table such as `[budget]`"
            ));
        };
        if !matches!(name.as_str(), "budget" | "pointers" | "docs") {
            return Err(format!("{file}: unknown table `{name}`"));
        }
        for (key, value) in settings {
            match (name.as_str(), key.as_str()) {
                ("budget", "index_lines") => {
                    config.max_index_lines = match value {
                        toml::Value::Integer(lines) if *lines >= 1 => usize::try_from(*lines)
                            .map_err(|_| format!("{file}: `budget.index_lines` is too large"))?,
                        _ => {
                            return Err(format!(
                                "{file}: `budget.index_lines` must be a whole number of at least 1"
                            ));
                        }
                    };
                }
                ("pointers" | "docs", "skip") => {
                    let skip = paths(value).ok_or_else(|| {
                        format!(
                            "{file}: `{name}.skip` must be a list of paths relative to the repository root, such as [\"{}\"]",
                            if name == "docs" { "vendor/" } else { "tests/" }
                        )
                    })?;
                    if name == "docs" {
                        config.doc_skip = skip;
                    } else {
                        config.pointer_skip = skip;
                    }
                }
                _ => return Err(format!("{file}: unknown key `{name}.{key}`")),
            }
        }
    }
    Ok(config)
}

/// The paths in `value`: an array of strings, none of them empty, absolute, or leading
/// out of the repository.
fn paths(value: &toml::Value) -> Option<Vec<String>> {
    let toml::Value::Array(entries) = value else {
        return None;
    };
    entries
        .iter()
        .map(|entry| match entry {
            toml::Value::String(path)
                if !path.trim().is_empty()
                    && !path.starts_with('/')
                    && path.split('/').all(|part| part != "..") =>
            {
                Some(path.clone())
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_config_keeps_the_defaults() {
        assert_eq!(parse(""), Ok(Config::default()));
        assert_eq!(parse("[budget]\n"), Ok(Config::default()));
        assert_eq!(Config::default().max_index_lines, 250);
    }

    #[test]
    fn index_lines_replaces_the_limit_of_the_block() {
        assert_eq!(
            parse("[budget]\nindex_lines = 400\n"),
            Ok(Config {
                max_index_lines: 400,
                ..Config::default()
            })
        );
    }

    #[test]
    fn skip_lists_the_paths_that_are_not_searched_for_pointers() {
        assert_eq!(
            parse("[pointers]\nskip = [\"tests/\", \"src/fixtures.rs\"]\n"),
            Ok(Config {
                pointer_skip: vec!["tests/".to_owned(), "src/fixtures.rs".to_owned()],
                ..Config::default()
            })
        );
        assert_eq!(parse("[pointers]\n"), Ok(Config::default()));
        let message = "epistem/config.toml: `pointers.skip` must be a list of paths relative to the repository root, such as [\"tests/\"]";
        for value in [
            "\"tests/\"",
            "[1]",
            "[\"\"]",
            "[\"/tmp\"]",
            "[\"../other\"]",
        ] {
            assert_eq!(
                parse(&format!("[pointers]\nskip = {value}\n")).unwrap_err(),
                message,
                "{value}"
            );
        }
        assert_eq!(
            parse("[pointers]\nignore = []\n").unwrap_err(),
            "epistem/config.toml: unknown key `pointers.ignore`"
        );
    }

    #[test]
    fn skip_lists_the_paths_that_have_no_line_limit() {
        assert_eq!(
            parse("[docs]\nskip = [\"vendor/\", \"CHANGELOG.md\"]\n"),
            Ok(Config {
                doc_skip: vec!["vendor/".to_owned(), "CHANGELOG.md".to_owned()],
                ..Config::default()
            })
        );
        assert_eq!(
            parse("[docs]\nskip = [\"/vendor\"]\n").unwrap_err(),
            "epistem/config.toml: `docs.skip` must be a list of paths relative to the repository root, such as [\"vendor/\"]"
        );
        assert_eq!(
            parse("[docs]\nlines = 300\n").unwrap_err(),
            "epistem/config.toml: unknown key `docs.lines`"
        );
    }

    #[test]
    fn a_setting_that_is_not_one_is_an_error() {
        let fails = |text: &str| parse(text).unwrap_err();
        assert_eq!(
            fails("[budget]\nrecords = 40\n"),
            "epistem/config.toml: unknown key `budget.records`"
        );
        assert_eq!(
            fails("[other]\n"),
            "epistem/config.toml: unknown table `other`"
        );
        assert_eq!(
            fails("budget = 3\n"),
            "epistem/config.toml: `budget` must be a table such as `[budget]`"
        );
        for value in ["0", "-5", "2.5", "\"250\""] {
            assert_eq!(
                fails(&format!("[budget]\nindex_lines = {value}\n")),
                "epistem/config.toml: `budget.index_lines` must be a whole number of at least 1",
                "{value}"
            );
        }
        assert!(fails("[budget").starts_with("epistem/config.toml: not valid TOML: "));
    }
}

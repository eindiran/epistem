//! `epistem/config.toml`: the settings a repository commits for its store. The file is
//! optional, and a setting it does not give keeps its default.

use std::fs;
use std::io;

use crate::budget::DEFAULT_MAX_INDEX_LINES;
use crate::error::Error;
use crate::store::{STORE_DIR, Store};

/// The config file's name in the store directory.
pub(crate) const CONFIG_FILE: &str = "config.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Config {
    /// Lines of the epistem block in `AGENTS.md` past which `epistem check` warns.
    pub(crate) max_index_lines: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_index_lines: DEFAULT_MAX_INDEX_LINES,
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
        if name != "budget" {
            return Err(format!("{file}: unknown table `{name}`"));
        }
        for (key, value) in settings {
            if key != "index_lines" {
                return Err(format!("{file}: unknown key `{name}.{key}`"));
            }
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
    }
    Ok(config)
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
                max_index_lines: 400
            })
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

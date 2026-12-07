//! Finds text in a record that looks like a credential.
//!
//! The scan matches only token formats that are distinctive, plus private key blocks and
//! passwords inside URLs. It has no pattern for a generic `password = ...` assignment: a
//! `source` stem quotes code verbatim, a quote of configuration code would match, and a
//! finding is an error with no way to suppress it. For the same reason a URL whose
//! password part is a placeholder is not reported.

use std::sync::LazyLock;

use regex::Regex;

const PATTERNS: [(&str, &str); 8] = [
    // PGP ends the line with ` BLOCK`.
    (
        "private key",
        r"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----",
    ),
    ("AWS access key id", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    ("GitHub token", r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
    (
        "GitHub fine-grained token",
        r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
    ),
    ("Slack token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
    // A key has a run of 20 or more characters with no hyphen, after any number of
    // parts that end in one (`sk-proj-`, `sk-ant-api03-`). A file name or a slug that
    // starts with `sk-` is made of shorter words.
    (
        "API key with an sk- prefix",
        r"\bsk-(?:[A-Za-z0-9_]+-)*[A-Za-z0-9_]{20,}",
    ),
    ("Google API key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
    (
        "JSON Web Token",
        r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    ),
];

const URL_PASSWORD: &str = "password in a URL";

/// `scheme://user:password@`, capturing the password part.
static URL_WITH_PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s/:@]+:([^\s/:@]+)@")
        .expect("URL pattern is a valid regex")
});

/// A password part that stands for a value and is not one: uppercase letters and
/// underscores (`PASSWORD`, `DB_PASSWORD`), text in angle brackets (`<password>`), a
/// shell variable (`$NAME`, `${...}`), a field of a format string (`{password}`, `{}`,
/// `{{password}}`, `#{password}`, `%s`, `%(password)s`), or only `x` or only `*`
/// (`xxxx`, `****`). Code that builds a URL is quoted with such a field in it.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:_*[A-Z][A-Z_]*|<[^<>]+>|\$\{[^{}]+\}|\$[A-Za-z_][A-Za-z0-9_]*",
        r"|#?\{[^{}]*\}|\{\{[^{}]+\}\}|%(?:\([^()]+\))?[a-z]",
        r"|[xX]+|\*+)$"
    ))
    .expect("placeholder pattern is a valid regex")
});

/// Whether `line` has a URL with a password that is not a placeholder. Only the password
/// part decides: a placeholder user name next to a real password is still a secret.
fn has_url_password(line: &str) -> bool {
    URL_WITH_PASSWORD
        .captures_iter(line)
        .any(|captures| !PLACEHOLDER.is_match(&captures[1]))
}

static COMPILED: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    PATTERNS
        .iter()
        .map(|(kind, pattern)| {
            (
                *kind,
                Regex::new(pattern).expect("secret pattern is a valid regex"),
            )
        })
        .collect()
});

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    /// The line it is on, counted from 1.
    pub(crate) line: usize,
    pub(crate) kind: &'static str,
}

/// Scans `text` line by line. Reports at most one hit per kind on a line, and never the
/// matched text.
pub(crate) fn scan(text: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for (kind, regex) in COMPILED.iter() {
            if regex.is_match(line) {
                hits.push(Hit {
                    line: index + 1,
                    kind,
                });
            }
        }
        if has_url_password(line) {
            hits.push(Hit {
                line: index + 1,
                kind: URL_PASSWORD,
            });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<&'static str> {
        scan(text).into_iter().map(|hit| hit.kind).collect()
    }

    // The samples are assembled at run time so that this file holds no string a secret
    // scanner would flag.
    fn sample(prefix: &str, filler: char, length: usize) -> String {
        format!("{prefix}{}", filler.to_string().repeat(length))
    }

    #[test]
    fn finds_each_kind_of_secret() {
        let dashes = "-".repeat(5);
        let cases = [
            (
                "private key",
                format!("{dashes}BEGIN OPENSSH PRIVATE KEY{dashes}"),
            ),
            ("private key", format!("{dashes}BEGIN PRIVATE KEY{dashes}")),
            (
                "private key",
                format!("{dashes}BEGIN PGP PRIVATE KEY BLOCK{dashes}"),
            ),
            ("AWS access key id", sample("AKIA", 'Q', 16)),
            ("GitHub token", sample("ghp_", 'a', 36)),
            ("GitHub fine-grained token", sample("github_pat_", 'a', 30)),
            ("Slack token", sample("xoxb-", '1', 24)),
            ("API key with an sk- prefix", sample("sk-", 'a', 40)),
            ("API key with an sk- prefix", sample("sk-proj-", 'a', 20)),
            (
                "API key with an sk- prefix",
                sample("sk-ant-api03-", 'a', 20) + &sample("-", 'b', 60),
            ),
            ("Google API key", sample("AIza", 'a', 35)),
            (
                "JSON Web Token",
                format!(
                    "{}.{}.{}",
                    sample("eyJ", 'a', 20),
                    sample("eyJ", 'b', 20),
                    "c".repeat(20)
                ),
            ),
            (
                "password in a URL",
                "postgres://app:hunter2@db.example/app".to_owned(),
            ),
        ];
        for (kind, secret) in cases {
            assert_eq!(kinds(&format!("quote = \"{secret}\"")), [kind], "{kind}");
        }
    }

    #[test]
    fn a_placeholder_password_in_a_url_is_not_a_secret() {
        let url = |user: &str, password: &str| {
            format!("quote = \"postgres://{user}:{password}@HOST:5432/db\"")
        };
        let placeholders = [
            "PASSWORD",
            "DB_PASSWORD",
            "<password>",
            "${DB_PASSWORD}",
            "$DB_PASSWORD",
            "$db_password",
            "xxxx",
            "XXXXXX",
            "****",
            "{password}",
            "{}",
            "{{password}}",
            "#{password}",
            "%s",
            "%(password)s",
        ];
        for password in placeholders {
            assert_eq!(
                kinds(&url("USER", password)),
                Vec::<&str>::new(),
                "{password}"
            );
            assert_eq!(
                kinds(&url("app", password)),
                Vec::<&str>::new(),
                "{password}"
            );
        }
        // A value that could be a real password is reported, whatever the user part is.
        let real = [
            "hunter2",
            "Passw0rd",
            "PASSWORD1",
            "password",
            "x9x",
            "secret*",
            "$",
            "$1abc",
            "<open",
            "${open",
            "_",
            "{open",
            "%",
            "100%s",
            "a{b}",
        ];
        for password in real {
            assert_eq!(
                kinds(&url("USER", password)),
                ["password in a URL"],
                "{password}"
            );
        }
    }

    #[test]
    fn one_real_password_on_a_line_with_a_placeholder_is_reported() {
        let line = "see postgres://USER:PASSWORD@HOST/db and postgres://app:hunter2@db.example/app";
        assert_eq!(kinds(line), ["password in a URL"]);
    }

    #[test]
    fn reports_the_line_and_not_the_text() {
        let text = format!("first\nsecond {}\n", sample("ghp_", 'a', 36));
        assert_eq!(
            scan(&text),
            [Hit {
                line: 2,
                kind: "GitHub token"
            }]
        );
    }

    #[test]
    fn leaves_record_content_that_is_not_a_secret() {
        let digest = "72ace137e39018f25a67e0290da3ec8f2319a75b1aea7cb9812c1128e0591942";
        let harmless = [
            format!("key = \"SHA256E-s48213--{digest}.ppk2\""),
            format!("sha256 = \"{digest}\""),
            "url = \"https://example.com/issues/12?user=a@b.example\"".to_owned(),
            "quote = \"API_KEY = os.environ['PAYLANE_KEY']\"".to_owned(),
            "run = \"ssh -i ~/.ssh/id_ed25519 host uptime\"".to_owned(),
            "The task-skipping flag is --sk-ip, and AKIA is a key id prefix.".to_owned(),
            // Words joined by hyphens after `sk-`, as in the name of a datasheet.
            "artifact = \".artifacts/ram/sk-hynix-h5an8g8ncjr-vkc.pdf\"".to_owned(),
            "quote = 'url = f\"postgres://{user}:{password}@{host}/db\"'".to_owned(),
            "quote = 'DSN = \"postgres://%s:%s@%s/db\" % parts'".to_owned(),
        ];
        for line in harmless {
            assert_eq!(kinds(&line), Vec::<&str>::new(), "{line}");
        }
    }
}

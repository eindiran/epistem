//! Finds text in a record that looks like a credential.
//!
//! The scan is built in and matches only token formats that are distinctive, plus
//! private key blocks and passwords inside URLs. It has no pattern for a generic
//! `password = ...` assignment: a `source` stem quotes code verbatim, a quote of
//! configuration code would match, and a finding is an error with no way to suppress it.

use std::sync::LazyLock;

use regex::Regex;

const PATTERNS: [(&str, &str); 9] = [
    ("private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    ("AWS access key id", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    ("GitHub token", r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
    (
        "GitHub fine-grained token",
        r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
    ),
    ("Slack token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
    ("API key with an sk- prefix", r"\bsk-[A-Za-z0-9_-]{20,}"),
    ("Google API key", r"\bAIza[0-9A-Za-z_-]{35}\b"),
    (
        "JSON Web Token",
        r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    ),
    (
        "password in a URL",
        r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s/:@]+:[^\s/:@]+@",
    ),
];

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

/// Something that looks like a secret.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    /// The line it is on, counted from 1.
    pub(crate) line: usize,
    /// What kind of secret it looks like.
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
            ("AWS access key id", sample("AKIA", 'Q', 16)),
            ("GitHub token", sample("ghp_", 'a', 36)),
            ("GitHub fine-grained token", sample("github_pat_", 'a', 30)),
            ("Slack token", sample("xoxb-", '1', 24)),
            ("API key with an sk- prefix", sample("sk-", 'a', 40)),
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
        ];
        for line in harmless {
            assert_eq!(kinds(&line), Vec::<&str>::new(), "{line}");
        }
    }
}

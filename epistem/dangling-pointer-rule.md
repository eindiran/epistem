+++
id = "dangling-pointer-rule"
topic = "why dangling-pointer skips quoted names, longer paths, and code blocks"
confidence = "medium"
assessed = "2026-12-21"
judged = "5edd4c120879cfdb"
recheck = "Take the skip list out of epistem/config.toml and run epistem check: each dangling-pointer warning that is left is a name the rules do not cover."

[[stem]]
provenance = "measurement"
instrument = "git grep for names of the form epistem/<id>.md in this repository at commit 8a03c77, outside the store and AGENTS.md"
method = "counted the names with no record file, then the warnings of the check with no skip list"
value = "213 names: 162 in tests/cli.rs, 50 in src, 1 in documentation/checks.md. 21 warnings: 17 in tests/cli.rs, 2 in src/index.rs, 1 in src/error.rs, 1 in src/report.rs"
uncertainty = "none: exact counts"
samples = 1
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "measurement"
instrument = "epistem check with the dangling-pointer check"
method = "run on two repositories converted with the epistemizer skill, whose tracked files hold 61 and 29 names"
value = "0 warnings in each"
uncertainty = "none: exact counts"
samples = 2
by = "agent"
observed = "2026-11-16"

[[stem]]
provenance = "source"
path = "src/pointers.rs"
quote = '''
        Some('/') => !before.ends_with("./"),
        Some(character) => character.is_alphanumeric() || matches!(character, '_' | '-' | '.'),
        None => false,
    };
    !data && !after.starts_with(char::is_alphanumeric)
'''
+++

The dangling-pointer check does not report a name of the form epistem/<id>.md that comes
directly after a quote mark, ends a longer path, or is in a Markdown code block, and
epistem/config.toml can list paths that are not searched. Before the rules, this
repository had 213 such names for records that do not exist: fixtures in its tests, and
one example in a code block. With the rules 21 were reported, in strings where the name
does not follow the quote mark, and the four files that held them went on the skip list.
The list has since taken the files of later fixtures. Two converted repositories, with
61 and 29 names in their tracked files, got no warning.

Medium: counted on this repository at commit 8a03c77 and on two repositories converted
with the epistemizer skill. A repository in another language, or one that keeps pointers
in string literals, has not been tried.

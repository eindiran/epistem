//! Edits to the front matter of a record file that leave the rest of the file as the
//! writer typed it.
//!
//! A value is replaced at the byte span the TOML parser reports for it, and a new field
//! or stem is inserted as new lines. Nothing else is rewritten, so comments, the order of
//! fields, and the writer's choice of string syntax stay. A layout these edits do not
//! handle, such as stems written as inline tables, can give a wrong result, so
//! [`Change::apply`] parses what it produced and refuses to return anything that does not
//! hold what the caller meant to write.

use std::fmt::Write as _;
use std::ops::Range;

use toml::de::{DeTable, DeValue};

use crate::record::{self, FENCE, Parsed, Record};

/// Which table of the front matter a field is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Table {
    /// The record's own fields
    Record,
    /// The stem with this number, counted from 1
    Stem(usize),
}

/// A TOML basic string on one line that holds `text`, with an escape for every character
/// that cannot stand in one as it is.
fn basic(text: &str) -> String {
    let mut source = String::with_capacity(text.len() + 2);
    source.push('"');
    for character in text.chars() {
        match character {
            '"' => source.push_str("\\\""),
            '\\' => source.push_str("\\\\"),
            '\n' => source.push_str("\\n"),
            '\r' => source.push_str("\\r"),
            '\t' => source.push_str("\\t"),
            control if control.is_control() => {
                // Writing to a String cannot fail.
                let _ = write!(source, "\\u{:04X}", u32::from(control));
            }
            other => source.push(other),
        }
    }
    source.push('"');
    source
}

/// TOML source text for the string `text`, in the form that is easiest to read back.
///
/// Text with a quote or a backslash goes in a literal string, where neither needs an
/// escape, and text of several lines goes in a multi-line literal string. A literal string
/// cannot hold everything: an apostrophe on one line, `'''` or a final apostrophe over
/// several, and control characters need a basic string with escapes.
///
/// Text of several lines is written on one line, with `\n` escapes, in two cases. With
/// `one_line`, which a file with Windows line endings asks for, since the lines of a
/// multi-line string would end the other way. And when a line of the text is the front
/// matter fence, which would end the front matter where it stands.
fn render(text: &str, one_line: bool) -> String {
    let printable = |character: char| !character.is_control() || character == '\t';
    if !text.contains('\n') {
        let needs_escapes = text.contains('"') || text.contains('\\');
        if needs_escapes && !text.contains('\'') && text.chars().all(printable) {
            return format!("'{text}'");
        }
        return basic(text);
    }
    let fits = text
        .chars()
        .all(|character| printable(character) || character == '\n');
    let has_fence = text.lines().any(|line| line.trim_end() == FENCE);
    if fits && !one_line && !has_fence && !text.contains("'''") && !text.ends_with('\'') {
        // A newline directly after the opening quotes is not part of the string.
        format!("'''\n{text}'''")
    } else {
        basic(text)
    }
}

/// TOML source text for the string `text` in a file with Unix line endings. See
/// [`render`].
pub(crate) fn string(text: &str) -> String {
    render(text, false)
}

/// A value to write into a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Written {
    /// A string, written in the form that suits the text and the file.
    Text(String),
    /// TOML source text that is written as it is, such as an integer.
    Bare(String),
}

impl Written {
    fn source(&self, one_line: bool) -> String {
        match self {
            Self::Text(text) => render(text, one_line),
            Self::Bare(source) => source.clone(),
        }
    }
}

/// The line ending of a file: Windows when it has one, Unix otherwise.
pub(crate) fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The fields of `table` in a parsed front matter.
fn fields<'a, 'i>(root: &'a DeTable<'i>, table: Table) -> Result<&'a DeTable<'i>, String> {
    let Table::Stem(number) = table else {
        return Ok(root);
    };
    let stems = root
        .iter()
        .find(|(key, _)| key.get_ref() == "stem")
        .map(|(_, value)| value.get_ref());
    let stem = match stems {
        Some(DeValue::Array(stems)) => number
            .checked_sub(1)
            .and_then(|index| stems.get(index))
            .map(toml::Spanned::get_ref),
        _ => None,
    };
    match stem {
        Some(DeValue::Table(fields)) => Ok(fields),
        _ => Err(format!("the record has no stem {number}")),
    }
}

/// Where the line that holds byte `position` ends, after its newline.
fn line_end(text: &str, position: usize) -> usize {
    text[position..]
        .find('\n')
        .map_or(text.len(), |offset| position + offset + 1)
}

/// The front matter of `text` and its byte range.
fn front_matter(text: &str) -> Result<(Range<usize>, &str), String> {
    let range = record::front_matter(text)?;
    Ok((range.clone(), &text[range]))
}

/// `text` with the field `name` of `table` set to `value`, which is TOML source text.
///
/// An existing value is replaced where it stands. A new field gets a line of its own: in
/// a stem after the stem's last field, and in the record after the field `after` when the
/// record has it, and otherwise first.
fn set(
    text: &str,
    table: Table,
    name: &str,
    value: &Written,
    after: Option<&str>,
) -> Result<String, String> {
    let eol = line_ending(text);
    let value = value.source(eol != "\n");
    let (range, front) = front_matter(text)?;
    let root = DeTable::parse(front).map_err(|err| err.message().to_owned())?;
    let fields = fields(root.get_ref(), table)?;
    let span_of = |wanted: &str| {
        fields
            .iter()
            .find(|(key, _)| key.get_ref() == wanted)
            .map(|(_, value)| value.span())
    };
    if let Some(span) = span_of(name) {
        let start = range.start + span.start;
        let end = range.start + span.end;
        return Ok(format!("{}{value}{}", &text[..start], &text[end..]));
    }
    let position = match table {
        Table::Stem(number) => {
            let last = fields
                .iter()
                .map(|(_, value)| value.span().end)
                .max()
                .ok_or_else(|| format!("stem {number} has no fields"))?;
            line_end(text, range.start + last)
        }
        Table::Record => match after.and_then(span_of) {
            Some(span) => line_end(text, range.start + span.end),
            None => range.start,
        },
    };
    Ok(format!(
        "{}{name} = {value}{eol}{}",
        &text[..position],
        &text[position..]
    ))
}

/// `text` with a stem appended to the front matter. `fields` are the stem's field names
/// and values, in the order to write them.
fn append_stem(text: &str, fields: &[(String, Written)]) -> Result<String, String> {
    let eol = line_ending(text);
    let (range, front) = front_matter(text)?;
    let gap = if front.is_empty() || front.ends_with(&format!("{eol}{eol}")) {
        ""
    } else {
        eol
    };
    let lines: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name} = {}{eol}", value.source(eol != "\n")))
        .collect();
    Ok(format!(
        "{}{gap}[[stem]]{eol}{}{}",
        &text[..range.end],
        lines.concat(),
        &text[range.end..]
    ))
}

/// One edit to a record file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// Set a field. `after` names the record field that a new record field is written
    /// below.
    Set {
        table: Table,
        name: String,
        value: Written,
        after: Option<&'static str>,
    },
    /// Append a stem with these fields, in this order.
    AppendStem(Vec<(String, Written)>),
}

impl Change {
    /// Sets the stem field `name` of stem `number` to the string `text`.
    pub(crate) fn stem_text(number: usize, name: &str, text: &str) -> Self {
        Self::Set {
            table: Table::Stem(number),
            name: name.to_owned(),
            value: Written::Text(text.to_owned()),
            after: None,
        }
    }

    /// Sets the record field `name` to the string `text`, below the field `after` when
    /// the record does not have `name` yet.
    pub(crate) fn record_text(name: &str, text: &str, after: &'static str) -> Self {
        Self::Set {
            table: Table::Record,
            name: name.to_owned(),
            value: Written::Text(text.to_owned()),
            after: Some(after),
        }
    }

    fn apply(&self, text: &str) -> Result<String, String> {
        match self {
            Self::Set {
                table,
                name,
                value,
                after,
            } => set(text, *table, name, value, *after),
            Self::AppendStem(fields) => append_stem(text, fields),
        }
    }
}

/// Applies `changes` to the record file `text` in order and parses the result.
///
/// `holds` says whether the edited record is what the caller meant to write. The edits
/// work on the text, and a front matter laid out in a way they do not handle would
/// otherwise be saved wrong.
///
/// Fails with a message when the file cannot be edited this way.
pub(crate) fn apply(
    text: &str,
    file_id: &str,
    changes: &[Change],
    holds: impl FnOnce(&Record) -> bool,
) -> Result<(String, Parsed), String> {
    let mut edited = text.to_owned();
    for change in changes {
        edited = change.apply(&edited)?;
    }
    let by_hand =
        "the front matter is laid out in a way this command cannot edit: change the file by hand";
    let parsed = record::parse(&edited, file_id).map_err(|_| by_hand.to_owned())?;
    if holds(&parsed.record) {
        Ok((edited, parsed))
    } else {
        Err(by_hand.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = "+++\n\
        id = \"r\"\n\
        topic = \"t\"  # what it is about\n\
        confidence = \"low\"\n\
        recheck = \"c\"\n\
        \n\
        [[stem]]\n\
        provenance = \"command\"\n\
        run = \"make limits\"\n\
        output = '''\n\
        batch: 50\n\
        window: 10\n\
        '''\n\
        observed = 2026-11-01  # a bare date\n\
        expires = \"2026-12-01\"\n\
        \n\
        [[stem]]\n\
        provenance = \"record\"\n\
        id = \"other\"\n\
        +++\n\
        \n\
        A claim with id = \"r\" in its body.\n";

    fn text(value: &str) -> Written {
        Written::Text(value.to_owned())
    }

    fn read_back(source: &str) -> String {
        let table: toml::Table = format!("v = {source}").parse().unwrap();
        table["v"].as_str().unwrap().to_owned()
    }

    #[test]
    fn strings_read_back_as_what_was_written() {
        let texts = [
            "plain",
            "",
            r#"ORDER_ID = re.compile(r"^ord-(\d{6})\s*\"?$")"#,
            r#"both ' and " and \ in one line"#,
            "tab\there",
            "bell\u{7}here",
            "two\nlines\n",
            "no final newline\nhere",
            "\nstarts with a newline\n",
            "quotes \" and \\ over\nseveral lines\n",
            "three ''' apostrophes\ninside\n",
            "ends with an apostrophe\n'",
            "escape \u{1b}[0m\nsequence\n",
            "windows\r\nline ends\r\n",
        ];
        for text in texts {
            assert_eq!(read_back(&string(text)), text, "{}", string(text));
        }
    }

    #[test]
    fn text_that_would_need_escapes_is_written_literally() {
        assert_eq!(string("plain"), "\"plain\"");
        assert_eq!(string(r#"a "quoted" \d"#), r#"'a "quoted" \d'"#);
        assert_eq!(string("two\nlines\n"), "'''\ntwo\nlines\n'''");
    }

    #[test]
    fn text_with_a_fence_line_is_written_on_one_line() {
        // As a multi-line string, the second line would end the front matter.
        assert_eq!(string("a\n+++\nb\n"), "\"a\\n+++\\nb\\n\"");
        assert_eq!(string("a\n+++  \nb\n"), "\"a\\n+++  \\nb\\n\"");
        // A line that only holds a fence further in is not one.
        assert_eq!(string("a\n +++\nb\n"), "'''\na\n +++\nb\n'''");
        assert_eq!(string("a\n++++\nb\n"), "'''\na\n++++\nb\n'''");
        assert_eq!(read_back(&string("a\n+++\nb\n")), "a\n+++\nb\n");
    }

    #[test]
    fn edits_follow_the_line_ending_of_the_file() {
        let windows = RECORD.replace('\n', "\r\n");
        assert_eq!(line_ending(&windows), "\r\n");
        assert_eq!(line_ending(RECORD), "\n");
        let has_bare_line_feed = |text: &str| text.replace("\r\n", "").contains('\n');

        let edited = set(
            &windows,
            Table::Record,
            "assessed",
            &text("2026-11-14"),
            Some("confidence"),
        )
        .unwrap();
        assert!(
            edited.contains("confidence = \"low\"\r\nassessed = \"2026-11-14\"\r\nrecheck"),
            "{edited:?}"
        );
        // Text of several lines is written on one, so that no line ends the other way.
        let fields = [
            ("provenance".to_owned(), text("command")),
            ("output".to_owned(), text("one\ntwo\n")),
        ];
        let appended = append_stem(&windows, &fields).unwrap();
        assert!(!has_bare_line_feed(&appended), "{appended:?}");
        assert!(
            appended.contains(
                "id = \"other\"\r\n\r\n[[stem]]\r\nprovenance = \"command\"\r\noutput = \"one\\ntwo\\n\"\r\n+++\r\n"
            ),
            "{appended:?}"
        );
        let replaced = set(&windows, Table::Stem(1), "run", &text("a\nb"), None).unwrap();
        assert!(!has_bare_line_feed(&replaced), "{replaced:?}");
    }

    #[test]
    fn a_value_is_replaced_where_it_stands() {
        let edited = set(RECORD, Table::Record, "confidence", &text("high"), None).unwrap();
        assert_eq!(
            edited,
            RECORD.replace("confidence = \"low\"", "confidence = \"high\"")
        );
        // A value over several lines, and one followed by a comment.
        let edited = set(RECORD, Table::Stem(1), "output", &text("batch: 80"), None).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "output = '''\nbatch: 50\nwindow: 10\n'''",
                "output = \"batch: 80\""
            )
        );
        let edited = set(
            RECORD,
            Table::Stem(1),
            "observed",
            &text("2026-11-14"),
            None,
        )
        .unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "observed = 2026-11-01  # a bare date",
                "observed = \"2026-11-14\"  # a bare date"
            )
        );
        // The same name in another table is left alone.
        let edited = set(RECORD, Table::Stem(2), "id", &text("else"), None).unwrap();
        assert_eq!(edited, RECORD.replace("id = \"other\"", "id = \"else\""));
    }

    #[test]
    fn a_new_field_gets_a_line_of_its_own() {
        let edited = set(
            RECORD,
            Table::Record,
            "assessed",
            &text("2026-11-14"),
            Some("confidence"),
        )
        .unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "confidence = \"low\"\n",
                "confidence = \"low\"\nassessed = \"2026-11-14\"\n"
            )
        );
        // Without the field to follow, it goes first.
        let edited = set(
            RECORD,
            Table::Record,
            "assessed",
            &text("2026-11-14"),
            Some("gone"),
        )
        .unwrap();
        assert!(edited.starts_with("+++\nassessed = \"2026-11-14\"\nid = \"r\"\n"));
        // In a stem it follows the stem's last field, before the next stem.
        let edited = set(RECORD, Table::Stem(1), "key", &text("K"), None).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "expires = \"2026-12-01\"\n",
                "expires = \"2026-12-01\"\nkey = \"K\"\n"
            )
        );
        let edited = set(
            RECORD,
            Table::Stem(2),
            "observed",
            &text("2026-11-14"),
            None,
        )
        .unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "id = \"other\"\n+++",
                "id = \"other\"\nobserved = \"2026-11-14\"\n+++"
            )
        );
    }

    #[test]
    fn a_stem_that_is_not_there_cannot_be_edited() {
        for number in [0, 3] {
            assert_eq!(
                set(RECORD, Table::Stem(number), "key", &text("K"), None),
                Err(format!("the record has no stem {number}"))
            );
        }
        let without = "+++\nid = \"r\"\n+++\n\nA claim.\n";
        assert_eq!(
            set(without, Table::Stem(1), "key", &text("K"), None),
            Err("the record has no stem 1".to_owned())
        );
    }

    #[test]
    fn a_stem_is_appended_after_a_blank_line() {
        let fields = [
            ("provenance".to_owned(), text("source")),
            ("path".to_owned(), text("src/a.rs")),
        ];
        let edited = append_stem(RECORD, &fields).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "id = \"other\"\n+++",
                "id = \"other\"\n\n[[stem]]\nprovenance = \"source\"\npath = \"src/a.rs\"\n+++"
            )
        );
        let first = append_stem("+++\nid = \"r\"\n\n+++\n\nA claim.\n", &fields).unwrap();
        assert_eq!(
            first,
            "+++\nid = \"r\"\n\n[[stem]]\nprovenance = \"source\"\npath = \"src/a.rs\"\n+++\n\nA claim.\n"
        );
    }

    #[test]
    fn an_edit_that_did_not_take_is_refused() {
        // Stems written as inline tables are valid TOML that these edits do not handle.
        let inline = "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\nstem = [{ provenance = \"record\", id = \"other\" }]\n+++\n\nA claim.\n";
        let add_key = [Change::stem_text(1, "key", "K")];
        let refused = apply(inline, "r", &add_key, |record| {
            record.stems[0].text("key") == Some("K")
        });
        assert!(refused.unwrap_err().contains("by hand"));

        let (edited, parsed) = apply(RECORD, "r", &add_key, |record| {
            record.stems[0].text("key") == Some("K")
        })
        .unwrap();
        assert!(edited.contains("\nkey = \"K\"\n"));
        assert_eq!(parsed.record.stems[0].text("key"), Some("K"));
        // The caller's check decides.
        assert!(apply(RECORD, "r", &add_key, |_| false).is_err());
    }
}

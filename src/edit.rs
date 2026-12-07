//! Edits to the front matter of a record file that leave the rest of the file as the
//! writer typed it.
//!
//! A value is replaced at the byte span the TOML parser reports for it, and a new field
//! or stem is inserted as new lines. A layout these edits do not handle, such as stems
//! written as inline tables, can give a wrong result, so [`apply`] parses what it produced
//! and refuses to return anything that does not hold what the caller meant to write.

use std::fmt::Write as _;
use std::ops::Range;

use toml::de::{DeTable, DeValue};

use crate::record::{self, FENCE, Parsed, RECORD_FIELDS, Record};

/// Which table of the front matter a field is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Table {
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

/// [`render`] for a file with Unix line endings.
pub(crate) fn string(text: &str) -> String {
    render(text, false)
}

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

fn front_matter(text: &str) -> Result<(Range<usize>, &str), String> {
    let range = record::front_matter(text)?;
    Ok((range.clone(), &text[range]))
}

/// `text` with the field `name` of `table` set to `value`, which is TOML source text.
///
/// An existing value is replaced where it stands. A new field gets a line of its own: in
/// a stem after the stem's last field, and in the record after the nearest field before
/// it in the order of the format that the record has, or first when it has none of them.
fn set(text: &str, table: Table, name: &str, value: &Written) -> Result<String, String> {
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
        Table::Record => {
            let before = RECORD_FIELDS
                .iter()
                .position(|field| *field == name)
                .map_or(&[][..], |position| &RECORD_FIELDS[..position]);
            match before.iter().rev().find_map(|field| span_of(field)) {
                Some(span) => line_end(text, range.start + span.end),
                None => range.start,
            }
        }
    };
    Ok(format!(
        "{}{name} = {value}{eol}{}",
        &text[..position],
        &text[position..]
    ))
}

/// `fields` are the stem's field names and values, in the order to write them.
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

/// `text` without stem `number`: its `[[stem]]` line, its fields, and the blank line
/// above it. A comment below the stem's last field stays.
fn remove_stem(text: &str, number: usize) -> Result<String, String> {
    let eol = line_ending(text);
    let (range, front) = front_matter(text)?;
    let root = DeTable::parse(front).map_err(|err| err.message().to_owned())?;
    let fields = fields(root.get_ref(), Table::Stem(number))?;
    let spans = || {
        fields
            .iter()
            .flat_map(|(key, value)| [key.span(), value.span()])
    };
    let by_hand = || format!("stem {number} cannot be found in the text: remove it by hand");
    let first = spans().map(|span| span.start).min().ok_or_else(by_hand)?;
    let last = spans().map(|span| span.end).max().ok_or_else(by_hand)?;
    // The header is the last one above the stem's first field.
    let above = &text[..range.start + first];
    let header = above
        .rfind("[[stem]]")
        .filter(|position| *position >= range.start)
        .ok_or_else(by_hand)?;
    let mut start = above[..header].rfind('\n').map_or(0, |end| end + 1);
    if text[..start].ends_with(&format!("{eol}{eol}")) {
        start -= eol.len();
    }
    let end = line_end(text, range.start + last);
    Ok(format!("{}{}", &text[..start], &text[end..]))
}

/// `text` with everything below the front matter replaced by `body`, whose lines end
/// with `\n`.
fn replace_body(text: &str, body: &str) -> Result<String, String> {
    let eol = line_ending(text);
    let (range, _) = front_matter(text)?;
    // The front matter ends where the line of its closing fence starts.
    let below = line_end(text, range.end);
    let fence = &text[..below];
    let gap = if fence.ends_with('\n') { "" } else { eol };
    let body = body.trim().replace('\n', eol);
    Ok(format!("{fence}{gap}{eol}{body}{eol}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// Set a field.
    Set {
        table: Table,
        name: String,
        value: Written,
    },
    AppendStem(Vec<(String, Written)>),
    /// Remove the stem with this number, counted from 1.
    RemoveStem(usize),
    /// Replace the text below the front matter.
    Body(String),
}

impl Change {
    pub(crate) fn stem_text(number: usize, name: &str, text: &str) -> Self {
        Self::Set {
            table: Table::Stem(number),
            name: name.to_owned(),
            value: Written::Text(text.to_owned()),
        }
    }

    /// Sets the record field `name` to the string `text`.
    pub(crate) fn record_text(name: &str, text: &str) -> Self {
        Self::Set {
            table: Table::Record,
            name: name.to_owned(),
            value: Written::Text(text.to_owned()),
        }
    }

    fn apply(&self, text: &str) -> Result<String, String> {
        match self {
            Self::Set { table, name, value } => set(text, *table, name, value),
            Self::AppendStem(fields) => append_stem(text, fields),
            Self::RemoveStem(number) => remove_stem(text, *number),
            Self::Body(body) => replace_body(text, body),
        }
    }
}

/// Applies `changes` to the record file `text` in order and parses the result.
///
/// `holds` says whether the edited record is what the caller meant to write. The edits
/// work on the text, and a front matter laid out in a way they do not handle would
/// otherwise be saved wrong. Fails with a message when the file cannot be edited this way.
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

        let edited = set(&windows, Table::Record, "assessed", &text("2026-11-14")).unwrap();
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
        let replaced = set(&windows, Table::Stem(1), "run", &text("a\nb")).unwrap();
        assert!(!has_bare_line_feed(&replaced), "{replaced:?}");
    }

    #[test]
    fn a_value_is_replaced_where_it_stands() {
        let edited = set(RECORD, Table::Record, "confidence", &text("high")).unwrap();
        assert_eq!(
            edited,
            RECORD.replace("confidence = \"low\"", "confidence = \"high\"")
        );
        // A value over several lines, and one followed by a comment.
        let edited = set(RECORD, Table::Stem(1), "output", &text("batch: 80")).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "output = '''\nbatch: 50\nwindow: 10\n'''",
                "output = \"batch: 80\""
            )
        );
        let edited = set(RECORD, Table::Stem(1), "observed", &text("2026-11-14")).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "observed = 2026-11-01  # a bare date",
                "observed = \"2026-11-14\"  # a bare date"
            )
        );
        // The same name in another table is left alone.
        let edited = set(RECORD, Table::Stem(2), "id", &text("else")).unwrap();
        assert_eq!(edited, RECORD.replace("id = \"other\"", "id = \"else\""));
    }

    #[test]
    fn a_new_field_gets_a_line_of_its_own() {
        let edited = set(RECORD, Table::Record, "assessed", &text("2026-11-14")).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "confidence = \"low\"\n",
                "confidence = \"low\"\nassessed = \"2026-11-14\"\n"
            )
        );
        // It follows the nearest field before it in the format's order that is there.
        let no_confidence = RECORD.replace("confidence = \"low\"\n", "");
        let edited = set(
            &no_confidence,
            Table::Record,
            "assessed",
            &text("2026-11-14"),
        )
        .unwrap();
        assert!(
            edited
                .contains("topic = \"t\"  # what it is about\nassessed = \"2026-11-14\"\nrecheck"),
            "{edited}"
        );
        let edited = set(RECORD, Table::Record, "judged", &text("0123456789abcdef")).unwrap();
        assert!(
            edited.contains("confidence = \"low\"\njudged = \"0123456789abcdef\"\nrecheck"),
            "{edited}"
        );
        // With none of them, and for a name the format does not have, it goes first.
        let only_recheck = "+++\nrecheck = \"c\"\n+++\n\nA claim.\n";
        for name in ["topic", "unknown"] {
            let edited = set(only_recheck, Table::Record, name, &text("x")).unwrap();
            assert!(
                edited.starts_with(&format!("+++\n{name} = \"x\"\nrecheck = \"c\"\n")),
                "{edited}"
            );
        }
        // In a stem it follows the stem's last field, before the next stem.
        let edited = set(RECORD, Table::Stem(1), "key", &text("K")).unwrap();
        assert_eq!(
            edited,
            RECORD.replace(
                "expires = \"2026-12-01\"\n",
                "expires = \"2026-12-01\"\nkey = \"K\"\n"
            )
        );
        let edited = set(RECORD, Table::Stem(2), "observed", &text("2026-11-14")).unwrap();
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
                set(RECORD, Table::Stem(number), "key", &text("K")),
                Err(format!("the record has no stem {number}"))
            );
        }
        let without = "+++\nid = \"r\"\n+++\n\nA claim.\n";
        assert_eq!(
            set(without, Table::Stem(1), "key", &text("K")),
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
    fn a_stem_is_removed_with_its_header_and_the_blank_line_above_it() {
        let first = "\n[[stem]]\nprovenance = \"command\"\nrun = \"make limits\"\noutput = '''\nbatch: 50\nwindow: 10\n'''\nobserved = 2026-11-01  # a bare date\nexpires = \"2026-12-01\"\n";
        let second = "\n[[stem]]\nprovenance = \"record\"\nid = \"other\"\n";
        assert_eq!(remove_stem(RECORD, 1).unwrap(), RECORD.replace(first, ""));
        assert_eq!(remove_stem(RECORD, 2).unwrap(), RECORD.replace(second, ""));
        let neither = remove_stem(&remove_stem(RECORD, 2).unwrap(), 1).unwrap();
        assert_eq!(neither, RECORD.replace(first, "").replace(second, ""));
        assert_eq!(
            remove_stem(RECORD, 3).unwrap_err(),
            "the record has no stem 3"
        );

        let windows = RECORD.replace('\n', "\r\n");
        assert_eq!(
            remove_stem(&windows, 2).unwrap(),
            windows.replace(&second.replace('\n', "\r\n"), "")
        );
    }

    #[test]
    fn the_body_is_replaced_below_the_front_matter() {
        let body = "A claim with id = \"r\" in its body.\n";
        assert_eq!(
            replace_body(RECORD, "Another claim.\n\nLow: a remark.\n").unwrap(),
            RECORD.replace(body, "Another claim.\n\nLow: a remark.\n")
        );
        let windows = RECORD.replace('\n', "\r\n");
        assert_eq!(
            replace_body(&windows, "One.\n\nTwo.").unwrap(),
            windows.replace(&body.replace('\n', "\r\n"), "One.\r\n\r\nTwo.\r\n")
        );
        // A file that ends with its closing fence gets the blank line as well.
        assert_eq!(
            replace_body("+++\nid = \"r\"\n+++", "A claim.").unwrap(),
            "+++\nid = \"r\"\n+++\n\nA claim.\n"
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

    /// Every text of up to `length` characters of `alphabet`.
    fn texts(alphabet: &[char], length: usize) -> Vec<String> {
        let mut all = vec![String::new()];
        let mut longest = all.clone();
        for _ in 0..length {
            longest = longest
                .iter()
                .flat_map(|text| {
                    alphabet
                        .iter()
                        .map(move |character| format!("{text}{character}"))
                })
                .collect();
            all.extend(longest.iter().cloned());
        }
        all
    }

    #[test]
    fn every_short_text_reads_back_in_both_forms() {
        // What a string can be written wrong with: both quotes, the escape character,
        // both line ends, a tab, another control character, and the fence.
        let hard = ['a', '"', '\'', '\\', '\n', '\r', '\t', '\u{7}', '+'];
        for text in texts(&hard, 4) {
            for one_line in [false, true] {
                let source = render(&text, one_line);
                assert_eq!(read_back(&source), text, "{source:?}");
                assert!(!(one_line && source.contains('\n')), "{source:?}");
            }
        }
    }

    #[test]
    fn every_short_text_goes_into_a_record_and_leaves_the_rest_as_it_was() {
        fn stems(front: &str) -> Vec<toml::Table> {
            let table: toml::Table = front.parse().unwrap();
            table["stem"]
                .as_array()
                .unwrap()
                .iter()
                .map(|stem| stem.as_table().unwrap().clone())
                .collect()
        }
        let hard = ['"', '\'', '\\', '\n', '\r', '+'];
        for record in [RECORD.to_owned(), RECORD.replace('\n', "\r\n")] {
            let windows = line_ending(&record) == "\r\n";
            let kept_line_ends =
                |edited: &str| !windows || !edited.replace("\r\n", "").contains('\n');
            // The closing fence and the body.
            let rest = &record[front_matter(&record).unwrap().0.end..];
            for value in texts(&hard, 4) {
                let fields = [
                    ("provenance".to_owned(), text("command")),
                    ("output".to_owned(), text(&value)),
                ];
                let appended = append_stem(&record, &fields).unwrap();
                let (range, front) = front_matter(&appended).unwrap();
                let read = stems(front);
                assert_eq!(read.len(), 3, "{value:?}");
                assert_eq!(read[2]["output"].as_str(), Some(&*value), "{value:?}");
                assert_eq!(&appended[range.end..], rest, "{value:?}");
                assert!(kept_line_ends(&appended), "{value:?}");

                let replaced = set(&record, Table::Stem(1), "run", &text(&value)).unwrap();
                let (range, front) = front_matter(&replaced).unwrap();
                let read = stems(front);
                assert_eq!(read[0]["run"].as_str(), Some(&*value), "{value:?}");
                assert_eq!(read[0]["expires"].as_str(), Some("2026-12-01"));
                assert_eq!(read[1]["id"].as_str(), Some("other"), "{value:?}");
                assert_eq!(&replaced[range.end..], rest, "{value:?}");
                assert!(kept_line_ends(&replaced), "{value:?}");
            }
        }
    }
}

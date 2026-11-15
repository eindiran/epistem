//! `epistem show` and `epistem list`: records with their computed state.

use std::io::Write;

use jiff::civil::Date;

use crate::error::Error;
use crate::provenance::Provenance;
use crate::state::{self, Assessment, State};
use crate::store::{RecordFile, STORE_DIR, Store};

/// One line per record: id, state, confidence, topic.
fn list_line(file: &RecordFile, assessment: &Assessment) -> String {
    let record = file.record();
    let confidence = record
        .and_then(|record| record.confidence)
        .map_or_else(|| "-".to_owned(), |confidence| confidence.to_string());
    let topic = record.map_or("", |record| record.topic.as_str());
    format!(
        "{}  [{}]  {confidence}  {topic}",
        file.file_id, assessment.state
    )
    .trim_end()
    .to_owned()
}

/// The state, the reasons for it, and the recheck procedure when the reader needs it,
/// followed by the record file as written.
fn render(file: &RecordFile, assessment: &Assessment) -> String {
    let record = file.record();
    let heading = format!("{} [{}]", file.file_id, assessment.state);
    let mut lines = vec![match record.and_then(|record| record.confidence) {
        Some(confidence) => format!("{heading} confidence: {confidence}"),
        None => heading,
    }];
    lines.extend(
        assessment
            .reasons
            .iter()
            .map(|reason| format!("- {reason}")),
    );
    let recheck = record.map_or("", |record| record.recheck.as_str());
    if !recheck.is_empty() {
        match assessment.state {
            State::NeedsRecheck => lines.push(format!("Recheck before relying on it: {recheck}")),
            State::Hypothesis => lines.push(format!("Check before relying on it: {recheck}")),
            State::Invalid | State::Supported => {}
        }
    }
    lines.push(String::new());
    lines.push(file.text.trim_end().to_owned());
    lines.join("\n") + "\n"
}

/// The last line of a listing of the records that need a recheck.
const RECHECK_POINTER: &str = "`epistem show <id>` says how to recheck a record.";

/// Which records `epistem list` prints. An empty filter prints all of them.
#[derive(Debug, Default)]
pub(crate) struct Filter {
    /// Only records in this state.
    pub(crate) state: Option<State>,
    /// Only records that cite one of these paths, each relative to the repository root
    /// or, for an artifact, to the store directory. `None` does not filter.
    pub(crate) cites: Option<Vec<String>>,
}

/// Whether a stem of the record cites one of `paths`: a `source` stem by its `path`, or
/// any stem by its `artifact`.
fn cites(file: &RecordFile, paths: &[String]) -> bool {
    file.stems().iter().any(|stem| {
        let source = (stem.provenance == Some(Provenance::Source))
            .then(|| stem.text("path"))
            .flatten();
        let artifact = stem.text("artifact");
        paths.iter().any(|path| {
            source == Some(path.as_str())
                || artifact.is_some_and(|artifact| {
                    artifact == path || format!("{STORE_DIR}/{artifact}") == *path
                })
        })
    })
}

/// Prints the records in the store that pass `filter`, one per line, and nothing when
/// there are none.
pub(crate) fn list(
    store: &Store,
    filter: &Filter,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let files = store.load()?;
    let assessments = state::assess(store.root(), &files, today);
    let mut printed = false;
    for (file, assessment) in files.iter().zip(&assessments) {
        let in_state = filter.state.is_none_or(|state| state == assessment.state);
        let cited = filter.cites.as_ref().is_none_or(|paths| cites(file, paths));
        if in_state && cited {
            writeln!(out, "{}", list_line(file, assessment)).map_err(Error::Output)?;
            printed = true;
        }
    }
    // This listing is what a session-start hook puts in front of an agent, which then
    // knows that a record is stale and not what to do about it.
    if printed && filter.state == Some(State::NeedsRecheck) {
        writeln!(out, "{RECHECK_POINTER}").map_err(Error::Output)?;
    }
    Ok(())
}

/// Prints the record `id` with its state.
pub(crate) fn show(store: &Store, id: &str, today: Date, out: &mut dyn Write) -> Result<(), Error> {
    // Every record is loaded, because a `record` stem's state depends on its premise.
    let files = store.load()?;
    let assessments = state::assess(store.root(), &files, today);
    let Some(index) = files.iter().position(|file| file.file_id == id) else {
        return Err(Error::Invalid(format!(
            "no record `{id}`: `epistem list` shows the records"
        )));
    };
    out.write_all(render(&files[index], &assessments[index]).as_bytes())
        .map_err(Error::Output)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const TODAY: Date = Date::constant(2026, 11, 14);

    fn record(id: &str, stems: &str) -> RecordFile {
        let text = format!(
            "+++\nid = \"{id}\"\ntopic = \"batch limit\"\nconfidence = \"high\"\nrecheck = \"Run `paylane limits`.\"\n{stems}+++\n\nA claim.\n"
        );
        RecordFile::from_bytes(id.to_owned(), text.as_bytes())
    }

    fn assessed(file: RecordFile) -> (RecordFile, Assessment) {
        let files = [file];
        let assessment = state::assess(Path::new("."), &files, TODAY).remove(0);
        let [file] = files;
        (file, assessment)
    }

    const EXPIRED: &str = "[[stem]]\nprovenance = \"command\"\nrun = \"paylane limits\"\noutput = \"batch: 50\"\nobserved = \"2026-09-01\"\nexpires = \"2026-10-01\"\n";

    #[test]
    fn a_stale_record_leads_with_the_reason_and_the_recheck() {
        let (file, assessment) = assessed(record("batch-limit", EXPIRED));
        let shown = render(&file, &assessment);
        let expected_head = "batch-limit [needs-recheck] confidence: high\n\
                             - stem 1 (command): expired on 2026-10-01: run the command again and pipe its output to `epistem stem refresh batch-limit 1`\n\
                             Recheck before relying on it: Run `paylane limits`.\n\n+++\n";
        assert!(shown.starts_with(expected_head), "{shown}");
        assert!(shown.ends_with("\nA claim.\n"), "{shown}");
    }

    #[test]
    fn a_hypothesis_says_that_it_was_never_checked() {
        let (file, assessment) = assessed(record("batch-limit", ""));
        let shown = render(&file, &assessment);
        let expected_head = "batch-limit [hypothesis] confidence: high\n\
                             - no stems: a hypothesis that has not been checked\n\
                             Check before relying on it: Run `paylane limits`.\n\n+++\n";
        assert!(shown.starts_with(expected_head), "{shown}");
    }

    #[test]
    fn a_supported_record_has_no_reasons_and_no_recheck_line() {
        let current = EXPIRED.replace("2026-10-01", "2026-12-01");
        let (file, assessment) = assessed(record("batch-limit", &current));
        let shown = render(&file, &assessment);
        assert!(
            shown.starts_with("batch-limit [supported] confidence: high\n\n+++\n"),
            "{shown}"
        );
    }

    #[test]
    fn list_lines_show_state_confidence_and_topic() {
        let (file, assessment) = assessed(record("batch-limit", EXPIRED));
        assert_eq!(
            list_line(&file, &assessment),
            "batch-limit  [needs-recheck]  high  batch limit"
        );
        let (file, assessment) = assessed(RecordFile::from_bytes(
            "broken".to_owned(),
            b"not a record\n",
        ));
        assert_eq!(list_line(&file, &assessment), "broken  [invalid]  -");
    }
}

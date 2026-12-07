//! `epistem assess`: records that the confidence was judged against the stems, which is
//! what `confidence-unchanged` asks for after a record's evidence changed. It writes the
//! day in `assessed` and a digest of the stems in `judged`.

use std::io::Write;

use jiff::civil::Date;

use crate::date;
use crate::edit::{Change, Table, Written};
use crate::error::Error;
use crate::record::Confidence;
use crate::state;
use crate::stem;
use crate::store::{Store, record_rel_path};

pub(crate) fn assess(
    store: &Store,
    id: &str,
    confidence: Option<Confidence>,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let _lock = store.lock()?;
    let (text, before) = stem::load(store, id)?;
    // A stem can be observed on a date that is tomorrow here, by a writer whose time
    // zone is ahead. The judgment is not older than the evidence it judged.
    let assessed = before
        .record
        .stems
        .iter()
        .filter_map(|stem| stem.text("observed").and_then(date::parse))
        .fold(today, Date::max);
    let path = record_rel_path(id);
    let mut changes = Vec::new();
    if let Some(confidence) = confidence {
        changes.push(Change::Set {
            table: Table::Record,
            name: "confidence".to_owned(),
            value: Written::Text(confidence.name().to_owned()),
            after: Some("topic"),
        });
    }
    changes.push(Change::record_text(
        "assessed",
        &assessed.to_string(),
        "confidence",
    ));
    // Which stems were judged. The day alone is the same for a second judgment on it.
    let judged = state::evidence_digest(&before.record.stems);
    changes.push(Change::record_text("judged", &judged, "assessed"));
    let after = stem::save(
        store,
        id,
        &text,
        &changes,
        |record| {
            record.assessed == Some(assessed)
                && record.judged.as_deref() == Some(judged.as_str())
                && confidence.is_none_or(|confidence| record.confidence == Some(confidence))
        },
        today,
        &format!("{path} was not assessed"),
    )?;

    let value = match (before.record.confidence, after.record.confidence) {
        (Some(was), Some(now)) if was != now => format!("`confidence` is `{now}` (was `{was}`)"),
        (_, Some(now)) => format!("`confidence` stays `{now}`"),
        (_, None) => "`confidence` is not set: give `--confidence <level>`".to_owned(),
    };
    writeln!(out, "{path}: {value}, `assessed` is {assessed}").map_err(Error::Output)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const TODAY: Date = Date::constant(2026, 11, 14);

    #[test]
    fn assess_writes_the_day_and_the_digest_of_the_stems_it_judged() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        // The lock is in the git directory.
        crate::git::testing::git(&root, &["init", "--quiet"]);
        let store = Store::at(root);
        fs::create_dir(store.dir()).unwrap();
        let text = "+++\nid = \"r\"\ntopic = \"t\"\nconfidence = \"low\"\nrecheck = \"c\"\n\n[[stem]]\nprovenance = \"record\"\nid = \"other\"\n+++\n\nA claim.\n";
        store.write("r", text).unwrap();

        let mut out = Vec::new();
        assess(&store, "r", None, TODAY, &mut out).unwrap();
        let (written, parsed) = stem::load(&store, "r").unwrap();
        let digest = state::evidence_digest(&parsed.record.stems);
        assert!(
            written.contains(&format!(
                "confidence = \"low\"\nassessed = \"2026-11-14\"\njudged = \"{digest}\"\nrecheck"
            )),
            "{written}"
        );
        assert_eq!(parsed.issues, []);

        // A second judgment on the same day of other stems changes the digest alone.
        let changed = written.replace("id = \"other\"", "id = \"another\"");
        store.write("r", &changed).unwrap();
        assess(&store, "r", Some(Confidence::Medium), TODAY, &mut out).unwrap();
        let (again, parsed) = stem::load(&store, "r").unwrap();
        let second = state::evidence_digest(&parsed.record.stems);
        assert_ne!(second, digest);
        assert!(
            again.contains(&format!(
                "confidence = \"medium\"\nassessed = \"2026-11-14\"\njudged = \"{second}\"\nrecheck"
            )),
            "{again}"
        );
    }
}

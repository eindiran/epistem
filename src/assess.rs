//! `epistem assess`: records that the confidence was judged against the stems.
//!
//! This is the acknowledgment that `confidence-unchanged` asks for after a record's
//! evidence changed. It sets `assessed` to today and, when asked, the confidence.

use std::io::Write;

use jiff::civil::Date;

use crate::edit::{Change, Table, Written};
use crate::error::Error;
use crate::record::Confidence;
use crate::stem;
use crate::store::{Store, record_rel_path};

/// Sets `assessed` of the record `id` to `today`, adding the field when the record has
/// none, and sets `confidence` when one is given.
pub(crate) fn assess(
    store: &Store,
    id: &str,
    confidence: Option<Confidence>,
    today: Date,
    out: &mut dyn Write,
) -> Result<(), Error> {
    let (text, before) = stem::load(store, id)?;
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
        &today.to_string(),
        "confidence",
    ));
    let after = stem::save(store, id, &text, &changes, |record| {
        record.assessed == Some(today)
            && confidence.is_none_or(|confidence| record.confidence == Some(confidence))
    })?;

    let path = record_rel_path(id);
    let value = match (before.record.confidence, after.record.confidence) {
        (Some(was), Some(now)) if was != now => format!("`confidence` is `{now}` (was `{was}`)"),
        (_, Some(now)) => format!("`confidence` stays `{now}`"),
        (_, None) => "`confidence` is not set: give `--confidence <level>`".to_owned(),
    };
    writeln!(out, "{path}: {value}, `assessed` is {today}").map_err(Error::Output)
}

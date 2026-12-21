//! `epistem remove`: takes a record out of the store and out of the index, and says what
//! still names it.

use std::fs;
use std::io::Write;

use crate::error::Error;
use crate::index;
use crate::layout::AGENTS_FILE;
use crate::record::stem_label;
use crate::references;
use crate::stem::listed;
use crate::store::{self, Store, record_rel_path};

/// Regenerates the block after a record left the store, and says so on `out`. A block
/// that cannot be written does not undo the removal: the line says how to write it.
pub(crate) fn reindex(store: &Store, out: &mut dyn Write) -> Result<(), Error> {
    let line = match index::write(store) {
        Ok(_) => format!("wrote the epistem block to {AGENTS_FILE}"),
        Err(err) => format!(
            "{AGENTS_FILE} was not updated ({}): run `epistem index` once that is fixed",
            err.chain()
        ),
    };
    writeln!(out, "{line}").map_err(Error::Output)
}

/// Removes the record `id`. A record that another record cites in a `record` stem stays,
/// since that stem would name nothing. Pointers in other records and in tracked files
/// are listed and left as they are: what replaces each one is for the writer to say.
pub(crate) fn remove(store: &Store, id: &str, out: &mut dyn Write) -> Result<(), Error> {
    let _lock = store.lock()?;
    // Fails for an id that names no record.
    store.read(id)?;
    let path = record_rel_path(id);
    let files = store.load()?;
    let named = references::named(store, &files, id)?;
    if !named.premises.is_empty() {
        let citing: Vec<String> = named
            .premises
            .iter()
            .map(|(other, stems)| {
                let stems: Vec<String> = stems
                    .iter()
                    .map(|number| stem_label(*number, Some(crate::provenance::Provenance::Record)))
                    .collect();
                format!("{} in {}", record_rel_path(other), listed(&stems))
            })
            .collect();
        let cite = if citing.len() == 1 { "cites" } else { "cite" };
        return Err(Error::Invalid(format!(
            "{path} was not removed: {} {cite} it. Take each such stem out with `epistem stem remove <id> <n>`, or keep the evidence with `epistem merge {id} --into <other>`",
            listed(&citing)
        )));
    }
    store::require_writable(&store.agents_path())?;
    let artifacts: Vec<String> =
        files
            .iter()
            .find(|file| file.file_id == id)
            .map_or_default(|file| {
                file.stems()
                    .iter()
                    .filter_map(|stem| stem.text("artifact"))
                    .map(str::to_owned)
                    .collect()
            });
    let full = store.record_path(id)?;
    fs::remove_file(&full).map_err(|source| Error::Write { path: full, source })?;

    let mut say = |line: &str| writeln!(out, "{line}").map_err(Error::Output);
    say(&format!("removed {path}"))?;
    for other in &named.records {
        say(&format!(
            "{} still points to it: take the pointer out with `epistem revise {other}`",
            record_rel_path(other)
        ))?;
    }
    for pointer in &named.files {
        say(&format!(
            "{} line {} still names it: take the pointer out",
            pointer.path, pointer.line
        ))?;
    }
    for artifact in &artifacts {
        say(&format!(
            "`{artifact}` stays in the store: `epistem check` reports it when no stem cites it."
        ))?;
    }
    reindex(store, out)
}

//! `epistem init`: sets up a store in a repository.

use std::fs;
use std::io::Write;

use crate::annex;
use crate::error::Error;
use crate::index::{self, Outcome};
use crate::store::{AGENTS_FILE, STORE_DIR, Store};

/// Creates the store directory, initializes git-annex, sets `annex.dotfiles`, and writes
/// the block in `AGENTS.md`. Each step is skipped when it is already done, so running it
/// again is safe.
pub(crate) fn init(store: &Store, out: &mut dyn Write) -> Result<(), Error> {
    let root = store.root();
    annex::require(root)?;
    let mut say = |message: &str| writeln!(out, "{message}").map_err(Error::Output);

    let dir = store.dir();
    if !dir.is_dir() {
        fs::create_dir_all(&dir).map_err(|source| Error::Write { path: dir, source })?;
        say(&format!("created {STORE_DIR}/"))?;
    }
    if !annex::is_initialized(root)? {
        annex::init(root)?;
        say("initialized git-annex")?;
    }
    if !annex::dotfiles_enabled(root)? {
        annex::enable_dotfiles(root)?;
        // The setting on the git-annex branch loses to one in the clone's git config.
        if !annex::dotfiles_enabled(root)? {
            return Err(Error::Invalid(
                "annex.dotfiles is false in this clone's git configuration: unset it there"
                    .to_owned(),
            ));
        }
        say("set annex.dotfiles for every clone")?;
    }
    match index::write(store)? {
        Outcome::Written => say(&format!("wrote the epistem block to {AGENTS_FILE}")),
        Outcome::Unchanged => say(&format!("the epistem block in {AGENTS_FILE} is up to date")),
    }
}

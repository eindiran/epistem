//! `epistem init`: sets up a store in a repository.

use std::fs;
use std::io::Write;

use std::path::{Path, PathBuf};

use crate::annex;
use crate::error::Error;
use crate::git;
use crate::index::{self, Outcome};
use crate::store::{AGENTS_FILE, STORE_DIR, Store};

/// What git-annex's own pre-commit hook runs.
const ANNEX_HOOK_COMMAND: &str = "git annex pre-commit .";

/// The pre-commit hook file, when there is one and neither it nor the hook that the
/// pre-commit framework kept beside it as `pre-commit.legacy` runs git-annex. git-annex
/// leaves an existing hook file as it is: epistem/pre-commit-hook-order.md
fn hook_without_annex(root: &Path) -> Result<Option<PathBuf>, Error> {
    let hook = git::git_path(root, "hooks/pre-commit")?;
    let runs_annex = |path: &Path| {
        fs::read_to_string(path).is_ok_and(|script| script.contains("git annex pre-commit"))
    };
    let kept = hook.with_extension("legacy");
    Ok((hook.is_file() && !runs_annex(&hook) && !runs_annex(&kept)).then_some(hook))
}

/// Each step is skipped when it is already done, so running it again is safe.
pub(crate) fn init(store: &Store, out: &mut dyn Write) -> Result<(), Error> {
    let _lock = store.lock()?;
    let root = store.root();
    annex::require(root)?;
    let mut say = |message: &str| writeln!(out, "{message}").map_err(Error::Output);

    let dir = store.dir();
    if !dir.is_dir() {
        fs::create_dir_all(&dir).map_err(|source| Error::Write { path: dir, source })?;
        say(&format!("created {STORE_DIR}/"))?;
    }
    if !annex::is_initialized(root)? {
        // Run in a linked worktree, git-annex writes its hooks where git does not read
        // them: epistem/annex-init-linked-worktree.md
        if let Some(main) = git::main_worktree(root)? {
            annex::init(&main)?;
            say("initialized git-annex in the main worktree, which holds the hooks")?;
        } else {
            annex::init(root)?;
            say("initialized git-annex")?;
        }
    }
    if let Some(hook) = hook_without_annex(root)? {
        say(&format!(
            "git-annex did not add its pre-commit hook, because `{}` exists. With the pre-commit framework, run `pre-commit uninstall`, `git annex init`, and `pre-commit install`. Otherwise add the line `{ANNEX_HOOK_COMMAND}` to the hook.",
            hook.display()
        ))?;
    }
    // git-annex writes its hooks in the repository's own hooks directory.
    if let Some(hooks) = git::config(root, "core.hooksPath")?
        && !git::git_path(root, "hooks/pre-commit")?.is_file()
    {
        say(&format!(
            "git reads its hooks from `{hooks}` (`core.hooksPath`), where git-annex did not add its pre-commit hook: add a pre-commit hook there with the line `{ANNEX_HOOK_COMMAND}`."
        ))?;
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

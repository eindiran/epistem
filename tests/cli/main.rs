//! End-to-end tests: run the built `epistem` binary against throwaway git repositories.
//!
//! Each test gets its own temporary directory holding a repository, a home directory, and
//! a git configuration file, so the tests do not read the user's git settings. They need
//! `git` and a git-annex of at least the minimum version on `PATH`, and `bash` for the
//! measurement script.
//!
//! The tests are grouped by the command they run, one module each, and `harness` holds
//! what they share.

#![cfg(unix)]

mod artifacts;
mod check;
mod cleanup;
mod docs;
mod harness;
mod records;
mod refresh;
mod staged_and_hooks;
mod stems;

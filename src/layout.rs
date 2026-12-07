//! Where the store keeps its files in a repository.

/// The store directory, relative to the repository root.
pub(crate) const STORE_DIR: &str = "epistem";
/// The artifact directory, relative to the store directory. The dot keeps `rg` and `fd`
/// from returning binaries.
pub(crate) const ARTIFACTS_DIR: &str = ".artifacts";
/// The file that holds the generated block, relative to the repository root.
pub(crate) const AGENTS_FILE: &str = "AGENTS.md";

//! Install, update and remove addons end to end.
//!
//! Resolve, fetch, extract and record, reporting through [`Event`]s. One
//! addon failing (an opt-out, a deleted project) never stops the rest.

mod adopt;
mod fetch;
mod settings;
mod updates;
#[cfg(test)]
mod tests;

pub use adopt::{adopt, Adopted};
pub use fetch::{install_all, resolve_everywhere, update_all};
pub use settings::{
    remove, requests_from, set_auto_update, set_channel, set_ignored, set_pinned, unpin_all, unsupported,
};
pub use updates::{auto_update_requests, check_updates, update_requests, UpdateStatus};

use std::path::{Path, PathBuf};

use super::catalog::CatalogError;
use super::history::History;
use super::install::{InstallError, Ledger};
use crate::backup::BackupError;
// The tests reach the ledger writer, the pin rule and the adoption grouping.
#[cfg(test)]
use {adopt::*, fetch::*, updates::*};

/// Where an operation writes, and what it is for.
#[derive(Debug, Clone)]
pub struct Options {
    /// Catalog flavor: `retail`, `classic`, `classic_era`.
    pub flavor: String,
    /// The product's `Interface/AddOns` directory.
    pub addons_dir: PathBuf,
    /// Where this product's ledger lives.
    pub ledger_path: PathBuf,
    /// Install the file each request names and hold the addon there, instead
    /// of the newest: a version the user picked. Never for an import.
    pub pinned: bool,
    /// Install even when the ledger says the addon is already on this file:
    /// the ledger cannot tell whether its folders are intact. "Re-install".
    pub reinstall: bool,
    /// Which builds to accept for an addon that has no opinion of its own.
    pub channel: super::Channel,
    /// Back up the game's settings before the first installed addon is
    /// replaced. `None` for callers with no game to protect, or none to ask.
    pub backup: Option<crate::backup::Plan>,
}

impl Options {
    /// A game's own addons: its `AddOns` folder, its ledger, and its settings
    /// backed up before an update, keeping the newest `backup_keep`.
    pub fn for_game(
        layout: &crate::paths::Layout,
        dirs: &crate::paths::AppDirs,
        code: &crate::product::ProductCode,
        channel: super::Channel,
        backup_keep: usize,
    ) -> Self {
        let addons_dir = layout.addons_dir(code);
        Self {
            flavor: super::flavor_of(code).to_owned(),
            ledger_path: Ledger::path_for(dirs.data_dir(), &addons_dir, code),
            addons_dir,
            pinned: false,
            reinstall: false,
            channel,
            backup: Some(crate::backup::Plan::for_product(layout, dirs, code, backup_keep)),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Resolving { count: usize },
    Resolved { ok: usize, unavailable: usize },
    Downloading { name: String, bytes: Option<u64> },
    Installed { name: String, folders: Vec<String> },
    /// Already at this version; nothing fetched.
    UpToDate { name: String },
    /// Could not be installed, and why, opt-out, missing, or a failed fetch.
    Unavailable { name: String, reason: String },
}

/// An addon that could not be installed, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub name: String,
    pub reason: String,
    /// The project page: for an opt-out, the only way to get the addon.
    pub website_url: Option<String>,
    /// `owner/repo` of the author's own GitHub releases, for an opt-out whose
    /// project names one. See [`crate::addons::Resolved::github_repo`].
    pub github: Option<String>,
}

/// What a run achieved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub installed: Vec<String>,
    /// Of `installed`, what replaced another build already there.
    pub updated: Vec<Change>,
    pub up_to_date: Vec<String>,
    pub unavailable: Vec<Unavailable>,
}

/// An installed addon replaced by another build, by its `## Version` lines.
/// `None` where a `.toc` names none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Which addon and build it became, so its changelog can be fetched.
    /// Empty in history written before they were recorded.
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub file_id: Option<String>,
}

/// Take `code`'s ledger along when its AddOns folder changed path, by a move
/// to another library or the library turning up at a new mount point. Keyed
/// by the path, a ledger left behind shows every addon as unmanaged and none
/// is updated again. It replaces one at the new path: that is a stale ledger
/// from a move before this one. The update history goes with it.
pub fn carry_ledger(
    data_dir: &Path,
    code: &crate::product::ProductCode,
    from_addons: &Path,
    to_addons: &Path,
) -> std::io::Result<()> {
    let (from, to) = (Ledger::path_for(data_dir, from_addons, code), Ledger::path_for(data_dir, to_addons, code));
    if from == to {
        return Ok(());
    }
    let history = (History::path_for(&from), History::path_for(&to));
    for (from, to) in [(from, to), history] {
        match std::fs::rename(&from, &to) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            done => done?,
        }
    }
    Ok(())
}

/// Drop `code`'s ledger along with its install. Left behind, a reinstall at the
/// same path finds every addon it names "up to date" with no folder on disk,
/// and installing one again does nothing.
pub fn forget_ledger(data_dir: &Path, code: &crate::product::ProductCode, addons_dir: &Path) -> std::io::Result<()> {
    let ledger = Ledger::path_for(data_dir, addons_dir, code);
    let history = History::path_for(&ledger);
    for path in [ledger, history] {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            done => done?,
        }
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum ManageError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),

    #[error(transparent)]
    Install(#[from] InstallError),

    #[error(transparent)]
    Addon(#[from] crate::addons::AddonError),

    #[error(transparent)]
    Net(#[from] crate::net::NetError),

    #[error("the catalog reported this addon as available but gave no download URL")]
    NoDownload,

    /// Not every provider publishes a hash, and over plain http a package
    /// without one could be swapped on the way.
    #[error("{0} is not an https address")]
    InsecureDownload(String),

    #[error("{name} downloaded as {actual}, expected {expected}: the package is damaged")]
    Checksum { name: String, expected: String, actual: String },

    #[error("i/o error at {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not back up the game's settings first, so nothing was replaced")]
    Backup(#[from] BackupError),

    #[error("the background step installing it stopped unexpectedly: {0}")]
    Join(String),
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ManageError + '_ {
    move |source| ManageError::Io { path: path.to_path_buf(), source }
}

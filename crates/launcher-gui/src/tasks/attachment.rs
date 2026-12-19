//! What a bug report attaches beyond the base bundle, where it is read off disk.

use std::fmt::Write as _;

use lightforge_core::addons::{self, manage, Ledger};
use lightforge_core::debug::scrub;

use super::*;
use crate::format::size_of;

/// Every top-level addon, its version and who manages it, scrubbed.
pub async fn addon_attachment(layout: Layout, code: ProductCode) -> String {
    tokio::task::spawn_blocking(move || scrub(&addon_lines(&layout, &code))).await.unwrap_or_default()
}

/// `downloads`, read already, then each drive's free space and state, scrubbed.
pub async fn drive_attachment(downloads: String, libraries: Vec<library::Library>) -> String {
    tokio::task::spawn_blocking(move || {
        let mut out = downloads;
        let _ = writeln!(out, "\n--- libraries ---");
        for library in &libraries {
            let disk = library.disk().map_or("size unavailable".to_owned(), |d| {
                format!("{} free of {}", size_of(d.free), size_of(d.total))
            });
            let _ = writeln!(
                out,
                "{} {}  {}  {:?}  {disk}",
                library.id,
                library.label,
                library.games().display(),
                library.state()
            );
        }
        scrub(&out)
    })
    .await
    .unwrap_or_default()
}

fn addon_lines(layout: &Layout, code: &ProductCode) -> String {
    let dir = layout.addons_dir(code);
    let mut out = String::new();
    let _ = writeln!(out, "\n--- addons: {} ---", dir.display());
    let _ = writeln!(out, "{:<16}{}", "flavor", addons::flavor_of(code));
    let installed = match addons::scan(&dir, &addons::Client::default()) {
        Ok(installed) => installed,
        Err(e) => {
            let _ = writeln!(out, "the folder could not be read: {}", chain(&e));
            Vec::new()
        }
    };
    // Read-only: the Addons page prunes the ledger as it lists, a report
    // must not change what it is reporting on.
    let ledger = AppDirs::discover()
        .ok()
        .map(|dirs| manage::ledger_path(dirs.data_dir(), &dir, code))
        .map(|path| Ledger::load(&path));
    let ledger = match ledger {
        Some(Ok(ledger)) => ledger,
        Some(Err(e)) => {
            let _ = writeln!(out, "the ledger could not be read: {}", chain(&e));
            Ledger::default()
        }
        None => Ledger::default(),
    };
    let rows = crate::addonwork::rows_from(&installed, &ledger);
    let managed = rows.iter().filter(|r| r.managed.is_some() && r.child_of.is_none()).count();
    let _ = writeln!(out, "{:<16}{} folders, {managed} managed", "installed", rows.len());
    for row in rows.iter().filter(|r| r.child_of.is_none()) {
        let owner = match &row.managed {
            Some(m) => {
                let mut owner = format!("{}:{}", m.provider, m.id);
                if let Some(file) = &m.file_id {
                    let _ = write!(owner, " file {file}");
                }
                if let Some(channel) = m.channel {
                    let _ = write!(owner, " {}", channel.as_str());
                }
                if m.pinned.is_some() {
                    owner.push_str(" pinned");
                }
                if m.ignored {
                    owner.push_str(" ignored");
                }
                owner
            }
            None => "not managed".to_owned(),
        };
        let children = match row.children {
            0 => String::new(),
            n => format!(" (+{n} folders)"),
        };
        let _ = writeln!(out, "{}{children}  {}  {owner}", row.folder, row.version);
    }
    out
}

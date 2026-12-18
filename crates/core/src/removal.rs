//! Uninstalling a game the whole way, for the GUI and the CLI alike.
//!
//! [`crate::tact::uninstall`] removes the files. An uninstall also owes the
//! store data only that build used, the game's entry in Battle.net's
//! registry, and its addon ledger.

use std::path::{Path, PathBuf};

use crate::buildinfo::BuildInfo;
use crate::net::Http;
use crate::paths::Layout;
use crate::product::ProductCode;
use crate::tact::{productdb, reclaim, uninstall};

/// What an uninstall did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub paths: Vec<PathBuf>,
    /// Bytes the deleted folders and files held.
    pub bytes: u64,
    /// Bytes the reclaim freed in the shared store.
    pub reclaimed: u64,
    /// Why the addon ledger stayed, when it did: a reinstall then reports
    /// its addons as installed.
    pub ledger_left: Option<String>,
}

/// Plan freeing the store data only `code`'s build uses, unless the whole
/// store goes anyway. Before the uninstall: the row it removes names the build.
///
/// An error skips the reclaim, not the uninstall, which is still exactly what
/// was asked for.
pub async fn plan_reclaim(
    http: &Http,
    install: &Path,
    code: &ProductCode,
    plan: &uninstall::Plan,
) -> Option<Result<reclaim::Reclaim, String>> {
    if plan.is_whole_install() || !plan.has_row {
        return None;
    }
    use crate::error::chain;
    let departing = BuildInfo::load(install.join(".build.info"))
        .map_err(|e| chain(&e))
        .and_then(|info| reclaim::Build::installed(&info, code).map_err(|e| chain(&e)));
    Some(match departing {
        Ok(build) => reclaim::plan(http, install, &build).await.map_err(|e| chain(&e)),
        Err(e) => Err(e),
    })
}

/// Carry out `plan` for `code` in `install`, then `reclaim`, then forget the
/// game in Battle.net's registry and, with a `data_dir`, its addon ledger.
///
/// Refuses while anything runs in the prefix. `install` need not be the
/// product's own: a move can leave a copy in another library, and the
/// products left there keep that library's path.
pub fn execute(
    layout: &Layout,
    install: &Path,
    code: &ProductCode,
    plan: &uninstall::Plan,
    reclaim: Option<&reclaim::Reclaim>,
    data_dir: Option<&Path>,
    on_copied: impl FnMut(u64),
) -> Result<Removed, RemovalError> {
    if let Some(process) = crate::preflight::scan(layout).first() {
        return Err(RemovalError::Busy(process.name.clone()));
    }
    let windows_path = layout
        .libraries()
        .all()
        .iter()
        .find(|library| layout.wow_install_in(library) == install)
        .map_or_else(|| layout.windows_wow_path(code), crate::library::Library::windows_wow_path);
    let addons_dir = plan.flavor_dir.as_ref().map(|dir| dir.join("Interface").join("AddOns"));

    tracing::info!("uninstalling {} from {}", code.as_str(), install.display());
    let removed = uninstall::execute(install, code, plan, &windows_path)?;
    let reclaimed = match reclaim {
        Some(reclaim) => reclaim::execute(install, reclaim, on_copied)?,
        None => 0,
    };
    productdb::unregister(&layout.agent_dir(), code.as_str())?;
    let ledger_left = addons_dir
        .zip(data_dir)
        .and_then(|(addons_dir, data_dir)| crate::addons::manage::forget_ledger(data_dir, code, &addons_dir).err())
        .map(|e| e.to_string());
    if let Some(e) = &ledger_left {
        tracing::warn!("the addon ledger for {} stayed after the uninstall: {e}", code.as_str());
    }
    tracing::info!("uninstalled {}: {} B removed, {reclaimed} B reclaimed", code.as_str(), removed.bytes);
    Ok(Removed { paths: removed.paths, bytes: removed.bytes, reclaimed, ledger_left })
}

#[derive(Debug, thiserror::Error)]
pub enum RemovalError {
    #[error("close {0} first, the game files are in use")]
    Busy(String),

    #[error(transparent)]
    Uninstall(#[from] uninstall::UninstallError),

    #[error(transparent)]
    Reclaim(#[from] reclaim::ReclaimError),

    #[error(transparent)]
    ProductDb(#[from] productdb::ProductDbError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::WINDOWS_WOW_PATH;
    use crate::tact::productdb::ProductInstall;

    const GAMES: [(ProductCode, &str); 2] = [(ProductCode::Retail, "_retail_"), (ProductCode::ClassicEra, "_classic_era_")];

    /// Retail and Classic Era in one install, both in Agent's registry.
    fn two_games(root: &Path) -> Layout {
        let layout = Layout::with_root(root.join("Blizzard"));
        let install = layout.wow_install(&ProductCode::Retail);
        std::fs::create_dir_all(install.join("Data/data")).unwrap();
        let mut info = BuildInfo::with_default_schema();
        for (code, flavor) in &GAMES {
            std::fs::create_dir_all(install.join(flavor)).unwrap();
            std::fs::write(install.join(flavor).join("Wow.exe"), b"exe").unwrap();
            info.set_product(code, &[("Branch", "eu"), ("Active", "1"), ("Version", "1.0.0.1")]).unwrap();
        }
        info.save(install.join(".build.info")).unwrap();
        let records: Vec<ProductInstall> = GAMES
            .iter()
            .map(|(code, flavor)| ProductInstall::from_build_info(&info, code, flavor, WINDOWS_WOW_PATH).unwrap())
            .collect();
        std::fs::create_dir_all(layout.agent_dir()).unwrap();
        std::fs::write(layout.agent_dir().join("product.db"), productdb::encode(&records)).unwrap();
        layout
    }

    fn uninstall_era(layout: &Layout, data_dir: Option<&Path>) -> Removed {
        let code = ProductCode::ClassicEra;
        let install = layout.wow_install(&code);
        let plan = uninstall::plan(&install, &code).unwrap();
        execute(layout, &install, &code, &plan, None, data_dir, |_| {}).unwrap()
    }

    #[test]
    fn uninstall_forgets_the_game_in_battle_nets_registry() {
        let dir = tempfile::tempdir().unwrap();
        let layout = two_games(dir.path());

        uninstall_era(&layout, None);

        let registered = productdb::read(&layout.agent_dir().join("product.db")).unwrap();
        let products: Vec<&str> = registered.iter().map(|i| i.product.as_str()).collect();
        assert_eq!(products, ["wow"]);
    }

    #[test]
    fn uninstall_drops_the_games_addon_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let layout = two_games(dir.path());
        let data_dir = dir.path().join("data");
        let addons_dir = layout.wow_install(&ProductCode::ClassicEra).join("_classic_era_/Interface/AddOns");
        let ledger = crate::addons::manage::ledger_path(&data_dir, &addons_dir, &ProductCode::ClassicEra);
        std::fs::create_dir_all(ledger.parent().unwrap()).unwrap();
        std::fs::write(&ledger, "").unwrap();

        let removed = uninstall_era(&layout, Some(&data_dir));

        assert_eq!(removed.ledger_left, None);
        assert!(!ledger.exists());
    }
}

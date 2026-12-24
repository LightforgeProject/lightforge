//! One function per command, grouped the way `--help` reads.

use crate::*;

pub(crate) mod info;
pub(crate) mod proton;
pub(crate) mod battlenet;
pub(crate) mod play;
pub(crate) mod download;
pub(crate) mod account;
pub(crate) mod addons;
pub(crate) mod standalone;
pub(crate) mod storage;
pub(crate) mod inspect;

impl Ctx {
    /// `--region`, else the region the game logs into, else the configured
    /// one: what the GUI checks and updates against (GlitchTip #46).
    pub(crate) fn region_for(&self, code: &ProductCode, flag: Option<Region>) -> Region {
        flag.unwrap_or_else(|| lightforge_core::portal::build_region(&self.layout, code, self.config.region))
    }
}

/// Clap's check on every product code argument: a custom code becomes a
/// folder name, so it is held to the same rule as one in the config.
pub(crate) fn product_code(code: &str) -> Result<ProductCode, String> {
    match lightforge_core::product::is_well_formed(code) {
        true => Ok(ProductCode::from(code.to_owned())),
        false => Err("a product code is letters, digits and `_` only, e.g. `wow_classic`".to_owned()),
    }
}

/// The install a store-level command (`verify`, `reindex`, `product-db`)
/// works on without `--path`: the default library's.
pub(crate) fn default_install(layout: &Layout) -> std::path::PathBuf {
    layout
        .default_library()
        .map(|library| layout.wow_install_in(library))
        .unwrap_or_else(|| layout.games_root().join(lightforge_core::paths::WOW_DIR))
}

/// The settings as a run from here honours them. Battle.net stays in the
/// background only beside a running GUI, the one thing that closes it again:
/// without one, a client left in the tray stays there.
pub(crate) fn beside_gui(mut config: Config, dirs: &AppDirs) -> Config {
    config.battle_net_in_background &= dirs.gui_running();
    config
}

/// A pre-flight that closed the GUI's background client leaves word for it to
/// start one again, as the GUI's own pre-flights do.
pub(crate) fn owe_gui_client(config: &Config, dirs: &AppDirs, report: &lightforge_core::preflight::Report) {
    use lightforge_core::preflight::ProcKind;

    let closed = report.processes.iter().any(|outcome| outcome.process.kind == ProcKind::BattleNet);
    if !config.battle_net_in_background || !closed {
        return;
    }
    let owed = dirs.instance_file("owed");
    if let Err(e) = std::fs::write(&owed, "") {
        eprintln!("warning: Lightforge will not start Battle.net again by itself: {}: {e}", owed.display());
    }
}

/// Render what a pre-flight pass did, one aligned line per fact.
pub(crate) fn print_preflight(report: &lightforge_core::preflight::Report) {
    use lightforge_core::preflight::Disposition;

    if report.processes.is_empty() {
        println!("processes       none running");
    }
    for outcome in &report.processes {
        let how = match outcome.disposition {
            Disposition::Wineserver => "wineserver -k",
            Disposition::Terminated => "SIGTERM",
            Disposition::Killed => "SIGKILL",
            Disposition::Survived => "SURVIVED",
        };
        println!(
            "processes       {:<24} pid {:<8} {how}",
            outcome.process.name, outcome.process.pid
        );
    }

    for (label, bytes) in [
        ("agent cache", report.agent_cache_removed),
        ("staging", report.staging_removed),
    ] {
        match bytes {
            Some(n) => println!("{label:<15} removed, {:.0} MB reclaimed", n as f64 / 1_048_576.0),
            None => println!("{label:<15} absent"),
        }
    }

    for config in &report.configs {
        println!("config          re-applied {}", config.display());
    }
    if report.download_paused {
        println!("download        paused for the session");
    }

    // Last: where the time went (a scan is about 2 ms, a signal grace 5 s).
    for timing in &report.timings {
        println!("timing          {:<18} {:>6} ms", timing.stage, timing.took.as_millis());
    }
}

/// Say so when the build about to run is older than the one that built the
/// prefix every product shares.
///
/// A line on stderr, not a refusal: `--proton` is how one tries an older build.
pub(crate) fn warn_on_downgrade(layout: &Layout, build: &lightforge_core::proton::ProtonRelease) {
    use lightforge_core::proton;

    let built_by = proton::prefix_build(&layout.compat_data());
    if let proton::PrefixFit::Older { built_by } =
        proton::prefix_fit(&build.version, built_by.as_deref())
    {
        eprintln!(
            "warning: {} is older than {built_by}, which last upgraded this prefix.\n\
             \x20        Proton migrates a prefix forward only; the shared prefix may not \
             survive it.",
            build.version,
        );
    }
}

/// [`lightforge_core::launch::prefix_runner`], saying how to get a build
/// when there is none.
pub(crate) fn proton_runner(
    layout: &Layout,
    dirs: &AppDirs,
    version: Option<&str>,
) -> Result<(lightforge_core::prefix::ProtonRunner, lightforge_core::proton::ProtonRelease)> {
    use lightforge_core::launch::{prefix_runner, LaunchError};

    match prefix_runner(layout, dirs, version) {
        Err(e @ LaunchError::NoProton) => anyhow::bail!("{e}: run `lightforge proton-install`"),
        found => Ok(found?),
    }
}

pub(crate) fn truncate(text: &str, width: usize) -> String {
    match text.chars().count() > width {
        true => format!("{}…", text.chars().take(width - 1).collect::<String>()),
        false => text.to_owned(),
    }
}

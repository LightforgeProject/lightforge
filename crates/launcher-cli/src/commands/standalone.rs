//! `verify` and `uninstall` for a game with a folder of its own
//! ([`lightforge_core::standalone`]), and `download` for one of plain files.

use std::time::Instant;

use lightforge_core::net::Http;
use lightforge_core::standalone::{self, Standalone};
use lightforge_core::buildinfo::COL_BUILD_KEY;
use lightforge_core::tact::version;
use lightforge_core::tact::download::{Cancel, Options, RateLimit};
use lightforge_core::storage;

use crate::*;

const MIB: f64 = 1024.0 * 1024.0;

// Mostly flags, as `download::download`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn download(ctx: &Ctx, game: &Standalone, dest: Option<PathBuf>, code: &ProductCode, region: Region, locale: &str, concurrency: usize, dry_run: bool) -> Result<()> {
    let dest = install_dir(ctx, dest, code)?;
    let http = Http::new()?;
    let build = standalone::latest(&http, code, region, locale).await?;
    println!("build           {}", build.remote.versions_name);
    println!("install         {}", dest.display());
    println!("files           {}, {:.1} MiB", build.files, build.bytes as f64 / MIB);
    if dry_run {
        println!("\n--dry-run: nothing fetched");
        return Ok(());
    }

    not_running(&ctx.layout, game)?;
    let needed = build.bytes.saturating_sub(game.plan_removal(&dest).bytes);
    let free = storage::disk(&dest)?.free;
    if free < needed {
        anyhow::bail!("{:.0} MiB more are needed at {}, {:.0} are free", needed as f64 / MIB, dest.display(), free as f64 / MIB);
    }

    let options = Options {
        concurrency,
        limit: RateLimit::new(ctx.config.download_limit_bytes()),
        ..Options::default()
    };
    let started = Instant::now();
    let mut last_line = Instant::now();
    let (mut files, mut bytes) = (0usize, 0u64);
    let report = standalone::install(&http, &dest, code, &build, &options, &Cancel::new(), |arrived| {
        files += usize::from(arrived.file.is_some());
        bytes += arrived.bytes;
        if last_line.elapsed().as_secs() >= 2 {
            last_line = Instant::now();
            println!("  {files} files, {:.1} MiB", bytes as f64 / MIB);
        }
    })
    .await?;

    println!(
        "fetched         {files} files, {:.1} MiB in {:.1}s, {} already right",
        bytes as f64 / MIB,
        started.elapsed().as_secs_f64(),
        report.unchanged
    );
    for (path, reason) in report.failed.iter().take(10) {
        eprintln!("  FAILED {path}: {reason}");
    }
    if !report.is_complete() {
        anyhow::bail!("{} of {} files failed: run this again, what is there is kept", report.failed.len(), build.files);
    }
    println!("\ninstalled       {} {}", game.folder, build.remote.versions_name);
    Ok(())
}

/// What `update_on_play` does for a game of its own. Unreachable version
/// service: the installed build starts.
pub(crate) async fn update_before_play(ctx: &Ctx, game: &Standalone, code: &ProductCode) -> Result<()> {
    let info = BuildInfo::load(install_dir(ctx, None, code)?.join(".build.info"))
        .with_context(|| format!("{} is not installed: run `lightforge download --product {code}`", game.folder))?;
    let region = ctx.region_for(code, None);
    let versions = match version::versions(&Http::new()?, region, code.as_str()).await {
        Ok(versions) => versions,
        Err(e) => {
            eprintln!("warning: not checking for an update: {}", lightforge_core::error::chain(&e));
            return Ok(());
        }
    };
    let current = version::for_region(&versions, region, |v| &v.region);
    if current.is_none_or(|v| info.get(code, COL_BUILD_KEY).is_ok_and(|key| key == v.build_config)) {
        println!("game            up to date");
        return Ok(());
    }
    let locale = ctx.config.locale_for(code);
    download(ctx, game, None, code, region, locale, Options::default().concurrency, false).await
}

pub(crate) async fn verify(ctx: Ctx, path: Option<PathBuf>, code: &ProductCode, deep: bool, repair: bool, all: bool) -> Result<()> {
    let Some(game) = standalone::of(code) else {
        anyhow::bail!("{code} shares one store with the other World of Warcraft games: leave --product out");
    };
    let region = ctx.region_for(code, None);
    let broken = needs_repair(&ctx, path.clone(), code, region, all).await?;
    if game.store {
        if broken {
            println!("\n`lightforge download --product {code}` fetches these again.\n");
        }
        let install = path.or_else(|| ctx.layout.standalone_install(code));
        return super::storage::verify(ctx, install, deep, repair, all);
    }
    match (broken, repair) {
        (false, _) => Ok(()),
        (true, false) => {
            println!("\nRun again with --repair to fetch these again.");
            Ok(())
        }
        (true, true) => {
            let locale = ctx.config.locale_for(code);
            download(&ctx, game, path, code, region, locale, 32, false).await
        }
    }
}

async fn needs_repair(ctx: &Ctx, path: Option<PathBuf>, code: &ProductCode, region: Region, all: bool) -> Result<bool> {
    let dest = install_dir(ctx, path, code)?;
    let check = standalone::verify(&Http::new()?, &dest, code, region).await?;
    println!("install         {}", dest.display());
    println!("game files      {} checked", check.files);
    if check.is_healthy() {
        println!("\nhealthy: every one is there and matches its checksum");
        return Ok(false);
    }
    println!("missing         {}", check.missing.len());
    println!("damaged         {}", check.damaged.len());
    let shown = if all { usize::MAX } else { 10 };
    for path in check.missing.iter().chain(&check.damaged).take(shown) {
        println!("  {path}");
    }
    Ok(true)
}

pub(crate) fn uninstall(ctx: &Ctx, game: &Standalone, path: Option<PathBuf>, code: &ProductCode, yes: bool) -> Result<()> {
    // The game's own folder may hold an unfinished download. Any other has to
    // say that it is this game.
    if let Some(path) = &path {
        let info = BuildInfo::load(path.join(".build.info"))?;
        info.row(code).with_context(|| format!("{} is not an install of {code}", path.display()))?;
    }
    let dest = install_dir(ctx, path, code)?;
    let removal = game.plan_removal(&dest);
    println!("install         {}", dest.display());
    if removal.paths.is_empty() {
        println!("\nnothing to remove: {} is not installed here", game.folder);
        return Ok(());
    }
    println!("\nwould delete:");
    for path in &removal.paths {
        println!("  {}", path.display());
    }
    println!("\nfrees           {:.1} MiB", removal.bytes as f64 / MIB);
    if !yes {
        println!("\nnothing deleted. Re-run with --yes to go ahead.");
        return Ok(());
    }
    not_running(&ctx.layout, game)?;
    standalone::remove(&dest, &removal)?;
    println!("\ndeleted");
    Ok(())
}

fn install_dir(ctx: &Ctx, given: Option<PathBuf>, code: &ProductCode) -> Result<PathBuf> {
    match given {
        Some(path) => std::path::absolute(&path).with_context(|| format!("reading {}", path.display())),
        None => ctx.layout.standalone_install(code).with_context(|| format!("{code} has no folder of its own")),
    }
}

pub(crate) fn not_running(layout: &Layout, game: &Standalone) -> Result<()> {
    match game.running(layout) {
        Some(running) => anyhow::bail!("{} is running (pid {}): close it first", game.folder, running.pid),
        None => Ok(()),
    }
}

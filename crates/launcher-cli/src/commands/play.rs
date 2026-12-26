//! Starting a game, and the pre-flight in front of it.

use super::{beside_gui, owe_gui_client, print_preflight, proton_runner, warn_on_downgrade};
use crate::*;

pub(crate) async fn play(
    ctx: Ctx,
    code: ProductCode,
    proton: Option<String>,
    dry_run: bool,
    signed_in: bool,
    wow_account: Option<String>,
) -> Result<()> {
    use lightforge_core::backup;
    use lightforge_core::launch::{DirectLaunch, LaunchError};
    use lightforge_core::preflight::{NoDownloads, Preflight};

    let standalone = lightforge_core::standalone::of(&code);
    if let Some(game) = standalone {
        if wow_account.is_some() {
            anyhow::bail!("--wow-account is for World of Warcraft only");
        }
        if ctx.config.update_on_play && !dry_run && !game.store {
            super::standalone::update_before_play(&ctx, game, &code).await?;
        }
    }

    let Ctx { layout, config, dirs } = ctx;
    let config = beside_gui(config, &dirs);
    // Before the plan: it picks the build the update leaves behind.
    if config.update_on_play && !dry_run && standalone.is_none_or(|game| game.store) {
        update_game(&config, &layout, &code).await?;
        if config.addon_manager && standalone.is_none() {
            super::addons::addon_pass_before_play(&config, &layout, &dirs, &code).await;
        }
    }
    let mut launch = match DirectLaunch::plan(&config, &layout, &dirs, &code, proton.as_deref()) {
        Err(e @ LaunchError::NoProton) => anyhow::bail!("{e}: run `lightforge proton-install`"),
        planned => planned?,
    };

    println!("using {} ({})", launch.build.version, launch.build.path.display());
    warn_on_downgrade(&layout, &launch.build);
    println!("running {}", launch.exe.display());
    if !launch.wrappers.is_empty() {
        let names: Vec<String> = launch.wrappers.iter().map(|w| w.display().to_string()).collect();
        println!("through  {}", names.join(" "));
    }
    if lightforge_core::launch_options::script(&launch.launch_options).is_some() {
        println!("options  {}", launch.launch_options.trim());
    }
    if dry_run {
        return Ok(());
    }

    let report = Preflight::for_launch(&config, true)
        .run(&launch.runner, &layout, Some(&code), &mut NoDownloads)
        .context("pre-flight cleanup")?;
    print_preflight(&report);
    owe_gui_client(&config, &dirs, &report);

    // Never fatal, as in the GUI: the first launch on a new build gets one.
    // Only World of Warcraft keeps its settings where a backup looks.
    if standalone.is_none() {
        match backup::Plan::for_product(&layout, &dirs, &code, config.backup_keep).before_launch() {
            Ok(Some(taken)) => println!("backup          {}", taken.path.display()),
            Ok(None) => {}
            Err(e) => eprintln!("warning: settings not backed up: {}", lightforge_core::error::chain(&e)),
        }
    }

    let game = launch.exe.clone();
    // The one picked on the play card, unless another was asked for.
    let picked = config.product(&code).and_then(|p| p.profile.wow_account.as_ref()).map(ToString::to_string);
    let wow_account = wow_account.or(picked);
    let handoff = match signed_in {
        true if standalone.is_some() => {
            Some(super::account::hand_over_other(&mut launch, &layout, &config, &dirs, &code).await?)
        }
        true => Some(super::account::hand_over(&mut launch, &layout, &dirs, &code, wow_account.as_deref()).await?),
        false => None,
    };
    let started = std::time::SystemTime::now();
    let status = launch.command().status().context("launching the game")?;
    drop(handoff);
    if signed_in && lightforge_bnet::launch::was_refused(&game, started) {
        eprintln!("warning: the game did not accept the sign-in and asked for its own");
    }
    match status.code() {
        Some(0) | None => println!("exited"),
        Some(code) => println!("exited with code {code}"),
    }
    Ok(())
}

/// Bring an installed game up to the build its login region serves, as the
/// GUI's Update button does. Unreachable version service: the installed build
/// starts, as PLAY does offline.
async fn update_game(config: &Config, layout: &Layout, code: &ProductCode) -> Result<()> {
    use lightforge_core::net::Http;
    use lightforge_core::preflight::{self, ProcKind};
    use lightforge_core::state::Local;
    use lightforge_core::tact::download::Cancel;
    use lightforge_core::tact::install::{self, Event, Options as InstallOptions};
    use lightforge_core::tact::version::{self, Status};
    use std::time::{Duration, Instant};

    // Not installed is the launch plan's to report.
    let local = Local::inspect(layout, code);
    if !local.is_installed() {
        return Ok(());
    }
    let region = lightforge_core::portal::build_region(layout, code, config.region);
    let http = Http::new()?;
    let versions = match version::versions(&http, region, code.as_str()).await {
        Ok(versions) => versions,
        Err(e) => {
            eprintln!("warning: not checking for an update: {}", lightforge_core::error::chain(&e));
            return Ok(());
        }
    };
    let Some(remote) = version::for_region(&versions, region, |v| &v.region) else {
        return Ok(());
    };
    let Status::Behind { local_version, remote_version, .. } =
        Status::compare(local.build_key.as_deref(), local.version.as_deref(), remote)
    else {
        println!("game            up to date");
        return Ok(());
    };

    // Agent writes this same store, and beside it a download can corrupt both
    // (GlitchTip #41). The GUI waits for it to close; nobody waits here.
    if preflight::scan(layout).iter().any(|p| matches!(p.kind, ProcKind::BattleNet | ProcKind::Agent)) {
        anyhow::bail!("{code} needs an update, but Battle.net is running in the prefix and writes the same files: close it and run this again");
    }

    println!("update          {} -> {remote_version}", local_version.as_deref().unwrap_or("unknown"));
    let options = InstallOptions::for_managed(layout, config, code, region);

    let mut last = Instant::now();
    let on_event = move |event: Event| match event {
        Event::Planned { bytes, .. } => println!("fetching        {:.2} GiB", bytes as f64 / 1024f64.powi(3)),
        Event::Progress(p) if last.elapsed() >= Duration::from_secs(5) => {
            last = Instant::now();
            println!("  {:>5.1}%", p.fraction() * 100.0);
        }
        _ => {}
    };
    let summary = install::run(&http, &layout.game_install(code), code, &options, &Cancel::new(), on_event)
        .await
        .with_context(|| format!("updating {code}"))?;
    if !summary.complete {
        anyhow::bail!("the update of {code} did not finish, run this again to continue: {}", summary.reasons.join("; "));
    }
    println!("updated         {}", summary.version.as_deref().unwrap_or(&remote_version));
    Ok(())
}

pub(crate) fn preflight(ctx: Ctx, proton: Option<String>, code: Option<ProductCode>, dry_run: bool, grace: u64) -> Result<()> {
    let Ctx { layout, config, dirs } = ctx;
    let config = beside_gui(config, &dirs);
    use lightforge_core::preflight::{self, NoDownloads, Preflight};

    if dry_run {
        let found = preflight::scan(&layout);
        if found.is_empty() {
            println!("processes       none in {}", layout.prefix().display());
        }
        for proc in &found {
            println!("would signal    {:<24} pid {}  {:?}", proc.name, proc.pid, proc.kind);
        }
        for dir in [layout.agent_cache_dir(), layout.battle_net_staging()] {
            if dir.is_dir() {
                println!("would delete    {}", dir.display());
            }
        }
        return Ok(());
    }

    let (runner, build) = proton_runner(&layout, &dirs, proton.as_deref())?;
    println!("using {} ({})", build.version, build.path.display());

    // A cleanup: the client goes too, whatever a launch would keep.
    let report = Preflight::for_launch(&config, false)
        .keeping_client(false)
        .with_grace(std::time::Duration::from_secs(grace))
        .run(&runner, &layout, code.as_ref(), &mut NoDownloads)
        .context("pre-flight cleanup")?;
    print_preflight(&report);
    owe_gui_client(&config, &dirs, &report);
    Ok(())
}

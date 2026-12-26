//! Starting games: directly, through Battle.net, and the pre-flight before both.

use lightforge_bnet::site::GameAccount;
use lightforge_bnet::{launch, Token};
use lightforge_core::launch::DirectLaunch;
use lightforge_core::product::WowAccount;
use lightforge_core::standalone;

use super::*;

/// Everything that must be settled before a launch: no stale processes in the
/// prefix, no transfer mid-flight.
///
/// Split from the launch: seconds against a whole session. The spawn hands
/// the returned [`Cleared`] to [`hold_for_spawn`].
pub async fn preflight(
    config: Config,
    layout: Layout,
    code: ProductCode,
    downloads: SharedDownloads,
    runs: Runs,
) -> Result<Cleared, Problem> {
    tokio::task::spawn_blocking(move || -> Result<_, Problem> {
        // The launch's own build, or the shared prefix gets upgraded in between.
        let runner = runner_for(&config, &layout, &code, runs)?;
        let mut guard = downloads;
        let started = Instant::now();
        tracing::info!("preflight for {} ({runs:?})", code.as_str());
        let prefix = hold_prefix();
        let report = clear(&config, &runner, &layout, &code, runs, &mut guard)?;
        // The stage timings say where a launch that feels stuck sits.
        tracing::info!(
            "preflight done in {} ms, {} process(es) found: {}",
            started.elapsed().as_millis(),
            report.processes.len(),
            report.timings.iter().map(|t| format!("{} {} ms", t.stage, t.took.as_millis())).collect::<Vec<_>>().join(", "),
        );
        crate::trace::mark(format!(
            "preflight: {} ms total, {} process(es)",
            started.elapsed().as_millis(),
            report.processes.len()
        ));
        for timing in &report.timings {
            crate::trace::mark(format!(
                "preflight:   {:>6} ms  {}",
                timing.took.as_millis(),
                timing.stage
            ));
        }
        Ok(prefix.cleared())
    })
    .await
    .map_err(|e| Problem::of(&e))?
}

/// Pre-flight's sweep, run with the prefix held.
fn clear(
    config: &Config,
    runner: &lightforge_core::prefix::ProtonRunner,
    layout: &Layout,
    code: &ProductCode,
    runs: Runs,
    downloads: &mut SharedDownloads,
) -> Result<lightforge_core::preflight::Report, Problem> {
    prefix().preflights.fetch_add(1, Ordering::SeqCst);
    let report = Preflight::for_launch(config, runs != Runs::BattleNet)
        .run(runner, layout, Some(code), downloads)
        .map_err(|e| Problem::of(&e))?;
    // Closed for a game under another build: it comes back after.
    if runs != Runs::BattleNet
        && config.battle_net_in_background
        && report.processes.iter().any(|o| o.process.kind == lightforge_core::preflight::ProcKind::BattleNet)
    {
        owe_client();
    }
    Ok(report)
}

/// Hold the prefix for the spawn `cleared` was for, with the downloads its
/// pre-flight paused. Anyone who held it since may have started or stopped
/// something there, so the sweep runs again.
fn hold_for_spawn(
    config: &Config,
    layout: &Layout,
    code: &ProductCode,
    runs: Runs,
    (cleared, mut downloads): (Cleared, SharedDownloads),
) -> Result<std::sync::MutexGuard<'static, PrefixState>, Problem> {
    let prefix = hold_prefix();
    if !prefix.follows(cleared) {
        tracing::info!("the prefix was used after pre-flight for {}; clearing it again", code.as_str());
        clear(config, &runner_for(config, layout, code, runs)?, layout, code, runs, &mut downloads)?;
    }
    Ok(prefix)
}

/// How long the game itself gets to appear in the prefix before the watch
/// gives up and falls back to waiting on the whole process tree.
///
/// Generous: a cold start on a hard drive compiling pipelines still counts.
pub(crate) const GAME_APPEAR_WITHIN: Duration = Duration::from_secs(180);

/// How often the prefix is re-scanned while waiting for the game (about 2 ms a scan).
pub(crate) const WATCH_POLL: Duration = Duration::from_millis(500);

/// How often it is re-scanned once the game is up, where no pidfd can be
/// had: the delay before PLAY returns.
pub(crate) const EXIT_POLL: Duration = Duration::from_millis(150);

/// The first launch on a new build gets a settings backup first.
///
/// Never fatal, unlike the one before an addon update.
pub(crate) fn back_up_before_launch(layout: &Layout, code: &ProductCode) {
    let Ok(dirs) = AppDirs::discover() else { return };
    match settings_backup(layout, &dirs, code).before_launch() {
        Ok(Some(taken)) => crate::trace::mark(format!("launch: settings backed up to {}", taken.path.display())),
        Ok(None) => {}
        Err(e) => tracing::warn!("could not back up settings before launch: {}", chain(&e)),
    }
}

/// Who a direct launch signs in as.
#[derive(Debug, Clone)]
pub enum Login {
    Wow(WowAccount),
    /// The one account a standalone game has.
    Standalone,
}

/// [`Login`] with the token for one start.
enum SignIn {
    Wow(WowAccount, Token),
    Standalone(GameAccount, Token),
}

/// What came of a direct launch.
#[derive(Debug, Clone)]
pub enum Started {
    /// The game is up; [`await_game_exit`] watches the rest of its session.
    /// `generation` is this launch's count in [`PrefixState::launches`].
    /// `not_signed_in` is why the game shows its own login after all.
    Up { game: GameProcess, generation: u64, slot: u8, not_signed_in: Option<String> },
    /// It ended before it was ever seen, with this to say.
    Over(String),
}

/// Start the game, returning once *the game* is in the process table.
///
/// The exe is watched by name: the game is not reliably a descendant of the
/// Proton child. If it never appears, the child's exit status is reported.
///
/// `slot` 1 is the main client; a higher one is a multi-box client with a
/// config of its own. `runs` is [`Runs::Game`] or, beside a client already
/// up, [`Runs::Beside`], as its pre-flight was. Without its sign-in World of
/// Warcraft still starts, to its own login screen; a standalone game has none.
pub async fn start_game(
    config: Config,
    layout: Layout,
    code: ProductCode,
    slot: u8,
    runs: Runs,
    login: Option<Login>,
    cleared: (Cleared, SharedDownloads),
) -> Result<Started, Problem> {
    let login = match login {
        Some(Login::Wow(account)) => Some(super::wow_token().await.map(|token| SignIn::Wow(account, token))),
        Some(Login::Standalone) => {
            let (account, token) = super::standalone_login(&code, config.region).await?;
            Some(Ok(SignIn::Standalone(account, token)))
        }
        None => None,
    };
    let standalone = standalone::of(&code);
    off_runtime("game-start", move || -> Result<_, Problem> {
        let dirs = AppDirs::discover().map_err(|e| Problem::of(&e))?;
        let pin = runs.pin(&config, &layout, &code);
        let mut planned =
            DirectLaunch::plan(&config, &layout, &dirs, &code, pin.as_deref()).map_err(|e| Problem::of(&e))?;
        if slot > 1 {
            planned.args = lightforge_core::multibox::prepare(&layout.wtf_dir(&code), slot).map_err(|e| Problem::of(&e))?;
        }
        if standalone.is_none() {
            back_up_before_launch(&layout, &code);
        }
        let exe = planned.exe.clone();
        // Held until the game is up, by when the helper has read it.
        let (_handoff, not_signed_in) = match login.map(|login| {
            let helper = launch::helper(dirs.data_dir())?;
            match login? {
                SignIn::Wow(account, token) => launch::sign_in(&mut planned, helper, &layout, &code, &account, &token),
                SignIn::Standalone(account, token) => {
                    launch::sign_in_other(&mut planned, helper, &layout, &code, &account, config.locale_for(&code), &token)
                }
            }
        }) {
            None => (None, None),
            Some(Ok(handoff)) => (Some(handoff), None),
            Some(Err(e)) if standalone.is_some() => return Err(Problem::of(&e)),
            Some(Err(e)) => (None, Some(Problem::of(&e).message)),
        };
        let mut launch = planned.command();

        let mut prefix = hold_for_spawn(&config, &layout, &code, runs, cleared)?;
        prefix.launches += 1;
        let generation = prefix.launches;

        // What the prefix held before the click, so a session already running
        // under another launcher is not mistaken for this one's.
        let before = lightforge_core::preflight::games_running(&layout);
        // The whole command, environment included: what to reproduce a launch
        // by hand with.
        tracing::info!("launching {}: {launch:?}", code.as_str());
        let mut child = launch.spawn().map_err(|e| Problem::of(&e))?;
        drop(prefix);
        crate::trace::mark(format!("launch: spawned {}", exe.display()));
        let session = Instant::now();

        let watch = match standalone {
            Some(game) => Some(game.process().to_owned()),
            None => exe.file_name().map(|n| n.to_string_lossy().into_owned()),
        };
        let Some(watch) = watch else {
            return reap(child).map(Started::Over);
        };

        match watch_for(&layout, &before, &watch, &mut child)? {
            Watched::Running(pid) => {
                crate::trace::mark(format!("launch: {watch} is up (pid {pid})"));
                tracing::info!("{watch} is up (pid {pid}) after {:.1}s", session.elapsed().as_secs_f64());
                // Not waited on for the session: Proton's `steam.exe` waits
                // for every process in the prefix, which held PLAY for tens
                // of seconds, and outlived the game by nine on a measured one.
                reap_later(child);
                Ok(Started::Up { game: GameProcess { pid, name: watch }, generation, slot, not_signed_in })
            }
            // Either the game was never recognisable or it went down with the
            // tree. Both make the child's own status the honest answer.
            Watched::TreeExited(status) => {
                tracing::warn!(
                    "Proton exited ({status}) after {:.1}s before {watch} was seen",
                    session.elapsed().as_secs_f64()
                );
                Ok(Started::Over(format!("game exited ({status})")))
            }
            Watched::NeverAppeared => {
                tracing::warn!("{watch} never appeared within {GAME_APPEAR_WITHIN:?}; waiting on Proton");
                reap(child).map(Started::Over)
            }
        }
    })
    .await?
}

/// What [`watch_for`] saw.
pub(crate) enum Watched {
    /// The spawned executable is in the process table, with this pid.
    Running(u32),
    /// The Proton child exited before anything was recognised.
    TreeExited(std::process::ExitStatus),
    /// Nothing by that name appeared inside [`GAME_APPEAR_WITHIN`].
    NeverAppeared,
}

/// Watch the prefix for the executable that was just spawned.
///
/// By file name: the game is not reliably a descendant of our child.
pub(crate) fn watch_for(
    layout: &Layout,
    before: &[GameProcess],
    exe: &str,
    child: &mut std::process::Child,
) -> Result<Watched, String> {
    let known: HashSet<u32> = before.iter().map(|p| p.pid).collect();
    let deadline = Instant::now() + GAME_APPEAR_WITHIN;

    loop {
        if let Some(found) = lightforge_core::preflight::games_running(layout)
            .into_iter()
            .find(|p| !known.contains(&p.pid) && p.name.eq_ignore_ascii_case(exe))
        {
            return Ok(Watched::Running(found.pid));
        }
        // After the scan, so a game that came and went is still seen.
        match child.try_wait().map_err(|e| chain(&e))? {
            Some(status) => return Ok(Watched::TreeExited(status)),
            None if Instant::now() >= deadline => return Ok(Watched::NeverAppeared),
            None => std::thread::sleep(WATCH_POLL),
        }
    }
}

/// Put the prefix to rest once a direct launch is over.
///
/// Only when no Battle.net or game of its is using it. Best effort: the next
/// pre-flight does the same work.
pub(crate) fn settle(
    layout: &Layout,
    runner: &lightforge_core::prefix::ProtonRunner,
    generation: u64,
) {
    use lightforge_core::preflight;

    let prefix = hold_prefix();
    // A newer launch owns the prefix; by counter, since a scan cannot see it yet.
    if prefix.launches != generation {
        crate::trace::mark("launch: a newer session owns the prefix, leaving it alone");
        return;
    }
    if preflight::client_running(layout) || !preflight::games_running(layout).is_empty() {
        crate::trace::mark("launch: something is still in the prefix, leaving it alone");
        return;
    }
    let started = Instant::now();
    let outcome = runner.wineserver_kill();
    // Microseconds: a missing `wineserver` returns as fast as a quiet prefix.
    crate::trace::mark(format!(
        "launch: prefix settled in {} us{}",
        started.elapsed().as_micros(),
        match &outcome {
            Ok(()) => String::new(),
            Err(e) => format!(" (failed: {})", chain(e)),
        }
    ));
}

/// Wait the Proton child out and report what it said, the old contract, kept
/// for the launches where nothing better is knowable.
pub(crate) fn reap(mut child: std::process::Child) -> Result<String, Problem> {
    let status = child.wait().map_err(|e| Problem::of(&e))?;
    Ok(format!("game exited ({status})"))
}

/// Wait on a Battle.net invocation off-thread. A dropped `Child` is never
/// waited on, and each hand-off would stay a `<defunct>` until the GUI exits.
pub(crate) fn reap_later(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

/// Start a client, in the tray or as a window. Returns the moment after which
/// its log answers for this start.
pub(crate) fn start_client(
    config: &Config,
    runner: &lightforge_core::prefix::ProtonRunner,
    layout: &Layout,
    in_tray: bool,
) -> Result<std::time::SystemTime, Problem> {
    use lightforge_core::battlenet::{self, Launch};

    if let Err(e) = battlenet::configure(layout, &config.prefix_user, &battlenet::window_state_tweaks(in_tray)) {
        tracing::warn!("Battle.net may not start {}: {}", if in_tray { "in the tray" } else { "as a window" }, chain(&e));
    }
    // The preference is only read on an autostart.
    let how = match in_tray {
        true => Launch::Autostart,
        false => Launch::Client,
    };
    let started = std::time::SystemTime::now();
    // Wrappers here only: this invocation becomes the client.
    let wrappers = config.battle_net_tweaks.wrappers(&HostTools::detect());
    let client = battlenet::launch_wrapped(runner, layout, &how, &wrappers).map_err(|e| Problem::of(&e))?;
    reap_later(client);
    Ok(started)
}

pub async fn launch_via_battle_net(
    config: Config,
    layout: Layout,
    code: ProductCode,
    family: Option<String>,
    install_uid: String,
    cleared: (Cleared, SharedDownloads),
) -> Result<Handoff, Problem> {
    off_runtime("hand-off", move || -> Result<_, Problem> {
        use lightforge_core::battlenet::{self, Launch, Readiness};
        use lightforge_core::preflight;

        let user = &config.prefix_user;
        tracing::info!("hand-off to Battle.net for {} (family {family:?})", code.as_str());
        let runner = client_runner(&config, &layout, &code)?;
        back_up_before_launch(&layout, &code);

        // Two phases: a cold client ignores `--exec=launch` (measured: signed
        // in at 5 s, game at 53 s). A second invocation hands it over IPC.
        let (before, cold) = {
            let mut prefix = hold_for_spawn(&config, &layout, &code, Runs::BattleNet, cleared)?;
            // Counted, so a pending wind-down leaves this launch alone.
            prefix.launches += 1;
            // Taken before the client is told anything, so a game that was
            // already playing is not mistaken for this launch's.
            let before = preflight::games_running(&layout);
            let cold = match preflight::client_running(&layout) {
                true => None,
                false => {
                    // Minimized only where it signs itself in.
                    let minimize = config.battle_net_minimized && battlenet::signs_in_by_itself(&layout, user);
                    Some((start_client(&config, &runner, &layout, minimize)?, minimize))
                }
            };
            (before, cold)
        };
        if let Some((started, minimize)) = cold {
            match battlenet::wait_until_ready(&layout, user, started, SIGN_IN_TIMEOUT, || preflight::client_running(&layout)) {
                Readiness::SignedIn => {}
                // Left to the user, who is told where the client is.
                Readiness::NeedsAttention => return Ok(Handoff::NeedsAttention { minimized: minimize }),
                Readiness::Exited => return Ok(Handoff::ClientClosed),
            }
        }

        // Closed meanwhile: sending now would start a cold client that drops it.
        if !preflight::client_running(&layout) {
            return Ok(Handoff::ClientClosed);
        }

        // A game that just exited is still running to the client for a few
        // seconds, and a launch then only selects its tile.
        let session = battlenet::SessionLog::find(&layout, user);
        if let Some(log) = &session {
            if log.pending_update(&install_uid) {
                tracing::info!("Battle.net holds {install_uid} back for an update; not sending the launch");
                return Ok(Handoff::NeedsUpdate);
            }
            if !log.wait_until_closed(&install_uid, GAME_GONE_WITHIN) {
                tracing::warn!("Battle.net still counts {install_uid} as running; sending the launch anyway");
            }
        }

        // The client raises its window for the command until the game is up;
        // one nobody could see before goes straight back out of sight. Closed
        // only with `HideOnClose` as the client last wrote it: without, the
        // close quits the client in the middle of the launch (GlitchTip #43).
        let to_tray = battlenet::closes_to_tray(&layout, user);
        let out_of_sight = match battlenet::ClientWindows::connect(preflight::client_pids(&layout)) {
            Ok(windows) if windows.any_open().is_ok_and(|open| !open) => Some(windows),
            Ok(_) => None,
            Err(e) => {
                tracing::info!("Battle.net's window stays as the client leaves it: {}", chain(&e));
                None
            }
        };

        // Over IPC to the running client, with the family the panel resolved.
        let launch = Launch::Product { code: code.clone(), exec: family };
        // Again, held: the waits above take up to 15 s, long enough for a
        // download to close the client.
        let prefix = hold_prefix();
        if !preflight::client_running(&layout) {
            return Ok(Handoff::ClientClosed);
        }
        reap_later(battlenet::launch(&runner, &layout, &launch).map_err(|e| Problem::of(&e))?);
        drop(prefix);
        if let Some((windows, mut watch)) = out_of_sight.zip(session.as_ref().map(|log| log.follow(&install_uid))) {
            std::thread::spawn(move || match windows.keep_closed(Instant::now() + KEEP_OUT_OF_SIGHT, to_tray, || watch.stage()) {
                Ok(0) => {}
                Ok(away) => tracing::info!("put Battle.net's window out of sight {away} time(s)"),
                Err(e) => tracing::warn!("stopped keeping Battle.net's window out of sight: {}", chain(&e)),
            });
        }

        // A launch the client did not take would otherwise hold the button
        // for the whole game wait, with nothing on screen to say why.
        if session.as_ref().is_some_and(|log| !log.launch_taken(TAKEN_WITHIN)) {
            if preflight::client_running(&layout) {
                tracing::warn!("Battle.net hand-off for {}: the client did not take the launch", code.as_str());
                return Ok(Handoff::Ignored);
            }
            tracing::warn!("Battle.net hand-off for {}: the client closed instead", code.as_str());
            return Ok(match session.is_some_and(|log| log.updated_itself()) {
                true => Handoff::ClientUpdated,
                false => Handoff::ClientClosed,
            });
        }

        // The client exits by itself once the game is up, but only after
        // logging the exe it started. Gone without that, it died mid-launch.
        let cut_off = || !preflight::client_running(&layout) && session.as_ref().is_some_and(|log| !log.game_launched());
        let handoff = match preflight::wait_for_game_start(&layout, &before, HANDOFF_TIMEOUT, cut_off) {
            Some(game) => Handoff::Playing(game),
            None if cut_off() => Handoff::ClientClosed,
            None => Handoff::NothingStarted,
        };
        match &handoff {
            Handoff::ClientClosed => {
                tracing::warn!("Battle.net hand-off for {}: the client quit before it started the game", code.as_str());
            }
            Handoff::NothingStarted => {
                tracing::warn!("Battle.net hand-off for {}: no game started within {HANDOFF_TIMEOUT:?}", code.as_str());
            }
            _ => tracing::info!("Battle.net hand-off for {}: game started", code.as_str()),
        }
        Ok(handoff)
    })
    .await?
}

/// Open the client's install flow for a game, dialog and all.
///
/// The client always boots to its homepage, which draws over `--exec="launch
/// <uid>"` and over `--uri=battlenet://<family>` (that only selects the game).
/// `--game=<uid> --install` has a view of its own, with the path picker, so
/// it shows. A running client takes it over IPC; otherwise this starts one.
pub async fn install_via_battle_net(
    config: Config,
    layout: Layout,
    code: ProductCode,
    uid: String,
    label: String,
    cleared: (Cleared, SharedDownloads),
) -> Result<String, Problem> {
    tokio::task::spawn_blocking(move || -> Result<_, Problem> {
        use lightforge_core::battlenet::{self, Launch};

        let runner = client_runner(&config, &layout, &code)?;

        // Normal window, whatever a launch would have chosen: the next thing
        // that happens is a person choosing where to install.
        if let Err(e) = battlenet::configure(&layout, &config.prefix_user, &battlenet::window_state_tweaks(false)) {
            tracing::warn!("Battle.net may not start as a window: {}", chain(&e));
        }

        let _prefix = hold_for_spawn(&config, &layout, &code, Runs::BattleNet, cleared)?;
        let child = battlenet::launch(&runner, &layout, &Launch::InstallFlow { uid })
            .map_err(|e| Problem::of(&e))?;
        reap_later(child);

        Ok(format!("Battle.net is asking where to install {label}"))
    })
    .await
    .map_err(|e| Problem::of(&e))?
}

/// What came of a hand-off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handoff {
    /// The game is running.
    Playing(GameProcess),
    /// The client never reported signing in. Someone has to look at it,
    /// which means being told where it is when it was started minimized.
    NeedsAttention { minimized: bool },
    /// It was there and then it was not: closed while we waited, or quit
    /// after taking the launch but before starting the game.
    ClientClosed,
    /// It quit on the launch to switch to a version it had just updated to.
    ClientUpdated,
    /// The client holds the game back for an update, so the launch was not sent.
    NeedsUpdate,
    /// The client got the launch and did nothing with it.
    Ignored,
    /// Signed in, told to launch, and nothing appeared.
    NothingStarted,
}

/// How long the client gets to start and sign itself in.
///
/// A cold start signs in after about 5.5 s; the rest is for bad days.
pub(crate) const SIGN_IN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a game that just exited gets to be gone in the client's eyes.
/// Agent tells it 4 to 6 s late.
pub(crate) const GAME_GONE_WITHIN: Duration = Duration::from_secs(15);

/// How long the client gets to log what it did with a launch. It takes
/// about 15 ms.
pub(crate) const TAKEN_WITHIN: Duration = Duration::from_secs(10);

/// How long after a hand-off the client's window is kept out of sight.
/// It closes it itself once the game runs: 3.3 s after a cold start, measured.
pub(crate) const KEEP_OUT_OF_SIGHT: Duration = Duration::from_secs(8);

/// How long a handed-off game gets to appear before the launcher stops
/// claiming a launch is in progress.
pub(crate) const HANDOFF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

/// Start a game's launch options beside it, for a game Battle.net started.
///
/// Never fails a launch: launch options that cannot start are only logged.
pub async fn run_beside(line: String, code: ProductCode, game: GameProcess) {
    let _ = tokio::task::spawn_blocking(move || lightforge_core::launch_options::run_beside(&line, &code, &game)).await;
}

/// Block until a game exits, by pid: a title that re-execs itself ends the
/// session early instead of hanging.
///
/// `settle_after` is a direct launch's [`Started::Up`] generation: the prefix is
/// put to rest after it, unless something else still runs there.
pub async fn await_game_exit(
    config: Config,
    layout: Layout,
    code: ProductCode,
    game: GameProcess,
    settle_after: Option<u64>,
) -> Result<String, Problem> {
    off_runtime("game-exit", move || -> Result<_, Problem> {
        if let Err(e) = lightforge_core::preflight::wait_for_exit(game.pid) {
            tracing::warn!("no pidfd for {} (pid {}), polling instead: {e}", game.name, game.pid);
            while lightforge_core::preflight::games_running(&layout).iter().any(|p| p.pid == game.pid) {
                std::thread::sleep(EXIT_POLL);
            }
        }
        crate::trace::mark(format!("launch: {} has exited", game.name));
        // Best effort: the next pre-flight does the same work.
        if let Some(generation) = settle_after {
            if let Ok(runner) = runner_for(&config, &layout, &code, Runs::Game) {
                settle(&layout, &runner, generation);
            }
        }
        Ok(format!("{} exited", game.name))
    })
    .await?
}

/// How long a game gets to close on `SIGTERM` before it is killed outright.
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(5);

/// Stop one running game, leaving Battle.net, other games and the rest of
/// the prefix be.
pub async fn stop_game(layout: Layout, game: GameProcess) -> Result<String, Problem> {
    use lightforge_core::preflight::{self, Disposition};

    let stopped = tokio::task::spawn_blocking(move || preflight::stop_game(&layout, game.pid, STOP_GRACE))
        .await
        .map_err(|e| Problem::of(&e))?;
    match stopped {
        Some(stuck) if stuck.disposition == Disposition::Survived => {
            Err(format!("{} would not stop", stuck.game.name).into())
        }
        Some(_) => Ok("game stopped".to_owned()),
        None => Ok(format!("{} had already exited", game.name)),
    }
}

/// Whether the Battle.net client is up in the prefix, and whether a game is.
pub async fn prefix_seen(layout: Layout) -> (bool, bool) {
    tokio::task::spawn_blocking(move || lightforge_core::preflight::client_and_games(&layout))
        .await
        .unwrap_or((false, false))
}

/// The games running in the prefix, by name, whoever started them.
pub async fn running_games(layout: Layout) -> Vec<String> {
    tokio::task::spawn_blocking(move || {
        lightforge_core::preflight::games_running(&layout).into_iter().map(|g| g.name).collect()
    })
    .await
    .unwrap_or_default()
}

/// Close Battle.net and its Agent, leaving any game running.
pub async fn quit_battle_net(config: Config, layout: Layout, code: ProductCode) -> Result<String, Problem> {
    use lightforge_core::preflight::{self, Disposition};

    tokio::task::spawn_blocking(move || -> Result<_, Problem> {
        let runner = client_runner(&config, &layout, &code)?;
        let _prefix = hold_prefix();
        let outcomes = preflight::quit_client(&runner, &layout, STOP_GRACE).map_err(|e| Problem::of(&e))?;
        let stuck: Vec<String> = outcomes
            .iter()
            .filter(|o| o.disposition == Disposition::Survived)
            .map(|o| format!("{} (pid {})", o.process.name, o.process.pid))
            .collect();
        match stuck.is_empty() {
            true => Ok("Battle.net closed".to_owned()),
            false => Err(format!("Battle.net would not close: {}", stuck.join(", ")).into()),
        }
    })
    .await
    .map_err(|e| Problem::of(&e))?
}

/// Battle.net's own download limit, in MB/s, or `None` when it has none.
pub async fn battle_net_limit(layout: Layout, user: String) -> Option<u64> {
    tokio::task::spawn_blocking(move || {
        lightforge_core::battlenet::download_limit(&layout, &user)
            .map(|bps| bps / 1_000_000)
            .filter(|mbps| *mbps > 0)
    })
    .await
    .ok()
    .flatten()
}

/// Set or clear Battle.net's own download limit, in MB/s.
pub async fn set_battle_net_limit(
    layout: Layout,
    user: String,
    mbps: Option<u64>,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        lightforge_core::battlenet::set_download_limit(
            &layout,
            &user,
            mbps.map(|mbps| mbps * 1_000_000),
        )
        .map_err(|e| chain(&e))
    })
    .await
    .map_err(|e| chain(&e))?
}

/// Open Battle.net with no product: the way to reach everything outside the
/// WoW family.
///
/// After a pre-flight, `cleared` and the downloads it paused: a stale
/// wineserver breaks Battle.net too. `None` for a client up to take the request.
pub async fn open_battle_net(
    config: Config,
    layout: Layout,
    code: ProductCode,
    cleared: Option<(Cleared, SharedDownloads)>,
) -> Result<String, Problem> {
    tokio::task::spawn_blocking(move || -> Result<_, Problem> {
        use lightforge_core::battlenet::{self, Launch};

        let runner = client_runner(&config, &layout, &code)?;
        // A normal window: the client itself was asked for.
        if let Err(e) = battlenet::configure(&layout, &config.prefix_user, &battlenet::window_state_tweaks(false)) {
            tracing::warn!("Battle.net may not start as a window: {}", chain(&e));
        }
        let _prefix = match cleared {
            Some(cleared) => hold_for_spawn(&config, &layout, &code, Runs::BattleNet, cleared)?,
            None => hold_prefix(),
        };
        reap_later(battlenet::launch(&runner, &layout, &Launch::Client).map_err(|e| Problem::of(&e))?);
        Ok("Battle.net opening".to_owned())
    })
    .await
    .map_err(|e| Problem::of(&e))?
}

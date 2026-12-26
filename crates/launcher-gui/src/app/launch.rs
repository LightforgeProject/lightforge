//! Launching: pre-flight, the three ways to start a game, installs.

use crate::*;

impl Lightforge {
    /// Get out of the way, where the user asked for that.
    ///
    /// Nothing un-minimizes when the game exits.
    pub(crate) fn minimize_if_asked(&self) -> Task<Message> {
        match self.config.minimize_on_launch {
            true => iced::window::latest().and_then(|id| iced::window::minimize(id, true)),
            false => Task::none(),
        }
    }

    /// A product's running game, when it has one: one not being stopped
    /// first, so STOP stays on while any client is left.
    pub(crate) fn session(&self, code: &ProductCode) -> Option<&Session> {
        self.playing.iter().filter(|s| &s.code == code).min_by_key(|s| s.stopping)
    }

    /// Every running client of a product, the main one first.
    pub(crate) fn sessions<'a>(&'a self, code: &'a ProductCode) -> impl Iterator<Item = &'a Session> {
        self.playing.iter().filter(move |s| &s.code == code)
    }

    /// The client count PLAY starts, with multi-box on for this product.
    pub(crate) fn multibox(&self, code: &ProductCode) -> Option<u8> {
        self.config.product(code).and_then(|p| p.profile.multibox)
    }

    /// The lowest client number not running. The main client's 1 comes
    /// back when it has closed, and a new one takes its config again.
    fn free_slot(&self, code: &ProductCode) -> u8 {
        let max = lightforge_core::multibox::MAX_CLIENTS;
        // Launch additional client is gone at the maximum.
        (1..=max).find(|slot| !self.sessions(code).any(|s| s.slot == *slot)).unwrap_or(max)
    }

    /// A launch of ours is under way or one of our games is up: the store
    /// and the prefix are in use.
    pub(crate) fn in_play(&self) -> bool {
        self.launching.is_some() || !self.playing.is_empty()
    }

    /// Nothing that needs the launcher to itself may start.
    pub(crate) fn locked(&self) -> bool {
        self.busy || !self.playing.is_empty()
    }

    /// The launched game is up: its tile turns to STOP, and the launcher is
    /// free for another game while this one runs.
    pub(crate) fn game_up(
        &mut self,
        game: lightforge_core::preflight::GameProcess,
        settle_after: Option<u64>,
        slot: u8,
    ) -> Task<Message> {
        let code = self.launching.take().unwrap_or_else(|| self.selected.code.clone());
        self.busy = false;
        self.status = format!("{} is running", game.name);
        let first = self.session(&code).is_none();
        self.playing.retain(|s| s.game.pid != game.pid);
        self.playing.push(Session { code: code.clone(), game: game.clone(), slot, stopping: false });
        // After the game, so its pre-flight is long done and cannot end them.
        // Once per game, not per multi-box client.
        let companions: Vec<Task<Message>> = self
            .config
            .companions
            .iter()
            .filter(|c| first && c.game == code && c.start_with_game)
            .map(|c| Task::perform(tasks::launch_companion(self.config.clone(), self.layout.clone(), c.clone()), Message::CompanionStarted))
            .collect();
        let pid = game.pid;
        let watch = {
            let code = code.clone();
            Task::perform(
                tasks::await_game_exit(self.config.clone(), self.layout.clone(), code.clone(), game, settle_after),
                move |result| Message::GameExited(code.clone(), pid, result),
            )
        };
        // One at a time: each start tells its game apart from those already up.
        let next = match self.more_clients {
            0 => Task::none(),
            left => {
                self.more_clients = left - 1;
                self.preflight_for(Launch::Game, code)
            }
        };
        Task::batch(companions.into_iter().chain([watch, next]))
    }

    /// Have a running client of ours told to go; the exit watcher reports the rest.
    pub(crate) fn stop_client(&mut self, pid: u32) -> Task<Message> {
        let Some(session) = self.playing.iter_mut().find(|s| s.game.pid == pid && !s.stopping) else {
            return Task::none();
        };
        session.stopping = true;
        Task::perform(tasks::stop_game(self.layout.clone(), session.game.clone()), move |result| {
            Message::GameStopped(pid, result)
        })
    }

    /// Ask the process table whether the Battle.net client is up.
    pub(crate) fn check_client(&self) -> Task<Message> {
        Task::perform(tasks::prefix_seen(self.layout.clone()), |(up, game)| Message::ClientSeen { up, game })
    }

    /// Ask the client's log about the selected game, for the button's word.
    pub(crate) fn check_update_pending(&self) -> Task<Message> {
        let code = self.selected.code.clone();
        if self.kind_of(&code) != Kind::HandOff {
            return Task::none();
        }
        let uid = self.install_uid_of(&code);
        Task::perform(
            tasks::update_pending(self.layout.clone(), self.config.prefix_user.clone(), uid),
            move |pending| Message::ClientUpdatePending(code.clone(), pending),
        )
    }

    /// Have the client update a game, and follow it on the game's panel.
    pub(crate) fn start_client_update(&mut self, code: ProductCode) -> Task<Message> {
        let progress = Arc::new(std::sync::Mutex::new(state::Progress::default()));
        let stop = lightforge_core::tact::download::Cancel::new();
        self.client_update = Some(ClientUpdate { code: code.clone(), progress: progress.clone(), stop: stop.clone() });
        let uid = self.install_uid_of(&code);
        Task::perform(
            tasks::update_through_client(self.config.clone(), self.layout.clone(), uid, progress, stop),
            move |result| Message::ClientUpdateDone(code.clone(), result),
        )
    }

    /// A launch that ended without a game. An error, not a status line: the
    /// state re-read after it overwrites the status within milliseconds.
    pub(crate) fn launch_failed(&mut self, why: &str) -> Task<Message> {
        self.update(Message::Launched(Err(why.into())))
    }

    /// Bring the client in line with the mode, without a restart.
    pub(crate) fn apply_mode(&mut self) -> Task<Message> {
        match self.config.battle_net_in_background {
            true => self.warm_client(),
            false => self.close_background_client(),
        }
    }

    /// Start the client out of sight, if that is what the user asked for.
    pub(crate) fn warm_client(&mut self) -> Task<Message> {
        if !self.config.battle_net_in_background
            || !self.config.setup_complete
            || self.config.battle_net_declined
        {
            return Task::none();
        }
        // Agent would start over a store being written (GlitchTip #41), or
        // beside a game starting under another build. The client poll brings
        // it back after. A hand-off waiting on the client is what it is for.
        let launch_without_client = self.in_play() && self.launch_after_client.is_none();
        if self.store_writer().is_some() || launch_without_client {
            tasks::owe_client();
            return Task::none();
        }
        self.client_phase = ClientPhase::SigningIn;
        self.client_generation += 1;
        let generation = self.client_generation;
        let cancel = Cancel::new();
        self.warming = Some(cancel.clone());
        Task::perform(
            tasks::warm_battle_net(self.config.clone(), self.layout.clone(), tasks::preflights(), cancel),
            move |result| Message::BackgroundClient(generation, result),
        )
    }

    /// Whether a CLI run closed the background client, which it says with a
    /// file beside the instance lock. Taken on reading.
    pub(crate) fn take_cli_owed(&self) -> bool {
        self.dirs.as_ref().is_some_and(|dirs| std::fs::remove_file(dirs.instance_file("owed")).is_ok())
    }

    /// Whether a background client that gave way can come back: nothing is
    /// using the prefix or writing the game files. A download counts: Agent
    /// rewrites `product.db` from memory, over the record the install leaves.
    pub(crate) fn client_may_return(&self) -> bool {
        self.config.battle_net_in_background
            && !self.client_up
            && self.client_phase == ClientPhase::Settled
            && !self.busy
            && !self.quitting_client
            && self.client_update.is_none()
            && !self.in_play()
            && self.store_writer().is_none()
    }

    /// The setting was switched off: a client nobody is using goes with it.
    pub(crate) fn close_background_client(&mut self) -> Task<Message> {
        if let Some(warming) = self.warming.take() {
            warming.cancel();
        }
        // The launch may be the one starting the client; after it, then.
        if self.busy {
            self.close_client_after_play = true;
            return Task::none();
        }
        if self.quitting_client {
            return Task::none();
        }
        self.quitting_client = true;
        Task::perform(
            tasks::close_background_client(self.config.clone(), self.layout.clone()),
            Message::BattleNetQuit,
        )
    }

    /// Close Battle.net, unless a launch is under way: it may be the one
    /// starting the client.
    pub(crate) fn quit_client(&mut self) -> Task<Message> {
        if self.busy || self.quitting_client {
            return Task::none();
        }
        self.quitting_client = true;
        self.status = "closing Battle.net…".to_owned();
        Task::perform(
            tasks::quit_battle_net(self.config.clone(), self.layout.clone(), self.selected.code.clone()),
            Message::BattleNetQuit,
        )
    }

    /// What a finished launch or game owes: transfers paused for play go back
    /// in the queue once nothing of ours runs, and what the session may have
    /// changed is read again.
    pub(crate) fn after_play(&mut self, code: ProductCode) -> Task<Message> {
        if !self.in_play() {
            for paused in std::mem::take(&mut self.resume_after_play) {
                if let Some(at) = self.queue.iter().position(|d| d.code == paused) {
                    self.queue[at].stage = Stage::Queued;
                    self.queue[at].sample.stage = "queued".to_owned();
                }
            }
        }
        if self.downloads.pending().contains(&code) {
            if let Some(at) = self.queue.iter().position(|d| d.code == code) {
                self.queue[at].stage = Stage::Queued;
            }
        }
        let close_client = match std::mem::take(&mut self.close_client_after_play) {
            true if !self.config.battle_net_in_background => self.close_background_client(),
            _ => Task::none(),
        };
        // The session may have filled the catalogue cache; 25 ms to re-read.
        Task::batch([
            close_client,
            self.pump(),
            self.check_client(),
            self.reload(self.selected.code.clone()),
            self.read_families(),
            // And what it installed: only Agent's registry knows.
            self.read_installed_versions(),
        ])
    }

    /// Clear the way for a launch of the selected game, then let
    /// [`Message::PreflightDone`] start it.
    pub(crate) fn preflight(&mut self, what: Launch) -> Task<Message> {
        self.client_update_retries = 0;
        self.more_clients = 0;
        self.preflight_for(what, self.selected.code.clone())
    }

    /// [`Self::preflight`] for a launch that waited, under the game it was for.
    pub(crate) fn preflight_for(&mut self, what: Launch, code: ProductCode) -> Task<Message> {
        // An older Proton than the prefix's is allowed, but not silently.
        if let Some(dialog) = self.downgrade_ahead(what, &code) {
            self.downgrade_dialog = Some(dialog);
            return Task::none();
        }
        // Here too: pre-flight relinks, and relinking a missing library
        // leaves an empty install.
        if !matches!(what, Launch::Client) {
            if let Some(drive) = self.offline_drive(&code) {
                self.error = Some(format!("{drive} is not mounted").into());
                return Task::none();
            }
        }

        if what == Launch::Game {
            if let Err(why) = self.sign_in_for(&code) {
                self.error = Some(why.into());
                return Task::none();
            }
        }

        // Maintenance rewrites the store; downloads are paused by pre-flight.
        if let Some(what) = self.maintenance() {
            self.error = Some(format!("wait for {what} to finish first").into());
            return Task::none();
        }

        self.busy = true;
        self.error = None;
        self.status = "pre-flight…".to_owned();
        self.launching = Some(code.clone());

        // Addons update on the first launch of a game this session, never at
        // startup: a launcher that starts downloading when opened looks wrong.
        // Not beside a running game (the prefix is asked too) or the user's
        // own addon work: all of them write the same directory.
        if self.config.addon_manager
            && self.kind_of(&code) != Kind::Standalone
            && matches!(what, Launch::Game | Launch::BattleNet)
            && !self.addons_busy
            && self.playing.is_empty()
            && !self.addon_auto_done.contains(&code)
        {
            self.status = "updating addons…".to_owned();
            self.addon_auto_done.push(code.clone());
            self.addon_auto_running = true;
            self.launch_after_addons = Some((what, code.clone()));
            let (tx, _rx) = tokio::sync::watch::channel(addonwork::Progress::default());
            return Task::perform(
                addonwork::auto_update(
                    self.addon_remote(),
                    self.layout.clone(),
                    code.clone(),
                    self.config.addon_channel,
                    self.config.addon_auto_update,
                    tx,
                ),
                move |result| Message::AutoUpdateFinished(code.clone(), result),
            );
        }

        // The client drops commands until it has signed in.
        if self.client_phase == ClientPhase::SigningIn && what != Launch::Game {
            self.status = "Battle.net is signing in…".to_owned();
            self.launch_after_client = Some((what, code));
            return Task::none();
        }

        // Pre-flight pauses this product's download; the rest only when asked.
        if self.config.pause_downloads_while_playing {
            let others: Vec<ProductCode> = self
                .queue
                .iter()
                .filter(|d| matches!(d.stage, Stage::Running { .. } | Stage::Queued))
                .map(|d| d.code.clone())
                .collect();
            for code in others {
                self.pause(&code);
                self.resume_after_play.push(code);
            }
        }
        // Cleared under whichever build is about to run in the prefix.
        let runs = self.runs_for(what, &code);
        Task::perform(
            tasks::preflight(self.config.clone(), self.layout.clone(), code, self.downloads.clone(), runs),
            move |result| Message::PreflightDone(what, result),
        )
    }

    /// Start what a finished pre-flight cleared the way for.
    pub(crate) fn start_launch(&mut self, what: Launch, cleared: tasks::Cleared) -> Task<Message> {
        let code = self.launching.clone().unwrap_or_else(|| self.selected.code.clone());
        if what != Launch::Game {
            // Kept if one is running: its timestamp is still the last read.
            self.registry_watch.get_or_insert_with(RegistryWatch::new).since = Instant::now();
        }

        // The long wait starts here; say what it is.
        match what {
            Launch::Game => {
                let slot = self.free_slot(&code);
                let runs = self.runs_for(what, &code);
                // Signed out while pre-flight ran.
                let login = match self.sign_in_for(&code) {
                    Ok(login) => login,
                    Err(why) => {
                        self.busy = false;
                        self.launching = None;
                        self.more_clients = 0;
                        self.error = Some(why.into());
                        return self.pump();
                    }
                };
                self.status = match (slot, &login) {
                    (_, Some(tasks::Login::Wow(account))) => format!("signing in {account} and starting the game…"),
                    (_, Some(tasks::Login::Standalone)) => "signing in and starting the game…".to_owned(),
                    (1, None) => "starting the game…".to_owned(),
                    (n, None) => format!("starting client {n}…"),
                };
                Task::batch([
                    Task::perform(
                        tasks::start_game(self.config.clone(), self.layout.clone(), code.clone(), slot, runs, login, (cleared, self.downloads.clone())),
                        Message::GameStarted,
                    ),
                    self.minimize_if_asked(),
                ])
            }
            Launch::BattleNet => {
                // Battle.net gives nothing back: the prefix is watched.
                self.status = "handing off to Battle.net…".to_owned();
                Task::perform(
                    tasks::launch_via_battle_net(
                        self.config.clone(),
                        self.layout.clone(),
                        code.clone(),
                        self.family_of(&code),
                        self.install_uid_of(&code),
                        (cleared, self.downloads.clone()),
                    ),
                    Message::HandoffStarted,
                )
            }
            Launch::Install => {
                self.status = "opening Battle.net…".to_owned();
                Task::perform(
                    tasks::install_via_battle_net(
                        self.config.clone(),
                        self.layout.clone(),
                        code.clone(),
                        self.install_uid_of(&code),
                        self.label_of(&code),
                        (cleared, self.downloads.clone()),
                    ),
                    Message::Launched,
                )
            }
            Launch::Client => {
                self.status = "opening Battle.net…".to_owned();
                Task::perform(
                    tasks::open_battle_net(
                        self.config.clone(),
                        self.layout.clone(),
                        code.clone(),
                        Some((cleared, self.downloads.clone())),
                    ),
                    Message::Launched,
                )
            }
        }
    }

    /// The warning this launch owes the user, or `None` to go ahead.
    ///
    /// `None` unless this would be an unagreed downgrade.
    pub(crate) fn downgrade_ahead(&self, what: Launch, code: &ProductCode) -> Option<DowngradeDialog> {
        use lightforge_core::proton::PrefixFit;

        let runs = self.runs_for(what, code);
        let (pick, fit) = tasks::prefix_fit(&self.config, &self.layout, code, runs);
        let (pick, built_by) = match (pick, fit) {
            (Some(pick), PrefixFit::Older { built_by }) => (pick, built_by),
            _ => return None,
        };
        if self.downgrade_ok.contains(&pick) {
            return None;
        }
        Some(DowngradeDialog {
            what,
            code: code.clone(),
            pick,
            built_by,
            label: self.label_of(code),
        })
    }

    /// Which workload an intent runs as: the game itself, beside a client of
    /// it already up, or the client acting for it.
    pub(crate) fn runs_for(&self, what: Launch, code: &ProductCode) -> tasks::Runs {
        match what {
            Launch::Game if self.session(code).is_some() => tasks::Runs::Beside,
            Launch::Game => tasks::Runs::Game,
            Launch::BattleNet | Launch::Client | Launch::Install => tasks::Runs::BattleNet,
        }
    }

    /// Which Battle.net tile a product belongs to, or `None` when neither
    /// the compiled-in families nor the client's catalogue name one.
    ///
    /// A guess would open Warcraft III.
    pub(crate) fn family_of(&self, code: &ProductCode) -> Option<String> {
        lightforge_core::battlenet::resolve_game_uid(code, &self.families)
    }

    /// Whether PLAY hands this game to Battle.net instead of starting it
    /// itself: in Seamless Battle.net Mode, for a game Lightforge installs
    /// and Battle.net has registered. Downloads and updates stay Lightforge's
    /// either way; Launch via Lightforge is the direct start.
    pub(crate) fn plays_via_battle_net(&self, code: &ProductCode) -> bool {
        self.config.battle_net_in_background
            && self.config.uses_battle_net()
            && self.kind_of(code) == Kind::Managed
            && (self.installed_versions.contains_key(code.as_str())
                || self.installed_versions.contains_key(&self.install_uid_of(code)))
    }

    /// What Battle.net's install flow calls this product.
    ///
    /// The catalogue's install key (`hs_beta`), else the product code.
    pub(crate) fn install_uid_of(&self, code: &ProductCode) -> String {
        self.families
            .install_uid(code.as_str())
            .unwrap_or_else(|| code.as_str())
            .to_owned()
    }

    /// Whether removing `code`'s line leaves a game in the header: Remove takes
    /// the whole line, and with nothing tracked there is no way back.
    pub(crate) fn leaves_a_game(&self, code: &ProductCode) -> bool {
        let line = self.catalog.line_of(code);
        self.choices.iter().any(|c| self.catalog.line_of(&c.code) != line)
    }

    /// Whether Lightforge installs this product or hands it to Battle.net.
    ///
    /// The catalog's answer where it has one, the code's shape otherwise, so a
    /// product added before the manifest was read is still classified.
    pub(crate) fn kind_of(&self, code: &ProductCode) -> Kind {
        match self.config.kind_of(code) {
            Kind::Standalone => Kind::Standalone,
            by_code => self.catalog.get(code).map_or(by_code, |entry| entry.kind),
        }
    }

    /// What a hand-off game's button can be: without a family, only opening
    /// the client.
    pub(crate) fn handoff_act(&self) -> HandoffAct {
        let code = &self.selected.code;
        let family = self.family_of(code);
        let installed = self.installed_versions.get(code.as_str());
        // Compared against the registry as it is now, so the word goes back
        // to Play once Agent records the new build.
        let behind = self
            .latest_build
            .as_ref()
            .is_some_and(|(latest_for, latest)| latest_for == code && installed.is_some_and(|v| v != latest));
        match (family.is_some(), installed.is_some()) {
            (false, _) => HandoffAct::OpenClient,
            (true, true) if behind || self.update_pending.as_ref() == Some(code) => HandoffAct::Update,
            (true, true) => HandoffAct::Play,
            (true, false) => HandoffAct::Install,
        }
    }

    /// The button state, which is core's decision and not the GUI's.
    ///
    /// Except a missing drive, decided here, which outranks every state.
    pub(crate) fn action(&self) -> ActionState {
        if let Some(drive) = self.offline_drive(&self.selected.code) {
            return ActionState::Offline { drive };
        }
        // Only this product's own transfer. Anything else is another game's
        // business, however loudly it is downloading. A pre-download leaves
        // PLAY alone: the installed build is untouched by it, and a launch
        // pauses it as it would any of this game's downloads.
        let transfer = self
            .download_for(&self.selected.code)
            .filter(|d| !d.pre_download)
            .map(Download::transfer);
        state::decide(&self.local, self.remote.as_ref(), transfer)
    }

    /// What, other than a download, is writing to a game store right now.
    ///
    /// Each is a writer of the shared store; core does not stop two at once.
    pub(crate) fn maintenance(&self) -> Option<&'static str> {
        if self.scanning {
            Some("the scan")
        } else if self.repairing.is_some() {
            Some("the repair")
        } else if self.unused.values().any(|u| matches!(u, UnusedData::Freeing { .. })) {
            Some("freeing unused game data")
        } else if self.uninstall_dialog.as_ref().is_some_and(|d| d.working)
            || self.uninstall_client_dialog.as_ref().is_some_and(|d| d.working)
        {
            Some("the uninstall")
        } else if self.discarding.is_some() {
            Some("removing the cancelled download")
        } else if self.moving.is_some() {
            Some("moving a game")
        } else if self.removing_textures.is_some() {
            Some("deleting the textures")
        } else {
            None
        }
    }

    /// Whether a launch has to hold: a paused download is still winding
    /// down, or the launched product's own run has not stopped yet.
    pub(crate) fn launch_must_wait(&self) -> bool {
        self.winding_down.is_some()
            || self.queue.iter().any(|d| {
                Some(&d.code) == self.launching.as_ref() && matches!(d.stage, Stage::Running { .. })
            })
    }

    /// The one transfer actually moving bytes, if any.
    pub(crate) fn running(&self) -> Option<&Download> {
        self.queue.iter().find(|d| matches!(d.stage, Stage::Running { .. }))
    }

    /// Open the install dialog and start pricing the build.
    pub(crate) fn open_install(&mut self) -> Task<Message> {
        let code = self.selected.code.clone();
        let targets = self.install_targets(&code);
        // Opens on the product's own drive, else the default.
        let assigned = self
            .config
            .product(&code)
            .and_then(|p| p.profile.library.clone());
        let chosen = assigned
            .and_then(|id| targets.iter().position(|t| t.id == id))
            .unwrap_or(0);
        self.install_dialog = Some(InstallDialog {
            code: code.clone(),
            label: self.selected.label.clone(),
            stage: DialogStage::Calculating,
            targets,
            chosen,
        });
        // Priced against the existing store.
        let offerings = tasks::offerings(
            self.http.clone(),
            code.clone(),
            self.build_region(&code),
            Some(self.layout.game_install(&code)),
        );
        let in_doubt = self.may_not_own(&code);
        let asked = code.clone();
        Task::perform(
            async move {
                if in_doubt && !tasks::may_play(&asked).await {
                    return Err(chain(&lightforge_bnet::Error::NotOwned));
                }
                offerings.await
            },
            move |result| Message::InstallOffered(code.clone(), Box::new(result)),
        )
    }

    /// Whether to ask Battle.net before a download: a paid game of ours that
    /// is not among the account's, in a list that can be old.
    pub(crate) fn may_not_own(&self, code: &ProductCode) -> bool {
        use lightforge_core::product::Ownership;

        // Signing in would end a session of the client's or a game's.
        self.kind_of(code) == Kind::Standalone
            && matches!(self.account, Account::SignedIn)
            && !self.client_up
            && !self.in_play()
            && Ownership::of(code, self.config.owned_games.as_deref().unwrap_or_default()) == Some(Ownership::NotOwned)
    }

    /// Apply the dialog's answers and queue the install.
    pub(crate) fn start_install(&mut self) -> Task<Message> {
        let Some(dialog) = self.install_dialog.clone() else {
            return Task::none();
        };
        if dialog.code != self.selected.code {
            self.install_dialog = None;
            return Task::none();
        }
        // Re-checked, not trusted from when the dialog opened: the
        // drive may have gone away while the user read the size.
        if let Some(target) = dialog.target() {
            if let Err(e) = self.target_install(&dialog.code, &target.id) {
                self.error = Some(e.into());
                return Task::none();
            }
        }
        self.install_dialog = None;
        self.enqueue()
    }

    /// Every drive this product could be installed to, main first.
    pub(crate) fn install_targets(&self, code: &ProductCode) -> Vec<InstallTarget> {
        let standalone = lightforge_core::standalone::of(code);
        let mut targets: Vec<InstallTarget> = self
            .config
            .libraries
            .iter()
            .map(|library| InstallTarget {
                id: library.id.clone(),
                label: library.label.clone(),
                install: match standalone {
                    Some(game) => library.games().join(game.folder),
                    None => self.layout.wow_install_in(library),
                },
                disk: library.disk(),
                state: library.state(),
                shares: standalone.is_none() && storage::holds_wow(&self.layout, library),
            })
            .collect();
        let main = self.config.libraries.iter().position(|l| l.is_default).unwrap_or(0);
        if main < targets.len() {
            let first = targets.remove(main);
            targets.insert(0, first);
        }
        targets
    }

    /// Assign a product to a library and make the prefix able to see it.
    ///
    /// Also sets the library up and links it under its drive letters.
    pub(crate) fn target_install(&mut self, code: &ProductCode, id: &str) -> Result<(), String> {
        let Some(library) = self.config.libraries.iter_mut().find(|l| l.id == id) else {
            return Err("that drive is no longer configured".to_owned());
        };
        if library.state() == library::State::Missing {
            return Err(format!("{} is not mounted", library.label));
        }
        library.claim().map_err(|e| chain(&e))?;
        if let Some(product) = self.config.product_mut(code) {
            product.profile.library = Some(id.to_owned());
        }
        self.save_config();
        self.rebuild_layout();

        // Before setup there is no prefix to link into, and setup makes the
        // links itself; creating `drive_c` early would get in wineboot's way.
        if lightforge_core::prefix::PrefixStatus::inspect(&self.layout).initialized {
            lightforge_core::prefix::link_libraries(&self.layout).map_err(|e| chain(&e))?;
        }
        Ok(())
    }

    /// Which of the store's maintenance actions would go ahead now, for the
    /// cog menu and Game Settings alike, so the two cannot disagree.
    ///
    /// Only when nothing writes the store and no launch is under way.
    pub(crate) fn can_maintain(&self) -> Maintain {
        let installed = self.local.version.is_some();
        let store_free = self.store_writer().is_none() && self.deep_cancel.is_none();
        Maintain {
            scan: installed && !self.locked() && store_free,
            deep_scan: installed && !self.locked() && !self.scanning && self.maintenance().is_none(),
            uninstall: installed && !self.locked() && store_free,
            repair: !self.locked() && store_free,
            move_game: installed && !self.locked() && store_free,
        }
    }

    /// A product's name as the picker shows it, or its code.
    pub(crate) fn label_of(&self, code: &ProductCode) -> String {
        self.choices
            .iter()
            .find(|c| &c.code == code)
            .map(|c| c.label.clone())
            .unwrap_or_else(|| code.as_str().to_owned())
    }
}

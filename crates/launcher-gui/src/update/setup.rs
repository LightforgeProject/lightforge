//! Setup, the 32-bit runtime, Proton builds and pins, and where things install.

use crate::*;

impl Lightforge {
    pub(crate) fn update_setup(&mut self, message: Message) -> Result<Task<Message>, Message> {
        self.update_setup_run(message)
            .or_else(|m| self.update_setup_choices(m))
            .or_else(|m| self.update_proton_builds(m))
    }

    /// What setup found, and running it.
    fn update_setup_run(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::CopyRuntimeCommand(command) => iced::clipboard::write(command),

            Message::RecheckRuntime => self.setup_status(),

            Message::SetupStatus(status) => {
                let status = status.map(|boxed| *boxed);
                // A build's size does not change, and each is about 400 MB to
                // walk: only new ones are measured.
                let measure = match &status {
                    Some(status) => {
                        self.proton_sizes.retain(|path, _| status.installed.iter().any(|b| &b.path == path));
                        let unmeasured: Vec<PathBuf> = status
                            .installed
                            .iter()
                            .map(|b| b.path.clone())
                            .filter(|path| !self.proton_sizes.contains_key(path))
                            .collect();
                        match unmeasured.is_empty() {
                            true => Task::none(),
                            false => Task::perform(provision::measure(unmeasured), Message::ProtonSizes),
                        }
                    }
                    None => Task::none(),
                };
                // Said, not jumped to: opening on Settings every start
                // (GitHub #38) is worse than a game that may not launch.
                // Not under the first run, which has its own setup step.
                match &status {
                    Some(status) if status.is_ready() => self.setup_notice = None,
                    Some(status)
                        if !self.setup_notice_seen
                            && !self.config.setup_notice_muted
                            && !self.setup_running
                            && self.wizard.is_none() =>
                    {
                        let missing: Vec<&str> = status.outstanding().iter().map(|step| step.label()).collect();
                        self.setup_notice = Some(format!("Setup is not finished: {} missing", missing.join(", ")));
                        self.setup_notice_seen = true;
                    }
                    _ => {}
                }
                // Setup is what installs Battle.net's mark.
                let icon = self.layout.battle_net_icon();
                if icon.as_ref() != self.bnet_icon.as_ref().map(|mark| &mark.path) {
                    self.bnet_icon = icon.and_then(tasks::Mark::try_decode);
                }
                // Not under the first run or another install, and once a
                // session: offline it would fail again on every re-read.
                let fetch = match &status {
                    Some(status)
                        if !self.tested_proton_asked
                            && !self.setup_running
                            && self.wizard.is_none()
                            && proton::wants_tested(
                                &status.installed,
                                self.config.default_proton.version(),
                                proton::prefix_build(&self.layout.compat_data()).as_deref(),
                            ) =>
                    {
                        self.tested_proton_asked = true;
                        // Nobody reads this progress, and it stays out of
                        // `setup_running` so nothing in the UI locks for it.
                        let (tx, _) = tokio::sync::watch::channel(provision::Progress::default());
                        Task::perform(
                            provision::install_build(proton::TESTED.to_owned(), tx),
                            Message::TestedProtonFetched,
                        )
                    }
                    _ => Task::none(),
                };
                self.setup = status;
                Task::batch([measure, fetch])
            }

            Message::SetupNoticeOpen => {
                self.setup_notice = None;
                self.update(Message::ShowSettingsTab(SettingsTab::Setup))
            }

            Message::SetupNoticeClose => {
                self.setup_notice = None;
                Task::none()
            }

            Message::ShowSetupNotice(show) => {
                self.config.setup_notice_muted = !show;
                self.save_config();
                if !show {
                    self.setup_notice = None;
                }
                Task::none()
            }

            // Quiet either way: it was nobody's request. A failure leaves the
            // build they have, and the next start asks again.
            Message::TestedProtonFetched(result) => match result {
                Ok(()) => self.setup_status(),
                Err(_) => Task::none(),
            },

            Message::Wizard(msg) => wizard::update(self, msg),

            Message::InstallBattleNet => {
                self.config.battle_net_declined = false;
                self.save_config();
                // Straight into the same run the button below starts: the two
                // steps before it are already done, so this is the one step.
                Task::done(Message::RunSetup)
            }

            // A second press while it runs asks for the same thing.
            Message::RunSetup if self.setup_running => Task::none(),

            Message::RunSetup => {
                // Setup would build a new prefix behind one on its way, and
                // the Battle.net it installs writes the `product.db` a
                // download writes too.
                let held = match () {
                    _ if self.prefix_moving => Some("the prefix move"),
                    _ if self.locked() => Some("the game"),
                    _ => self.store_writer(),
                };
                if let Some(what) = held {
                    self.error = Some(format!("wait for {what} to finish first").into());
                    return Ok(Task::none());
                }
                let (tx, rx) = tokio::sync::watch::channel(provision::Progress::default());
                self.setup_rx = Some(rx);
                self.setup_sample = provision::Progress::default();
                self.setup_running = true;
                self.error = None;

                Task::perform(
                    provision::run(
                        self.layout.clone(),
                        self.config.clone(),
                        self.config.default_proton.version().map(str::to_owned),
                        tx,
                    ),
                    |result| Message::SetupFinished(result.map(Box::new)),
                )
            }

            Message::RepairBattleNet => {
                if self.setup_running || self.locked() {
                    self.error = Some("wait for setup or the game to finish first".into());
                    return Ok(Task::none());
                }
                if let Some(what) = self.store_writer() {
                    self.error = Some(format!("wait for {what} to finish first").into());
                    return Ok(Task::none());
                }
                let (tx, rx) = tokio::sync::watch::channel(provision::Progress::default());
                self.setup_rx = Some(rx);
                self.setup_sample = provision::Progress::default();
                self.setup_running = true;
                self.error = None;
                self.repair_notice = None;
                Task::perform(
                    provision::repair_battle_net(
                        self.layout.clone(),
                        self.config.clone(),
                        self.config.default_proton.version().map(str::to_owned),
                        tx,
                    ),
                    |result| Message::BattleNetRepaired(result.map(Box::new)),
                )
            }

            Message::BattleNetRepaired(Err(e)) => {
                self.setup_running = false;
                self.setup_rx = None;
                self.error = Some(e);
                Task::none()
            }

            Message::BattleNetRepaired(Ok(repaired)) => {
                self.repair_notice = Some(match repaired.games.is_empty() {
                    true => "Battle.net reinstalled".to_owned(),
                    false => format!("Battle.net reinstalled, still knowing {}", repaired.games.join(", ")),
                });
                self.update(Message::SetupFinished(Ok(Box::new(repaired.status))))
            }

            Message::AskUninstallClient => {
                self.offer_client_uninstall();
                Task::none()
            }

            Message::UninstallClientDismiss => {
                self.uninstall_client_dialog = self.uninstall_client_dialog.take().filter(|dialog| dialog.working);
                Task::none()
            }

            Message::UninstallClientConfirm => {
                let held = match () {
                    _ if self.setup_running => Some("setup"),
                    _ if self.prefix_moving => Some("the prefix move"),
                    _ if self.locked() => Some("the game"),
                    _ => self.store_writer(),
                };
                if let Some(what) = held {
                    self.uninstall_client_dialog = None;
                    self.error = Some(format!("wait for {what} to finish first").into());
                    return Ok(Task::none());
                }
                if let Some(dialog) = &mut self.uninstall_client_dialog {
                    dialog.working = true;
                }
                Task::perform(
                    tasks::uninstall_battle_net(self.config.clone(), self.layout.clone()),
                    Message::ClientUninstalled,
                )
            }

            Message::ClientUninstalled(result) => {
                self.uninstall_client_dialog = None;
                match result {
                    Ok(freed) => {
                        // Gone on purpose, so setup does not ask for it back
                        // when the own sign-in is switched off.
                        self.config.battle_net_declined = true;
                        self.save_config();
                        self.client_up = false;
                        self.status = format!("Battle.net uninstalled, {} freed", size_of(freed));
                    }
                    Err(e) => self.error = Some(e),
                }
                self.setup_status()
            }

            Message::SetupFinished(result) => {
                self.setup_running = false;
                self.setup_rx = None;
                match result {
                    Ok(status) => {
                        // Setup claimed the first library on disk; the config learns it here.
                        if self.config.settle_claims() {
                            self.save_config();
                        }
                        let ready = status.is_ready();
                        self.setup = Some(*status);
                        if ready && self.wizard.is_none() {
                            self.screen = Screen::Dashboard;
                        }
                        // Provisioning changes what the disk holds, so the
                        // action button has to be re-resolved.
                        self.reload(self.selected.code.clone())
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }
            other => return Err(other),
        })
    }

    /// The Proton pins and the install location.
    fn update_setup_choices(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::PinBattleNetProton(choice) => {
                self.config.battle_net_proton = ProtonPin::from(choice.0);
                self.save_config();
                Task::none()
            }

            Message::PinDefaultProton(choice) => {
                self.config.default_proton = ProtonPin::from(choice.0);
                self.save_config();
                Task::none()
            }

            Message::PinProductProton(code, choice) => {
                if let Some(product) = self.config.product_mut(&code) {
                    product.profile.proton_ge_version = choice.0;
                }
                self.save_config();
                Task::none()
            }

            Message::OpenConfigFolder => {
                if let Some(dirs) = &self.dirs {
                    if let Err(e) = tasks::open_path(dirs.config_dir().to_path_buf()) {
                        self.status = e;
                    }
                }
                Task::none()
            }

            Message::OpenLibrary => {
                let root = self.layout.root().to_path_buf();
                let dir = match root.is_dir() {
                    true => root,
                    // Not created yet: show where it would go.
                    false => root
                        .ancestors()
                        .find(|p| p.is_dir())
                        .map(Path::to_path_buf)
                        .unwrap_or(root),
                };
                if let Err(e) = tasks::open_path(dir) {
                    self.error = Some(e.into());
                }
                Task::none()
            }

            Message::LocationChanged(value) => {
                self.location_input = value;
                Task::none()
            }

            Message::UseLocation => {
                match self.relocate() {
                    Ok(()) => Task::batch([
                        self.setup_status(),
                        self.measure_storage(),
                        self.reload(self.selected.code.clone()),
                    ]),
                    Err(e) => {
                        self.error = Some(e.into());
                        Task::none()
                    }
                }
            }
            other => return Err(other),
        })
    }

    /// Proton builds: checking for new ones, installing and removing them.
    fn update_proton_builds(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::CheckProton => {
                // With no build installed too: it fills the install picker.
                let installed = self
                    .setup
                    .as_ref()
                    .and_then(|s| s.proton.as_ref())
                    .map(|p| p.version.clone());
                self.proton_notice = Some("checking…".to_owned());
                Task::perform(
                    provision::check_proton(self.http.clone(), installed),
                    Message::ProtonChecked,
                )
            }

            Message::ProtonChecked(result) => {
                match result {
                    Ok(releases) => {
                        self.proton_notice = Some(match &releases.update {
                            // Notify-only by policy: nothing updates itself.
                            Some(version) => format!("{version} is available"),
                            None => match self.setup.as_ref().and_then(|s| s.proton.as_ref()) {
                                Some(_) => "up to date".to_owned(),
                                None => "nothing installed yet".to_owned(),
                            },
                        });
                        self.proton_available = releases.available;
                    }
                    Err(e) => self.proton_notice = Some(format!("check failed: {e}")),
                }
                Task::none()
            }

            Message::OpenProtonInstaller => {
                self.close_panels();
                self.proton_installer = Some(ProtonCategory::GloriousEggroll);
                match self.proton_available.is_empty() {
                    true => Task::done(Message::CheckProton),
                    false => Task::none(),
                }
            }

            Message::CloseProtonInstaller => {
                self.proton_installer = None;
                Task::none()
            }

            Message::ProtonInstallerTab(tab) => {
                self.proton_installer = Some(tab);
                Task::none()
            }

            Message::InstallSteamProton(app_id) => {
                let Some(tool) = proton::STEAM_TOOLS.iter().find(|t| t.app_id == app_id) else {
                    return Ok(Task::none());
                };
                self.proton_notice = Some(match tasks::open_url(&tool.install_url()) {
                    Ok(()) => format!(
                        "Steam is asked to install {}. It appears in the list once Steam is done.",
                        tool.name
                    ),
                    Err(e) => format!("Could not reach Steam: {e}"),
                });
                self.steam_proton_asked.insert(app_id);
                Task::none()
            }

            Message::InstallProton(version) => self.install_proton(version),

            Message::FreshProton(version) => {
                if self.setup_running {
                    return Ok(Task::none());
                }
                // Into Lightforge's own folder, whose copy wins over one of
                // the same name; the broken folder is left as it is.
                self.setup_after_proton = true;
                self.install_proton(version)
            }

            Message::ProtonInstalled(result) => {
                self.setup_running = false;
                self.setup_rx = None;
                let setup_again = std::mem::take(&mut self.setup_after_proton);
                match result {
                    Ok(()) => {
                        self.proton_notice = Some("installed".to_owned());
                        // What is installed just changed, so re-probe rather
                        // than editing the list we happen to be holding.
                        let status = self.setup_status();
                        match setup_again {
                            true => Task::batch([status, Task::done(Message::RunSetup)]),
                            false => status,
                        }
                    }
                    Err(e) => {
                        self.error = Some(e);
                        Task::none()
                    }
                }
            }

            Message::RemoveProton(version) => {
                let Some(build) = self
                    .setup
                    .as_ref()
                    .and_then(|s| s.installed.iter().find(|b| b.version == version))
                    .cloned()
                else {
                    return Ok(Task::none());
                };
                self.proton_notice = Some(format!("removing {version}…"));
                Task::perform(
                    provision::remove_proton(self.config.clone(), build),
                    Message::ProtonRemoved,
                )
            }

            Message::ProtonRemoved(result) => {
                match result {
                    Ok(note) => {
                        self.proton_notice = Some(note);
                        // What is installed just changed, so re-probe rather
                        // than editing the list we happen to be holding.
                        return Ok(self.setup_status());
                    }
                    Err(e) => self.proton_notice = Some(e),
                }
                Task::none()
            }

            Message::ProtonSizes(sizes) => {
                self.proton_sizes.extend(sizes);
                Task::none()
            }
            other => return Err(other),
        })
    }

    /// Download one Proton release into Lightforge's own folder.
    ///
    /// Stays on the page it was asked from: `install_build`, not
    /// `provision::run`, which would go on to build the prefix and install
    /// Battle.net.
    fn install_proton(&mut self, version: String) -> Task<Message> {
        if self.setup_running {
            return Task::none();
        }
        let (tx, rx) = tokio::sync::watch::channel(provision::Progress::default());
        self.setup_rx = Some(rx);
        self.setup_sample = provision::Progress::default();
        self.setup_running = true;
        self.error = None;
        Task::perform(provision::install_build(version, tx), Message::ProtonInstalled)
    }
}

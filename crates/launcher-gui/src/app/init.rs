//! Starting the app: what is read from disk, and what the first frame starts.

use crate::*;

impl Lightforge {
    /// The state the first frame draws, from `dirs`: the user's own, or a
    /// test's scratch. Nothing is started here.
    pub(crate) fn load_state(dirs: Option<AppDirs>) -> Self {
        // Missing: a first run. Unloadable: stop, not save defaults over it.
        let loaded = dirs.as_ref().map(|d| Config::load_or_default(&d.config_file()));
        let config_error = match (&loaded, dirs.as_ref()) {
            (Some(Err(e)), Some(dirs)) => {
                tracing::error!("{} will not load: {}", dirs.config_file().display(), chain(e));
                Some(broken_config(e, &dirs.config_file()))
            }
            _ => None,
        };
        let mut config = match loaded {
            Some(Ok(config)) => config,
            _ => Config::with_default_products(),
        };
        // Seeded for an older config, not saved (`Config::ensure_libraries`).
        if let Err(e) = config.ensure_libraries() {
            tracing::warn!("could not seed the storage libraries: {}", chain(&e));
        }
        let config = config;
        // Honours `blizzard_root`, the same way the CLI does.
        let layout = config.layout().unwrap_or_else(|e| {
            tracing::error!("could not resolve the Blizzard root, using the current directory: {}", chain(&e));
            Layout::with_root(".")
        });
        tracing::info!(
            "config loaded: root {}, {} product(s), {} library(ies)",
            layout.root().display(),
            config.products.len(),
            layout.libraries().all().len(),
        );
        let bnet_icon = layout.battle_net_icon().and_then(tasks::Mark::try_decode);
        // Opened at the chosen size before the screen is known; `fit_window`
        // shrinks it once it is, if it has to.
        let ui_scale = match fit::owned() || config.steamos_use == Some(SteamOsUse::Console) {
            true => 1.0,
            false => f32::from(config.interface_size) / 100.0,
        };
        fit::open_at(ui_scale);

        let choices: Vec<Choice> = config
            .products
            .iter()
            .map(|p| Choice { code: p.code.clone(), label: p.display_name.clone() })
            .collect();
        // The retired beta never opens the app: the live build of its line
        // does, or failing that the next game in the list.
        let first = choices.first().filter(|c| c.code != ProductCode::ClassicBeta).or_else(|| {
            choices
                .iter()
                .find(|c| c.code == ProductCode::Forever)
                .or_else(|| choices.iter().find(|c| c.code != ProductCode::ClassicBeta))
                .or_else(|| choices.first())
        });
        let selected = first.cloned().unwrap_or(Choice {
            code: ProductCode::Retail,
            label: "World of Warcraft".to_owned(),
        });

        // Without XDG directories there is no cache to theme into, and the
        // dashboard renders its own plain look instead of failing to start.
        let pipeline = dirs
            .as_ref()
            .map(|dirs| Pipeline::new(config.asset_origin(), Store::new(dirs.asset_cache_dir())));

        let limit_input = config.download_limit_mbps.map(|v| v.to_string()).unwrap_or_default();
        let download_limit = lightforge_core::tact::download::RateLimit::new(config.download_limit_bytes());
        Self {
            layout,
            dirs,
            config,
            http: Http::new().ok(),
            pipeline,
            manifest: None,
            icons: HashMap::new(),
            last_branch: HashMap::new(),
            catalog: Catalog::builtin(),
            choices,
            selected: selected.clone(),
            local: Local::default(),
            remote: None,
            bgdl: None,
            branding: None,
            art_fade: None,
            seen: HashMap::new(),
            queue: Vec::new(),
            manager_open: false,
            games_filter: GamesFilter::All,
            strip_open: false,
            tile_menu: None,
            tile_hover: None,
            tile_drag: None,
            focus: None,
            focus_return: None,
            focus_resume: None,
            focus_pressed_at: None,
            focus_entering: 0,
            picker_open: None,
            focus_into: None,
            window_focused: true,
            nav_last: None,
            steamos: lightforge_core::runtime::OsRelease::read().is_steamos(),
            steam_shortcut: None,
            app_menu_open: false,
            visited: Vec::new(),
            forward: Vec::new(),
            hints: false,
            bnet_icon,
            gear_open: false,
            client_up: false,
            client_menu_open: false,
            client_phase: ClientPhase::Settled,
            launch_after_client: None,
            client_generation: 0,
            warming: None,
            close_client_after_play: false,
            client_update_retries: 0,
            more_clients: 0,
            update_pending: None,
            latest_build: None,
            client_update: None,
            quitting_client: false,
            quit_client_dialog: None,
            mode_restart: None,
            account: Account::default(),
            account_problem: None,
            own_login_risk: false,
            uninstall_client_dialog: None,
            scan_rx: None,
            scan_sample: lightforge_core::tact::verify::Progress::default(),
            scanning: false,
            deep_cancel: None,
            owed_repair: None,
            scan_for: None,
            repairing: None,
            installed_versions: HashMap::new(),
            // From the start: a client may write the registry unprompted.
            registry_watch: Some(RegistryWatch::new()),
            known_codes: Vec::new(),
            resume_after_play: Vec::new(),
            saved_queue: transfers::Queue::default(),
            config_error,
            queue_frozen: false,
            winding_down: None,
            awake: Awake::Off,
            downloads: SharedDownloads::default(),
            busy: false,
            status: "checking…".to_owned(),
            error: None,
            closing: None,
            screen: Screen::Dashboard,
            setup: None,
            setup_notice: None,
            setup_notice_seen: false,
            wizard: None,
            patch_notes: None,
            splash: None,
            ui_scale,
            ui_scale_gen: 0,
            setup_rx: None,
            setup_sample: provision::Progress::default(),
            setup_running: false,
            setup_after_proton: false,
            limit_input,
            download_limit,
            bnet_limit_input: String::new(),
            proton_notice: None,
            tested_proton_asked: false,
            proton_available: Vec::new(),
            steam_proton_asked: HashSet::new(),
            proton_installer: None,
            proton_sizes: HashMap::new(),
            storage: None,
            storage_measuring: false,
            cache_notice: None,
            location_input: String::new(),
            install_dialog: None,
            uninstall_dialog: None,
            moving: None,
            prefix_folder: String::new(),
            prefix_moving: false,
            prefix_notice: None,
            repair_notice: None,
            companion_install: None,
            companion_game: None,
            cancel_dialog: None,
            update_notice: None,
            newer_release: None,
            origin: lightforge_core::upgrade::Origin::detect(),
            // What a restart starts: the AppImage, not its mount.
            exe: lightforge_core::upgrade::lasting_exe().ok(),
            upgrade: None,
            launcher_check: LauncherCheck::default(),
            diagnostics: Diagnostics::default(),
            delete_after_cancel: Vec::new(),
            discarding: None,
            removing_textures: None,
            launching: None,
            playing: Vec::new(),
            stop_dialog: None,
            version_dialog: None,
            modify_dialog: None,
            launch_when_quiet: None,
            report_dialog: None,
            system: None,
            history: std::collections::VecDeque::new(),
            last_report: None,
            downgrade_dialog: None,
            downgrade_ok: HashSet::new(),
            partitions: Vec::new(),
            drive_notice: None,
            unused: HashMap::new(),
            library_empty: false,
            drive_states: HashMap::new(),
            drive_free: HashMap::new(),
            tools: HostTools::detect(),
            env_editor: iced::widget::text_editor::Content::new(),
            bnet_env_editor: iced::widget::text_editor::Content::new(),
            env_unused: Vec::new(),
            bnet_env_unused: Vec::new(),
            typed_edits: 0,
            refreshes: 0,
            config_unsaved: false,
            bnet_limit_unsaved: false,
            addons: addonwork::Listing::default(),
            token_input: String::new(),
            addon_filter: String::new(),
            addon_remove_armed: None,
            addon_menu_open: None,
            version_picker: None,
            game_settings: None,
            addon_detail: None,
            families: lightforge_core::families::Families::default(),
            addon_auto_done: Vec::new(),
            addon_auto_running: false,
            addon_auto_note: None,
            launch_after_addons: None,
            addon_report_tab: AddonTab::Mine,
            search_seq: 0,
            export_token: String::new(),
            addon_rx: None,
            addon_sample: addonwork::Progress::default(),
            addons_busy: false,
            addon_report: None,
            addon_tab: AddonTab::Mine,
            settings_tab: SettingsTab::General,
            settings_jump: None,
            settings_jump_tries: 0,
            settings_anchor: None,
            settings_layout: SettingsLayout::default(),
            settings_viewport: None,
            search_input: String::new(),
            search: addonwork::SearchOutcome::default(),
            searching: false,
            updates: Vec::new(),
        }
    }

    /// What starts once the state is loaded: probes, restored downloads,
    /// the splash's artwork fetch, and the first run's wizard.
    pub(crate) fn startup_tasks(&mut self) -> Task<Message> {
        // Nothing starts on a config that did not load: no probes against a
        // library it may not describe, and above all no restored download.
        if self.config_error.is_some() {
            // The broken-config screen needs a frame to close.
            return iced::window::oldest().and_then(iced::window::toggle_decorations);
        }
        self.load_tweak_inputs();
        // Before any path resolves: find drives at new mount points, and
        // games a cut-off move left where the config does not look.
        self.refresh_drives();
        self.recover_moves();
        self.restore_queue();

        // What is provisioned decides which screen opens.
        let probe = self.setup_status();
        let installed = self.read_installed_versions();
        let codes = Task::perform(
            tasks::known_codes(self.layout.clone(), self.config.prefix_user.clone()),
            Message::KnownCodes,
        );
        let bnet_limit = Task::perform(
            tasks::battle_net_limit(self.layout.clone(), self.config.prefix_user.clone()),
            Message::BattleNetLimitRead,
        );
        // What was downloading when the app closed carries on, as it does in
        // Battle.net.
        let resume = self.pump();
        let families = self.read_families();
        // Once: the flag is written when the wizard ends.
        let first_run = match self.config.setup_complete {
            true => Task::none(),
            false => wizard::open(self),
        };
        // The splash is this art fetch; the wizard's first slide counts it.
        let artwork = self.open_splash();
        // Switched on together only by hand: each ends the other's session.
        if self.config.own_login && self.config.battle_net_in_background {
            self.config.battle_net_in_background = false;
            self.save_config();
        }
        let client = self.warm_client();
        let account = self.check_account();
        Task::batch([
            self.reload(self.selected.code.clone()),
            families,
            probe,
            installed,
            codes,
            bnet_limit,
            resume,
            artwork,
            client,
            account,
            first_run,
            iced::system::information().map(|info| Message::SystemInfo(Box::new(info))),
        ])
    }
}

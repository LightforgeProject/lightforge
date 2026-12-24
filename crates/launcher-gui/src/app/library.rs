//! Drives, the layout they make, configuration and tweaks.

use crate::*;

/// How long a typed edit waits after the last keystroke before saving.
const SAVE_AFTER_TYPING: std::time::Duration = std::time::Duration::from_millis(750);

impl Lightforge {
    /// The name of this product's drive, when it is one that has gone away.
    pub(crate) fn offline_drive(&self, code: &ProductCode) -> Option<String> {
        let library = self.config.library_of(code)?;
        match self.drive_states.get(&library.id) {
            Some(library::State::Missing) => Some(library.label.clone()),
            _ => None,
        }
    }

    /// Re-read every library's marker and free space, and whether anything is
    /// installed yet. One small file and a `statvfs` per drive, plus two
    /// directory reads.
    pub(crate) fn check_drives(&mut self) {
        self.drive_states = self
            .config
            .libraries
            .iter()
            .map(|library| (library.id.clone(), library.state()))
            .collect();
        self.drive_free = self
            .config
            .libraries
            .iter()
            .filter_map(|library| Some((library.id.clone(), library.disk()?.free)))
            .collect();
        self.library_empty = storage::library_is_empty(&self.layout);
        // Seeded here: Setup shows it before anything is measured.
        if self.location_input.is_empty() {
            self.location_input = self.layout.root().display().to_string();
        }
    }

    /// This product's performance settings.
    pub(crate) fn tweaks(&self) -> Tweaks {
        self.tweaks_of(Scope::Product)
    }

    /// One scope's performance settings.
    pub(crate) fn tweaks_of(&self, scope: Scope) -> Tweaks {
        match scope {
            Scope::Product => self
                .config
                .product(&self.selected.code)
                .map(|p| p.profile.tweaks.clone())
                .unwrap_or_default(),
            Scope::BattleNet => self.config.battle_net_tweaks.clone(),
        }
    }

    /// Change them and persist, which is what every switch on a panel does.
    pub(crate) fn edit_tweaks(&mut self, scope: Scope, edit: impl FnOnce(&mut Tweaks)) {
        self.change_tweaks(scope, edit);
        self.save_config();
    }

    /// [`Self::edit_tweaks`] without the save, for an edit made keystroke by
    /// keystroke.
    pub(crate) fn change_tweaks(&mut self, scope: Scope, edit: impl FnOnce(&mut Tweaks)) {
        match scope {
            Scope::Product => {
                if let Some(product) = self.config.product_mut(&self.selected.code) {
                    edit(&mut product.profile.tweaks);
                }
            }
            Scope::BattleNet => edit(&mut self.config.battle_net_tweaks),
        }
    }

    /// Refill the environment editors from the settings they edit.
    pub(crate) fn load_tweak_inputs(&mut self) {
        use iced::widget::text_editor::Content;
        let env = lightforge_core::tweaks::env_text;
        self.env_editor = Content::with_text(&env(&self.tweaks().env));
        self.bnet_env_editor = Content::with_text(&env(&self.config.battle_net_tweaks.env));
        // Written from parsed settings, so every line parses.
        self.env_unused.clear();
        self.bnet_env_unused.clear();
    }

    /// Re-read what is provisioned, off the UI thread.
    pub(crate) fn setup_status(&self) -> Task<Message> {
        Task::perform(
            provision::status(self.layout.clone(), self.config.clone()),
            |status| Message::SetupStatus(status.map(Box::new)),
        )
    }

    /// Which games Battle.net's registry says are installed, and at what version.
    pub(crate) fn read_installed_versions(&self) -> Task<Message> {
        Task::perform(tasks::installed_versions(self.config.clone(), self.layout.clone()), Message::InstalledVersions)
    }

    /// Which tile each product belongs to, for the games Battle.net runs.
    pub(crate) fn read_families(&self) -> Task<Message> {
        Task::perform(
            tasks::game_families(self.layout.clone(), self.config.prefix_user.clone(), self.config.region),
            |families| Message::FamiliesRead(Box::new(families)),
        )
    }

    /// Bring the header's list back in line with the configured products.
    ///
    /// Reconciled, not appended: adoption can add products.
    pub(crate) fn sync_choices(&mut self) {
        self.choices = self
            .config
            .products
            .iter()
            .map(|p| Choice { code: p.code.clone(), label: p.display_name.clone() })
            .collect();
        // A game opened from Add a game is shown without being in the band;
        // it stays shown until something else is picked.
        let previewing = self.catalog.get(&self.selected.code).is_some();
        if !previewing && !self.choices.iter().any(|c| c.code == self.selected.code) {
            if let Some(first) = self.choices.first().cloned() {
                self.selected = first;
            }
        }
    }

    /// Put the game on screen into the band, if it was only being looked at.
    ///
    /// Before anything starts for it, so it has somewhere to report.
    pub(crate) fn track_selected(&mut self) {
        if self.choices.iter().any(|c| c.code == self.selected.code) {
            return;
        }
        let choice = self.selected.clone();
        if self.config.product(&choice.code).is_none() {
            self.config.products.push(Product::new(choice.code.clone(), choice.label.clone()));
            self.save_config();
        }
        self.choices.push(choice);
    }

    /// Rebuild the layout from the config, after a library is added, removed,
    /// made main, or assigned to a product.
    pub(crate) fn rebuild_layout(&mut self) {
        if let Ok(layout) = self.config.layout() {
            self.layout = layout;
        }
    }

    /// [`Self::rebuild_layout`] after games changed place on disk, by a move or
    /// a library found at a new mount point. Their addon ledgers go along;
    /// see [`manage::carry_ledger`].
    pub(crate) fn follow_games(&mut self) {
        let before = self.layout.clone();
        self.rebuild_layout();
        let Some(dirs) = self.dirs.as_ref() else { return };
        for code in self.config.products.iter().map(|p| &p.code) {
            let (from, to) = (before.addons_dir(code), self.layout.addons_dir(code));
            if let Err(e) = manage::carry_ledger(dirs.data_dir(), code, &from, &to) {
                tracing::warn!("{}'s addon ledger stayed at {}: {e}", code.as_str(), from.display());
            }
        }
    }

    /// Point each game a renamed move left behind the config at its new
    /// library: the run stopped before the config was saved.
    pub(crate) fn recover_moves(&mut self) {
        let codes: Vec<ProductCode> = self.config.products.iter().map(|p| p.code.clone()).collect();
        let mut recovered = Vec::new();
        for code in codes {
            let Some(library) = lightforge_core::migrate::stranded(&self.layout, &code) else {
                continue;
            };
            tracing::warn!("{} was moved to {} but the config still named its old library; following it", code.as_str(), library.label);
            if let Some(product) = self.config.product_mut(&code) {
                product.profile.library = Some(library.id.clone());
            }
            recovered.push(code);
        }
        if recovered.is_empty() || !self.save_config() {
            return;
        }
        self.follow_games();
        for code in &recovered {
            lightforge_core::migrate::settled(&self.layout, code);
        }
    }

    /// Re-read the mount table: which partitions could be added, and whether a
    /// library that was absent has come back somewhere else.
    ///
    /// A drive back at `/run/media/user/games1` is found by its marker.
    pub(crate) fn refresh_drives(&mut self) {
        let settled = self.config.settle_claims();
        let mut moved = false;
        for library in &mut self.config.libraries {
            if library.state() != library::State::Missing {
                continue;
            }
            if let Some(found) = library::relocate(library) {
                library.games = found;
                library.probe();
                moved = true;
            }
        }
        if moved || settled {
            self.save_config();
        }
        if moved {
            self.follow_games();
        }
        self.partitions = library::partitions(&self.config.libraries);
        self.check_drives();
    }

    /// Add the partition at `index` as a library.
    pub(crate) fn add_drive(&mut self, index: usize) -> Result<(), String> {
        let Some(partition) = self.partitions.get(index).cloned() else {
            return Err("that drive is no longer there".to_owned());
        };
        let (games_letter, wow_letter) = library::allocate_letters(&self.config.libraries)
            .ok_or_else(|| library::LibraryError::NoLettersLeft.to_string())?;
        let mut library = library::Library::on_partition(
            &partition.point,
            partition.label.clone(),
            partition.uuid.clone(),
        );
        library.games_letter = games_letter;
        library.wow_letter = wow_letter;
        library.claim().map_err(|e| chain(&e))?;
        if self.config.libraries.iter().any(|l| l.id == library.id) {
            return Err(format!("{} is already a Lightforge drive", partition.label));
        }
        self.config.libraries.push(library);
        self.save_config();
        self.rebuild_layout();
        if lightforge_core::prefix::PrefixStatus::inspect(&self.layout).initialized {
            lightforge_core::prefix::link_libraries(&self.layout).map_err(|e| chain(&e))?;
        }
        Ok(())
    }

    /// Take a drive off Lightforge's list. Nothing on it is deleted, the
    /// games are still there, and re-adding the drive picks them back up by
    /// its marker.
    pub(crate) fn remove_drive(&mut self, id: &str) -> Result<(), String> {
        let Some(library) = self.config.libraries.iter().find(|l| l.id == id).cloned() else {
            return Ok(());
        };
        if library.is_default && self.config.libraries.len() > 1 {
            return Err("make another drive the default one first".to_owned());
        }
        if self.config.libraries.len() == 1 {
            return Err("this is the only drive Lightforge has".to_owned());
        }
        if storage::holds_wow(&self.layout, &library) {
            return Err(format!(
                "{} holds a World of Warcraft install: uninstall it first",
                library.label
            ));
        }
        if self.config.own_login {
            if let Some((game, _)) = lightforge_core::standalone::folders_in(&library).first() {
                return Err(format!("{} holds {}: uninstall it first", library.label, game.folder));
            }
        }
        // The links stay until the next provision; a dangling one is inert.
        self.config.libraries.retain(|l| l.id != id);
        for product in &mut self.config.products {
            if product.profile.library.as_deref() == Some(id) {
                product.profile.library = None;
            }
        }
        self.save_config();
        self.rebuild_layout();
        Ok(())
    }

    /// Work out each library's unused game data, off the UI thread. A
    /// library being freed right now is left to finish.
    pub(crate) fn check_unused(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for library in &self.config.libraries {
            let install = self.layout.wow_install_in(library);
            if matches!(self.unused.get(&library.id), Some(UnusedData::Freeing { .. })) {
                continue;
            }
            if !install.join(".build.info").is_file() {
                self.unused.remove(&library.id);
                continue;
            }
            self.unused.insert(library.id.clone(), UnusedData::Checking);
            let id = library.id.clone();
            tasks.push(Task::perform(tasks::unused_plan(self.http.clone(), install), move |result| {
                Message::UnusedPlanned(id.clone(), result)
            }));
        }
        Task::batch(tasks)
    }

    /// Re-measure what Settings > Storage shows, off the UI thread.
    pub(crate) fn measure_storage(&mut self) -> Task<Message> {
        let Some(dirs) = self.dirs.clone() else {
            return Task::none();
        };
        self.storage_measuring = true;
        Task::perform(tasks::storage(self.layout.clone(), dirs), |report| {
            Message::StorageMeasured(Box::new(report))
        })
    }

    /// Point the library at the typed location.
    ///
    /// Only while nothing is installed: otherwise it is a data migration.
    pub(crate) fn relocate(&mut self) -> Result<(), String> {
        let path = parse_path(&self.location_input)?;
        if path == self.layout.root() {
            return Ok(());
        }
        let downloading = self.queue.iter().any(|d| matches!(d.stage, Stage::Running { .. }));
        if self.setup_running || downloading {
            return Err("wait for setup and downloads to finish first".to_owned());
        }
        if !storage::library_is_empty(&self.layout) {
            return Err("the current library has games or a prefix in it; moving an \
                        installed library is not supported yet"
                .to_owned());
        }

        let default = Layout::default_for_user().ok();
        self.config.blizzard_root = match default.as_ref().map(Layout::root) {
            Some(root) if root == path => None,
            _ => Some(path.clone()),
        };
        // The first library follows the root when it was under it.
        let old = self.layout.games_root();
        if let Some(main) = self.config.libraries.iter_mut().find(|l| l.is_default) {
            if main.games == old {
                main.games = path.join("games");
                main.claimed = false;
                main.probe();
            }
        }
        self.save_config();
        self.rebuild_layout();
        self.check_drives();
        self.location_input = path.display().to_string();
        self.error = None;
        Ok(())
    }

    /// Persist the config, surfacing a write failure instead of swallowing it.
    /// False when the file on disk was left as it was.
    pub(crate) fn save_config(&mut self) -> bool {
        // Never over a file that did not load: it is the user's to fix.
        if self.config_error.is_some() {
            return false;
        }
        let Some(dirs) = self.dirs.as_ref() else {
            self.error = Some("no config directory available".into());
            return false;
        };
        match self.config.save(&dirs.config_file()) {
            Ok(()) => {
                self.config_unsaved = false;
                true
            }
            Err(e) => {
                self.error = Some(Problem::of(&e));
                false
            }
        }
    }

    /// Save a typed setting once typing pauses: a save is a full rewrite with
    /// two fsyncs, on this thread.
    pub(crate) fn save_once_typing_pauses(&mut self) -> Task<Message> {
        self.config_unsaved = true;
        self.after_typing_pauses()
    }

    pub(crate) fn after_typing_pauses(&mut self) -> Task<Message> {
        self.typed_edits += 1;
        let edit = self.typed_edits;
        Task::perform(async { tokio::time::sleep(SAVE_AFTER_TYPING).await }, move |()| Message::TypingPaused(edit))
    }

    /// Megabits per second; none when the field is empty or zero.
    pub(crate) fn typed_battle_net_limit(&self) -> Option<u64> {
        self.bnet_limit_input.trim().parse::<u64>().ok().filter(|v| *v > 0)
    }

    /// The Battle.net download limit as typed, written into its config.
    pub(crate) fn write_battle_net_limit(&mut self) -> Task<Message> {
        self.bnet_limit_unsaved = false;
        Task::perform(
            tasks::set_battle_net_limit(self.layout.clone(), self.config.prefix_user.clone(), self.typed_battle_net_limit()),
            Message::BattleNetLimitWritten,
        )
    }
}

//! One game's own settings: versions, backups, launch settings, textures.

use crate::*;

/// How long a typed edit waits after the last keystroke before saving.
const ENV_SAVE_AFTER: std::time::Duration = std::time::Duration::from_millis(750);

impl Lightforge {
    pub(crate) fn update_game(&mut self, message: Message) -> Result<Task<Message>, Message> {
        self.update_game_version(message)
            .or_else(|m| self.update_game_settings(m))
            .or_else(|m| self.update_optional_content(m))
            .or_else(|m| self.update_backups(m))
    }

    /// Which build is installed, and modifying an install.
    fn update_game_version(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::PickVersion(provider, id, name, installed) => {
                self.addon_menu_open = None;
                self.version_picker = Some(VersionPicker {
                    provider: provider.clone(),
                    id: id.clone(),
                    name,
                    installed,
                    builds: None,
                    problem: None,
                });
                Task::perform(
                    addonwork::versions(
                        self.http.clone(),
                        self.selected.code.clone(),
                        provider,
                        id,
                    ),
                    |result| Message::VersionsListed(Box::new(result)),
                )
            }

            Message::VersionsListed(result) => {
                // Dropped if the picker was closed meanwhile.
                if let Some(picker) = self.version_picker.as_mut() {
                    match *result {
                        Ok(builds) => picker.builds = Some(builds),
                        Err(e) => {
                            picker.builds = Some(Vec::new());
                            picker.problem = Some(e);
                        }
                    }
                }
                Task::none()
            }

            Message::CancelVersionPicker => {
                self.version_picker = None;
                Task::none()
            }

            Message::ShowInExplorer => {
                self.gear_open = false;
                let dir = self.layout.wow_install(&self.selected.code);
                if let Err(e) = tasks::open_path(dir) {
                    self.error = Some(e.into());
                }
                Task::none()
            }

            Message::AskGameVersion => {
                self.gear_open = false;
                self.version_dialog = Some(VersionDialog {
                    label: self.selected.label.clone(),
                    version: self.local.version.clone().unwrap_or_else(|| "unknown".to_owned()),
                    location: self.layout.wow_install(&self.selected.code).display().to_string(),
                });
                Task::none()
            }

            Message::CloseGameVersion => {
                self.version_dialog = None;
                Task::none()
            }

            Message::AskModifyInstall => {
                self.gear_open = false;
                let code = self.selected.code.clone();
                let current = self.config.locale_for(&code).to_owned();
                self.modify_dialog = Some(ModifyDialog {
                    code,
                    label: self.selected.label.clone(),
                    locale: current.clone(),
                    current,
                });
                Task::none()
            }

            Message::ModifyLocale(locale) => {
                if let Some(dialog) = self.modify_dialog.as_mut() {
                    dialog.locale = locale;
                }
                Task::none()
            }

            Message::ModifyCancel => {
                self.modify_dialog = None;
                Task::none()
            }

            Message::ModifyStart => {
                let Some(dialog) = self.modify_dialog.take() else {
                    return Ok(Task::none());
                };
                if dialog.locale == dialog.current {
                    return Ok(Task::none());
                }
                let Some(product) = self.config.product_mut(&dialog.code) else {
                    self.error = Some(format!("{} is not a managed game", dialog.label).into());
                    return Ok(Task::none());
                };
                product.profile.locale = Some(dialog.locale);
                self.save_config();
                // The download plans against the new language and fetches
                // only what the store lacks.
                self.enqueue_for(dialog.code)
            }
            other => return Err(other),
        })
    }

    /// The Game Settings card: opening it, its switches and its environment editor.
    fn update_game_settings(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::LoginRegionPicked(portal) => {
                let code = self.selected.code.clone();
                // The client rewrites Config.wtf on exit, undoing the change.
                if self.session(&code).is_some() {
                    self.error = Some("close the game before changing its region".to_owned().into());
                    return Ok(Task::none());
                }
                let file = self.layout.wtf_dir(&code).join("Config.wtf");
                match lightforge_core::portal::set(&file, portal) {
                    Ok(()) => self.local.portal = Some(portal),
                    Err(e) => self.error = Some(format!("{}: {e}", file.display()).into()),
                }
                // The region's own build may differ during a rollout.
                self.reload(code)
            }

            Message::OpenGameSettings => {
                self.close_panels();
                self.game_settings = Some(GameSettings {
                    code: self.selected.code.clone(),
                    label: self.selected.label.clone(),
                    backups: None,
                    working: false,
                    confirm: None,
                    note: None,
                    textures_found: None,
                    textures: TexturesStep::Idle,
                    move_to: None,
                    leftovers: lightforge_core::migrate::leftovers(&self.layout, &self.selected.code),
                    leftover_confirm: None,
                    cache_cleared: false,
                });
                // Up to beta.14 the texture pack was fetched on request; a
                // store still holding some of it gets a Delete.
                let code = self.selected.code.clone();
                Task::batch([
                    self.list_backups(),
                    Task::perform(
                        tasks::offerings(
                            self.http.clone(),
                            code.clone(),
                            self.build_region(&code),
                            Some(self.layout.wow_install(&code)),
                        ),
                        move |result| Message::TexturesFound(code.clone(), Box::new(result)),
                    ),
                ])
            }

            Message::CloseGameSettings => {
                self.game_settings = None;
                Task::none()
            }

            Message::FromGameSettings(message) => {
                self.game_settings = None;
                self.update(*message)
            }

            Message::Tweak(scope, which, on) => {
                self.edit_tweaks(scope, |tweaks| match which {
                    // `Some`: the default is on, so off must be recorded.
                    Tweak::GamePerformance => tweaks.game_performance = Some(on),
                    Tweak::MangoHud => tweaks.mangohud = on,
                    Tweak::Wayland => tweaks.wayland = on,
                    Tweak::NvidiaGpu => tweaks.nvidia_gpu = on,
                });
                Task::none()
            }

            Message::NvapiPicked(choice) => {
                self.edit_tweaks(Scope::Product, |tweaks| tweaks.nvapi = choice);
                Task::none()
            }

            Message::MultiboxToggled(on) => {
                if let Some(product) = self.config.product_mut(&self.selected.code) {
                    product.profile.multibox = on.then_some(1);
                }
                self.save_config();
                Task::none()
            }

            Message::MultiboxClientsPicked(count) => {
                if let Some(product) = self.config.product_mut(&self.selected.code) {
                    product.profile.multibox = Some(count);
                }
                self.save_config();
                Task::none()
            }

            Message::EnvEdit(scope, action) => {
                let editor = match scope {
                    Scope::Product => &mut self.env_editor,
                    Scope::BattleNet => &mut self.bnet_env_editor,
                };
                let edited = action.is_edit();
                editor.perform(action);
                if !edited {
                    return Ok(Task::none());
                }
                // The lines that parse apply as typed; bad ones show under it.
                let (env, _) = lightforge_core::tweaks::parse_env(&editor.text());
                self.change_tweaks(scope, |tweaks| tweaks.env = env);
                self.save_once_typing_pauses()
            }

            Message::LaunchOptionsTyped(line) => {
                if let Some(product) = self.config.product_mut(&self.selected.code) {
                    product.profile.launch_options = line;
                }
                self.save_once_typing_pauses()
            }

            Message::EnvSettled(edit) => {
                if edit == self.env_edits && self.env_unsaved {
                    self.save_config();
                }
                Task::none()
            }
            Message::ClearGameCache => {
                let Some(settings) = self.game_settings.as_ref() else {
                    return Ok(Task::none());
                };
                if self.in_play() {
                    self.error = Some("close the game first".into());
                    return Ok(Task::none());
                }
                let cache = self.layout.product_dir(&settings.code).join("Cache");
                Task::perform(tasks::clear_game_cache(cache), Message::GameCacheCleared)
            }
            Message::GameCacheCleared(result) => {
                match result {
                    Ok(()) => {
                        if let Some(settings) = self.game_settings.as_mut() {
                            settings.cache_cleared = true;
                        }
                    }
                    Err(e) => self.error = Some(e.into()),
                }
                Task::none()
            }
            other => return Err(other),
        })
    }

    /// Save a typed edit, of the environment or the launch options, once typing
    /// pauses: a save is a full rewrite with two fsyncs, on this thread.
    fn save_once_typing_pauses(&mut self) -> Task<Message> {
        self.env_edits += 1;
        self.env_unsaved = true;
        let edit = self.env_edits;
        Task::perform(async { tokio::time::sleep(ENV_SAVE_AFTER).await }, move |()| Message::EnvSettled(edit))
    }

    /// High-resolution textures an earlier opt-in left on disk: finding and deleting them.
    fn update_optional_content(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::TexturesFound(code, result) => {
                if let (Ok(offerings), Some(settings)) = (&*result, self.game_settings.as_mut()) {
                    if settings.code == code {
                        settings.textures_found = offerings
                            .optional_present
                            .iter()
                            .find(|(tag, _)| tag == HIGH_RES)
                            .map(|(_, bytes)| *bytes)
                            .filter(|bytes| *bytes > 0);
                    }
                }
                Task::none()
            }

            Message::DeleteTextures => {
                let Some(settings) = self.game_settings.as_mut() else {
                    return Ok(Task::none());
                };
                settings.note = None;
                settings.textures = TexturesStep::Planning;
                let code = settings.code.clone();
                Task::perform(
                    tasks::optional_plan(self.http.clone(), self.layout.clone(), code.clone(), HIGH_RES.to_owned()),
                    move |result| Message::OptionalPlanned(code.clone(), result.map(Box::new)),
                )
            }

            Message::OptionalPlanned(code, result) => {
                // Planned for the popup's product: a plan landing in another
                // product's popup would be carried out on that install.
                if let Some(settings) = self.game_settings.as_mut().filter(|s| s.code == code) {
                    settings.textures = TexturesStep::Idle;
                    match result {
                        // Everything found is shared with a build still on disk.
                        Ok(plan) if plan.entries.is_empty() => {
                            settings.textures_found = None;
                            settings.note = Some(Ok(
                                "Nothing to delete: another installed version uses these files.".to_owned(),
                            ))
                        }
                        Ok(plan) => settings.textures = TexturesStep::Ask(plan),
                        Err(e) => {
                            settings.note = Some(Err(format!("Could not list the texture files: {e}")))
                        }
                    }
                }
                Task::none()
            }

            Message::KeepOptional => {
                if let Some(settings) = self.game_settings.as_mut() {
                    settings.textures = TexturesStep::Idle;
                }
                Task::none()
            }

            Message::RemoveOptional => {
                let Some(code) = self.game_settings.as_ref().map(|s| s.code.clone()) else {
                    return Ok(Task::none());
                };
                let held = match self.store_writer() {
                    Some(what) => Some(format!("Wait for {what} to finish.")),
                    // Queued or paused, it would resume on rewritten archives.
                    None if self.downloading_into(&self.layout.wow_install(&code)) => {
                        Some("A download is writing to this install; wait for it.".to_owned())
                    }
                    None => None,
                };
                let layout = self.layout.clone();
                let Some(settings) = self.game_settings.as_mut() else {
                    return Ok(Task::none());
                };
                if let Some(held) = held {
                    settings.note = Some(Err(held));
                    return Ok(Task::none());
                }
                let TexturesStep::Ask(plan) = std::mem::take(&mut settings.textures) else {
                    return Ok(Task::none());
                };
                settings.note = None;
                self.removing_textures = Some(code.clone());
                Task::perform(
                    tasks::optional_remove(self.config.clone(), layout, code.clone(), *plan),
                    move |result| Message::OptionalRemoved(code.clone(), result),
                )
            }

            Message::OptionalRemoved(code, result) => {
                self.removing_textures = None;
                if let Some(settings) = self.game_settings.as_mut().filter(|s| s.code == code) {
                    if result.is_ok() {
                        settings.textures_found = None;
                    }
                    settings.note = Some(match result {
                        Ok(freed) => Ok(format!("Deleted the textures, {} freed.", size_of(freed))),
                        Err(e) => Err(e.to_string()),
                    });
                }
                self.pump()
            }
            other => return Err(other),
        })
    }

    /// WTF backups: listing, taking, restoring, deleting.
    fn update_backups(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::BackupsListed(code, result) => {
                // Dropped if the popup closed, or moved to another game, while
                // the listing was out.
                if let Some(settings) = self.game_settings.as_mut().filter(|s| s.code == code) {
                    match result {
                        Ok(backups) => settings.backups = Some(backups),
                        Err(e) => {
                            settings.backups = Some(Vec::new());
                            settings.note = Some(Err(e));
                        }
                    }
                }
                Task::none()
            }

            Message::BackupNow => {
                let Some(settings) = self.game_settings.as_mut() else {
                    return Ok(Task::none());
                };
                settings.working = true;
                settings.confirm = None;
                let code = settings.code.clone();
                Task::perform(
                    tasks::create_backup(self.layout.clone(), code.clone()),
                    move |result| Message::BackupFinished(code.clone(), result),
                )
            }

            Message::AskRestore(archive) => {
                if let Some(settings) = self.game_settings.as_mut() {
                    settings.confirm = Some((archive, BackupAction::Restore));
                }
                Task::none()
            }

            Message::AskDeleteBackup(archive) => {
                if let Some(settings) = self.game_settings.as_mut() {
                    settings.confirm = Some((archive, BackupAction::Delete));
                }
                Task::none()
            }

            Message::ConfirmDeleteBackup => {
                let Some(settings) = self.game_settings.as_mut() else {
                    return Ok(Task::none());
                };
                let Some((archive, BackupAction::Delete)) = settings.confirm.take() else {
                    return Ok(Task::none());
                };
                settings.working = true;
                let code = settings.code.clone();
                Task::perform(
                    tasks::delete_backup(self.layout.clone(), code.clone(), archive),
                    move |result| Message::BackupFinished(code.clone(), result),
                )
            }

            Message::CancelRestore => {
                if let Some(settings) = self.game_settings.as_mut() {
                    settings.confirm = None;
                }
                Task::none()
            }

            Message::ConfirmRestore(account) => {
                let Some(settings) = self.game_settings.as_mut() else {
                    return Ok(Task::none());
                };
                let Some((archive, BackupAction::Restore)) = settings.confirm.take() else {
                    return Ok(Task::none());
                };
                settings.working = true;
                let code = settings.code.clone();
                Task::perform(
                    tasks::restore_backup(self.layout.clone(), code.clone(), archive, account),
                    move |result| Message::BackupFinished(code.clone(), result),
                )
            }

            Message::BackupFinished(code, result) => {
                let Some(settings) = self.game_settings.as_mut().filter(|s| s.code == code) else {
                    return Ok(Task::none());
                };
                settings.working = false;
                settings.note = Some(result);
                // Either outcome can have changed the list: a restore adds
                // the backup of what it replaced.
                self.list_backups()
            }
            other => return Err(other),
        })
    }
}

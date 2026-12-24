//! The Game Settings popup: launch options, environment, files and backups.

use crate::*;
use iced::widget::{column, text_editor};

impl Lightforge {
    /// The Game Settings popup.
    ///
    /// Rows shaped as in Settings; sections scroll under a fixed title.
    pub(crate) fn game_settings_card<'a>(&'a self, settings: &'a GameSettings) -> Element<'a, Message> {
        // The figure is [`WINDOW_MIN`]'s height less the title, the footer and
        // the padding.
        const SECTIONS_MAX: f32 = 560.0;

        let mut sections = column![
            section("Performance", self.performance_group()),
            section("Graphics", self.graphics_group(settings)),
            section("Environment", self.environment_group(Scope::Product)),
            section("Launch options", self.launch_options_group()),
        ]
        .spacing(theme::LG);
        // Extra clients are direct starts: only a game Lightforge installs has one.
        if self.kind_of(&settings.code) == Kind::Managed {
            sections = sections.push(section("Multi-box", self.multibox_group(&settings.code)));
        }
        sections = sections
            .push(section("Game", self.game_group(settings)))
            .push(section("Proton", self.proton_group(settings)));
        // Neither exists for a standalone game.
        if self.kind_of(&settings.code) != Kind::Standalone {
            if self.config.addon_manager {
                sections = sections.push(section("Addons", self.addons_group()));
            }
            sections = sections.push(section("Backups", self.backups_group(settings)));
        }

        let actions = row![
            Space::new().width(Length::Fill),
            secondary("Close", Message::CloseGameSettings).enabled(true),
        ]
        .align_y(Alignment::Center);

        let mut heading = column![
            text("Game Settings").size(theme::TITLE),
            muted(settings.label.clone(), theme::LABEL),
        ]
        .spacing(theme::XS);
        // Battle.net starts the game with its own Proton and settings.
        if self.plays_via_battle_net(&settings.code) {
            heading = heading.push(muted(
                "In Seamless Battle.net Mode PLAY goes through Battle.net and its settings; these apply to Launch via Lightforge.".to_owned(),
                theme::CAPTION,
            ));
        }

        dialog_card(
            680.0,
            column![
                heading,
                container(focus::region(
                    "game settings",
                    scrollable(sections)
                        .direction(scrollable::Direction::Vertical(theme::scrollbar_shape()))
                        .style(theme::scrollbar),
                ))
                .max_height(SECTIONS_MAX),
                actions,
            ]
            .spacing(theme::LG),
        )
    }

    /// A switch for a tool that may not be installed: dimmed, and said so,
    /// when it is missing, not gone, so nobody wonders where it went.
    pub(crate) fn tool_switch<'a>(
        &self,
        key: &'static str,
        available: bool,
        on: bool,
        scope: Scope,
        which: Tweak,
    ) -> Element<'a, Message> {
        match available {
            true => clickable(
                key,
                iced::widget::toggler(on)
                    .on_toggle(move |on| Message::Tweak(scope, which, on))
                    .size(theme::tap_text(20.0))
                    .style(theme::switch),
            ),
            false => iced::widget::toggler(false)
                .size(theme::tap_text(20.0))
                .style(theme::switch)
                .into(),
        }
    }

    /// CPU profile and overlay, the two things a launch wraps the game in.
    fn performance_group(&self) -> Element<'_, Message> {
        let tweaks = self.tweaks();
        let tools = &self.tools;
        let scope = Scope::Product;

        setting_group([
            setting(
                "CPU performance profile",
                match tools.game_performance {
                    Some(_) => "Holds the CPU on its performance profile while the game runs.",
                    None => "Needs CachyOS' game-performance, which is not installed.",
                },
                self.hint(
                    "game-performance is a small script that sets the CPU's performance \
                     profile for as long as the game runs. On by default wherever it is found.",
                ),
                self.tool_switch(
                    "game performance",
                    tools.game_performance.is_some(),
                    tweaks.wants_game_performance() && tools.game_performance.is_some(),
                    scope,
                    Tweak::GamePerformance,
                ),
            ),
            setting(
                "MangoHud overlay",
                match tools.mangohud {
                    Some(_) => "Frame rate and frame times drawn over the game.",
                    None => "Needs MangoHud, which is not installed.",
                },
                None,
                self.tool_switch(
                    "mangohud",
                    tools.mangohud.is_some(),
                    tweaks.mangohud && tools.mangohud.is_some(),
                    scope,
                    Tweak::MangoHud,
                ),
            ),
            setting(
                "Shader cache",
                "Compiled shaders kept for this game. Clear it after changing Proton.",
                None,
                secondary("Clear", Message::ClearShaderCache).enabled(true),
            ),
        ])
    }

    /// How the game reaches the screen.
    fn graphics_group<'a>(&'a self, settings: &'a GameSettings) -> Element<'a, Message> {
        let tweaks = self.tweaks();
        let scope = Scope::Product;

        let mut rows = vec![setting(
            "Wayland backend",
            wayland_about(&self.tools),
            self.hint("Newer and less travelled than the X11 path, so it is off until asked for."),
            self.tool_switch(
                "wayland",
                self.tools.wayland,
                tweaks.wayland && self.tools.wayland,
                scope,
                Tweak::Wayland,
            ),
        )];
        if self.tools.hybrid {
            rows.push(setting(
                "Run on the NVIDIA GPU",
                "Renders on the NVIDIA card instead of the integrated one.",
                self.hint("Through the driver's PRIME render offload. Faster, and uses more power."),
                self.tool_switch("nvidia gpu", true, tweaks.nvidia_gpu, scope, Tweak::NvidiaGpu),
            ));
        }
        if self.tools.nvidia_card {
            rows.push(setting(
                "NVIDIA features",
                "Reflex and other NVIDIA-only options, through DXVK-NVAPI.",
                self.hint(
                    "Proton's choice depends on the build: GE-Proton turns it on, Valve's \
                     Proton only for games it knows. Without it a game takes the card for an \
                     AMD one. On nouveau, try Off if the game freezes the system.",
                ),
                self.picker(
                    "nvapi".to_owned(),
                    lightforge_core::tweaks::Nvapi::ALL.to_vec(),
                    Some(tweaks.nvapi),
                    "",
                    Message::NvapiPicked,
                    Length::Fixed(200.0),
                    theme::BODY,
                ),
            ));
        }

        // Only where an earlier opt-in left the pack on disk.
        if let Some(bytes) = settings.textures_found {
            let removing = self.removing_textures.as_ref() == Some(&settings.code);
            let working = removing || matches!(settings.textures, TexturesStep::Planning);
            let about = match &settings.textures {
                _ if removing => {
                    "Deleting the textures. This rewrites game archives and takes a minute."
                        .to_owned()
                }
                TexturesStep::Planning => "Working out what can be deleted…".to_owned(),
                _ => format!(
                    "{} on disk from an earlier download. Lightforge no longer \
                     downloads or updates them.",
                    size_of(bytes)
                ),
            };
            let delete = secondary("Delete", Message::DeleteTextures)
                .enabled(!working && !self.locked() && !matches!(settings.textures, TexturesStep::Ask(_)));
            rows.push(setting("High-resolution textures", about, None, delete));

            // The question, in the group it belongs to, once it is asked.
            if let TexturesStep::Ask(plan) = &settings.textures {
                rows.push(setting(
                    "Delete the texture files?",
                    format!(
                        "Deleting them frees {} and leaves everything else alone.",
                        size_of(plan.freed)
                    ),
                    None,
                    row![
                        secondary("Keep them", Message::KeepOptional).enabled(true),
                        action_button("Delete", theme::ERROR, Message::RemoveOptional)
                            .enabled(!self.locked()),
                    ]
                    .spacing(theme::SM),
                ));
            }
        }

        setting_group(rows)
    }

    /// The environment-variable editor of one scope, with what is wrong in it.
    pub(crate) fn environment_group(&self, scope: Scope) -> Element<'_, Message> {
        let (content, unused) = match scope {
            Scope::Product => (&self.env_editor, &self.env_unused),
            Scope::BattleNet => (&self.bnet_env_editor, &self.bnet_env_unused),
        };
        let key = match scope {
            Scope::Product => "environment",
            Scope::BattleNet => "bnet environment",
        };

        let mut body = column![
            muted("Extra environment variables for the launch, one KEY=value per line.".to_owned(), theme::LABEL),
            clickable(
                key,
                text_editor(content)
                    .placeholder("DXVK_HUD=fps")
                    .on_action(move |action| Message::EnvEdit(scope, action))
                    .height(Length::Fixed(theme::BODY * 1.4 * 5.0 + theme::SM * 2.0))
                    .style(theme::editor)
                    .size(theme::BODY)
                    .padding(theme::SM),
            ),
        ]
        .spacing(theme::SM);

        if !unused.is_empty() {
            body = body.push(
                text(format!("Not used: {}", unused.join(", ")))
                    .size(theme::LABEL)
                    .color(theme::ERROR),
            );
        }
        body = body.extend(
            self.hint(
                "Applied last, so a line here wins over the switches above. Lines starting \
                 with # are ignored.",
            )
            .map(Element::from),
        );

        setting_card(body)
    }

    /// Steam-style launch options: one line, `%command%` where the game goes.
    fn launch_options_group(&self) -> Element<'_, Message> {
        use lightforge_core::launch_options::script;

        let line = self.config.product(&self.selected.code).map_or("", |p| p.profile.launch_options.as_str());

        let mut body = column![clickable(
            "launch options",
            text_input("kcalc & %command%; pkill -x kcalc", line)
                .on_input(Message::LaunchOptionsTyped)
                .style(theme::field)
                .size(theme::BODY)
                .padding(theme::SM),
        )]
        .spacing(theme::SM);

        if !line.trim().is_empty() && script(line).is_none() {
            body = body.push(text("Not used: it needs %command% where the game goes").size(theme::LABEL).color(theme::ERROR));
        }
        body = body.extend(
            self.hint(match self.config.own_login {
                true => "As on Steam, %command% is the game. Runs through sh on this computer. Keep %command% in the foreground.",
                false => {
                    "As on Steam, %command% is the game. Runs through sh on this computer; when Battle.net starts \
                     the game, the line runs once it is up. Keep %command% in the foreground."
                }
            })
            .map(Element::from),
        );

        setting_card(body)
    }

    /// Several clients of the game at once, each signed in by hand.
    fn multibox_group(&self, code: &ProductCode) -> Element<'_, Message> {
        let count = self.multibox(code);
        let mut rows = vec![setting(
            "Multi-box",
            "Run more than one client of this game at once.",
            self.hint(
                "Every client after the first starts through Lightforge in a window, with its own \
                 Config-2.wtf and on, so it asks for a login. While the game runs, Launch additional \
                 client adds one more, up to five.",
            ),
            switch("multibox", count.is_some(), Message::MultiboxToggled),
        )];
        if count.is_some() {
            rows.push(setting(
                "Clients on PLAY",
                match self.config.battle_net_in_background {
                    true => "How many start together. The first goes through Battle.net in Seamless mode.",
                    false => "How many start together.",
                },
                None,
                self.picker(
                    "multibox clients".to_owned(),
                    (1..=lightforge_core::multibox::MAX_CLIENTS).collect(),
                    count,
                    "",
                    Message::MultiboxClientsPicked,
                    Length::Fixed(120.0),
                    theme::BODY,
                ),
            ));
        }
        setting_group(rows)
    }

    /// Where the game lives, and what can be done to the files there.
    fn game_group<'a>(&'a self, settings: &'a GameSettings) -> Element<'a, Message> {
        let can = self.can_maintain();
        if self.kind_of(&settings.code) == Kind::Standalone {
            return self.standalone_group(settings, can);
        }
        let dir = self.layout.product_dir(&settings.code);
        let shown = home_relative(&dir);

        let mut rows = vec![
            setting(
                "Location",
                shown,
                None,
                secondary("Show in Explorer", Message::OpenFiles).enabled(true),
            ),
            self.drive_row(settings, can.move_game),
        ];
        rows.extend(self.leftover_rows(settings, can.move_game));
        rows.extend([
            setting(
                "Game files",
                "Check them against the build and fetch what is damaged.",
                None,
                row![
                    match self.deep_cancel.is_some() {
                        true => secondary("Stop Deep Scan", Message::DeepScan).enabled(true),
                        false => secondary(
                            "Deep Scan",
                            Message::FromGameSettings(Box::new(Message::DeepScan)),
                        )
                        .enabled(can.deep_scan),
                    },
                    secondary(
                        "Scan & Repair",
                        Message::FromGameSettings(Box::new(Message::ScanAndRepair)),
                    )
                    .enabled(can.scan),
                ]
                .spacing(theme::SM),
            ),
            setting(
                "Cache",
                match settings.cache_cleared {
                    true => "Cleared. The game rebuilds it on its next start.",
                    false => "Data the game keeps between sessions. Clearing it fixes many display and addon errors.",
                },
                None,
                secondary("Clear Cache", Message::ClearGameCache).enabled(!settings.cache_cleared && !self.in_play()),
            ),
            setting(
                "Remove from this computer",
                "Deletes the game's files. Your settings stay in the backups.",
                None,
                action_button(
                    "Uninstall",
                    theme::ERROR,
                    Message::FromGameSettings(Box::new(Message::AskUninstall)),
                )
                .enabled(can.uninstall),
            ),
        ]);
        setting_group(rows)
    }

    fn standalone_group<'a>(&'a self, settings: &'a GameSettings, can: Maintain) -> Element<'a, Message> {
        let from_here = |message: Message| Message::FromGameSettings(Box::new(message));
        setting_group([
            setting(
                "Location",
                home_relative(&self.layout.game_install(&settings.code)),
                None,
                secondary("Show in Explorer", Message::OpenFiles).enabled(true),
            ),
            setting(
                "Game files",
                "Check them against the build and fetch what is damaged.",
                None,
                secondary("Scan & Repair", from_here(Message::ScanAndRepair)).enabled(can.scan),
            ),
            setting(
                "Remove from this computer",
                "Deletes the game's files.",
                None,
                action_button("Uninstall", theme::ERROR, from_here(Message::AskUninstall)).enabled(can.uninstall),
            ),
        ])
    }

    /// A copy a move left in another library, offered for removal. Hidden
    /// while a move runs: its own last step is what removes it.
    fn leftover_rows<'a>(&'a self, settings: &'a GameSettings, can_remove: bool) -> Vec<Element<'a, Message>> {
        if self.moving.as_ref().is_some_and(|m| m.code == settings.code) {
            return Vec::new();
        }
        settings
            .leftovers
            .iter()
            .map(|library| {
                let controls = match settings.leftover_confirm.as_deref() == Some(library.id.as_str()) {
                    true => row![
                        secondary("Cancel", Message::CancelRemoveLeftover).enabled(true),
                        action_button("Delete", theme::ERROR, Message::RemoveLeftover).enabled(can_remove),
                    ],
                    false => row![
                        secondary("Remove", Message::AskRemoveLeftover(library.id.clone())).enabled(can_remove),
                    ],
                };
                setting(
                    format!("Old copy on {}", library.label),
                    "A move could not delete it. The game plays from where it is now.",
                    self.hint("Its settings and addons are older than the ones in use and go with it."),
                    controls.spacing(theme::SM),
                )
            })
            .collect()
    }

    /// Which library the game is on, and moving it to another one.
    fn drive_row<'a>(&'a self, settings: &'a GameSettings, can_move: bool) -> Element<'a, Message> {
        let here = self.layout.library(&settings.code);
        if let Some(moving) = self.moving.as_ref().filter(|m| m.code == settings.code) {
            let progress = moving.progress.lock().map(|p| *p).unwrap_or_default();
            let percent = progress.bytes_done * 100 / progress.bytes_total.max(1);
            let doing = match (moving.releasing, progress.verifying) {
                (true, _) => format!("Removing the old copy from {}…", moving.from.label),
                (false, true) => format!("Checking the copy on {}: {percent}%", moving.to.label),
                (false, false) => format!("Copying to {}: {percent}%", moving.to.label),
            };
            return setting("Drive", doing, None, secondary("Cancel", Message::CancelMove).enabled(!moving.releasing));
        }

        let about = here.map_or_else(String::new, |library| format!("On {}.", library.label));
        let targets: Vec<(String, String)> = self
            .config
            .libraries
            .iter()
            .filter(|library| here.is_none_or(|h| h.id != library.id))
            .map(|library| (library.label.clone(), library.id.clone()))
            .collect();
        if targets.is_empty() {
            return setting("Drive", about, self.hint("Add another drive under Settings › Storage to move the game there."), Space::new());
        }
        let picked = settings
            .move_to
            .as_ref()
            .and_then(|id| targets.iter().find(|(_, t)| t == id))
            .map(|(label, _)| label.clone());
        let labels = targets.iter().map(|(label, _)| label.clone()).collect();
        let picker = self.picker(
            "move to".to_owned(),
            labels,
            picked.clone(),
            "another drive",
            move |label: String| {
                let id = targets.iter().find(|(l, _)| *l == label).map(|(_, id)| id.clone()).unwrap_or_default();
                Message::MoveTargetPicked(id)
            },
            Length::Shrink,
            theme::LABEL,
        );
        setting(
            "Drive",
            about,
            self.hint("Copies the game's files to the other drive, checks every one, then removes the old copy. Nothing is downloaded again."),
            row![picker, secondary("Move", Message::MoveGame).enabled(can_move && picked.is_some())]
                .spacing(theme::SM)
                .align_y(Alignment::Center),
        )
    }

    /// The same pin as Settings › Proton, for whoever is here.
    fn proton_group<'a>(&'a self, settings: &'a GameSettings) -> Element<'a, Message> {
        let code = &settings.code;
        if self.pin_follows_client(code) {
            return setting_group([setting(
                "Proton version",
                super::settings::FOLLOWS_CLIENT,
                None,
                self.locked_picker(
                    ProtonChoice(None, Unpinned::BattleNet).to_string(),
                    Length::Fixed(260.0),
                    theme::BODY,
                ),
            )]);
        }
        let unpinned = match self.kind_of(code) {
            Kind::Managed | Kind::Standalone => Unpinned::Default,
            Kind::HandOff => Unpinned::BattleNet,
        };
        let pin = self.config.product(code).and_then(|p| p.profile.proton_ge_version.clone());
        let for_code = code.clone();

        setting_group([setting(
            "Proton version",
            "The build this game starts with.",
            None,
            self.proton_picker("game settings proton".to_owned(), unpinned, pin, move |choice| {
                Message::PinProductProton(for_code.clone(), choice)
            }),
        )])
    }

    /// The way to the page that manages them.
    fn addons_group(&self) -> Element<'_, Message> {
        setting_group([setting(
            "Installed addons",
            "Update, pin and remove the addons for this game.",
            None,
            secondary(
                "Manage Addons",
                Message::FromGameSettings(Box::new(Message::Show(Screen::Addons))),
            )
            .enabled(true),
        )])
    }

    /// The WTF backups, each restorable or deletable, and the button that
    /// takes one now.
    fn backups_group<'a>(&'a self, settings: &'a GameSettings) -> Element<'a, Message> {
        let idle = !settings.working && !self.locked();

        let mut rows: Vec<Element<'a, Message>> = vec![setting(
            "Your in-game settings",
            "Config.wtf, key bindings and addon data, kept so they can be put back.",
            None,
            secondary("Back up now", Message::BackupNow).enabled(idle),
        )];

        match settings.backups.as_deref() {
            None => rows.push(setting("Reading backups…", "", None, Space::new())),
            Some([]) => rows.push(setting("No backups yet", "", None, Space::new())),
            Some(list) => {
                for backup in list {
                    let asking = settings
                        .confirm
                        .as_ref()
                        .filter(|(path, _)| path == &backup.path)
                        .map(|(_, action)| *action);
                    // The question replaces the details under the date while
                    // it is asked, so the row only ever holds two buttons.
                    let about = match asking {
                        Some(BackupAction::Restore) if backup.accounts.len() > 1 => {
                            "Restore every account's settings from this backup, or one account's?".to_owned()
                        }
                        Some(BackupAction::Restore) => {
                            "Replace the current settings with this backup?".to_owned()
                        }
                        Some(BackupAction::Delete) => "Delete this backup?".to_owned(),
                        None => [
                            Some(backup.reason.label().to_owned()),
                            backup.build.clone(),
                            Some(size_of(backup.size)),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · "),
                    };
                    let controls = match asking {
                        Some(BackupAction::Restore) if backup.accounts.len() > 1 => row![
                            secondary("Cancel", Message::CancelRestore).enabled(true),
                            action_button("All accounts", theme::UPDATE, Message::ConfirmRestore(None))
                                .enabled(idle),
                        ]
                        .extend(backup.accounts.iter().map(|name| {
                            secondary(name, Message::ConfirmRestore(Some(name.clone()))).enabled(idle)
                        })),
                        Some(BackupAction::Restore) => row![
                            secondary("Cancel", Message::CancelRestore).enabled(true),
                            action_button("Restore", theme::UPDATE, Message::ConfirmRestore(None))
                                .enabled(idle),
                        ],
                        Some(BackupAction::Delete) => row![
                            secondary("Cancel", Message::CancelRestore).enabled(true),
                            action_button("Delete", theme::ERROR, Message::ConfirmDeleteBackup)
                                .enabled(idle),
                        ],
                        None => row![
                            secondary("Restore", Message::AskRestore(backup.path.clone()))
                                .enabled(idle),
                            secondary("Delete", Message::AskDeleteBackup(backup.path.clone()))
                                .enabled(idle),
                        ],
                    }
                    .spacing(theme::SM);
                    rows.push(setting(backup.when(), about, None, controls));
                }
            }
        }

        let mut body = column![setting_group(rows)].spacing(theme::SM);
        if let Some(note) = &settings.note {
            body = body.push(match note {
                Ok(line) => muted(line.clone(), theme::LABEL),
                Err(e) => text(e.clone()).size(theme::LABEL).color(theme::ERROR),
            });
        }
        body.into()
    }
}

/// The Wayland backend row's description, in Game Settings and Settings ›
/// Battle.net alike.
pub(crate) fn wayland_about(tools: &HostTools) -> &'static str {
    match tools.wayland {
        false => "Only available in a Wayland session.",
        true if tools.nvidia_lacks_explicit_sync() => {
            "NVIDIA drivers before 555 lack explicit sync, so expect flicker."
        }
        true => "Runs on Proton's Wayland backend instead of XWayland.",
    }
}

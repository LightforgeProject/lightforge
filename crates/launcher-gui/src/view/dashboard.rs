//! The Play page: art and the action panel.

use crate::*;
use iced::widget::{column, Column};
use lightforge_core::portal::Portal;

impl Lightforge {
    /// Why the games that need the client cannot be started without it.
    pub(crate) fn no_hand_offs(&self) -> &'static str {
        match self.config.own_login {
            true => "Lightforge cannot install and start every Blizzard game yet. The Games page shows which ones it can.",
            false => "Battle.net is not installed: add it from Settings › Setup.",
        }
    }

    /// The action panel for a game Battle.net installs and starts.
    ///
    /// Bare: no Install, no Update, no Play, not even greyed out.
    /// Offering those disabled would say Lightforge could manage this game and
    /// merely will not.
    pub(crate) fn handoff_panel(&self) -> Element<'_, Message> {
        let mut left = column![].spacing(theme::SM).width(Length::Fill);
        left = left.push(match &self.error {
            Some(e) => problem(e),
            None => text(self.status.clone()).size(theme::LABEL).color(theme::MUTED).into(),
        });

        left = self.scan_progress(left);
        let updating = self.client_update.as_ref().filter(|update| update.code == self.selected.code);
        if let Some(update) = updating {
            let progress = update.progress.lock().map(|p| *p).unwrap_or_default();
            left = transfer_lines(left, progress, "Updating in Battle.net".to_owned());
        }
        match self.installed_versions.get(self.selected.code.as_str()) {
            Some(version) => {
                left = left.push(
                    row![muted("installed".to_owned(), theme::LABEL), mono(version.clone())]
                        .spacing(theme::SM)
                        .align_y(Alignment::Center),
                );
            }
            // Said out loud, because the button changing word for word is
            // easy to miss on a screen that is mostly key art.
            None => left = left.push(muted("not installed".to_owned(), theme::LABEL)),
        }

        // One already running keeps its STOP.
        if !self.config.uses_battle_net() && self.session(&self.selected.code).is_none() {
            left = left.push(text(self.no_hand_offs()).size(theme::BODY));
            return container(left).padding(theme::LG).style(theme::floating).into();
        }

        let act = self.handoff_act();
        left = left.extend(self.hint(act.hint()).map(Element::from));
        // "its games": one environment covers every game the client starts.
        left = left.push(self.ring(
            focus::Target::HandOffSettings,
            Some(Message::ShowSettingsTab(SettingsTab::BattleNet)),
            button(
                row![
                    image(sliders_icon())
                        .width(Length::Fixed(LINK_GLYPH))
                        .height(Length::Fixed(LINK_GLYPH)),
                    text("How Battle.net and its games launch").size(theme::LABEL),
                ]
                .spacing(theme::XS)
                .align_y(Alignment::Center),
            )
            .on_press(Message::ShowSettingsTab(SettingsTab::BattleNet))
            .style(theme::ghost)
            .padding(theme::tap([theme::XS, theme::SM])),
        ));
        // STOP on this game's own tile only: another one can still start.
        let session = self.session(&self.selected.code);
        let stoppable = session.is_some_and(|s| !s.stopping);
        let open = button(
            container(text(match (session, updating) {
                (Some(session), _) => stop_label(session),
                (None, Some(_)) => "Stop waiting",
                (None, None) => act.label(),
            })
            .size(theme::HEADING))
            .center_x(Length::Fill),
        )
        // Dressed as Play, in blue: it starts through Battle.net. Without a
        // game family it only opens the client, and is not dressed as a launch.
        .style(move |base: &iced::Theme, status| match (stoppable, act.colour()) {
            (true, _) => theme::filled(theme::ERROR)(base, status),
            (_, Some(colour)) => theme::filled(colour)(base, status),
            (_, None) => theme::outlined(base, status),
        })
        .padding([theme::MD, theme::LG])
        .width(Length::Fixed(240.0))
        .height(Length::Fixed(theme::CONTROL_HEIGHT));

        let press = match (stoppable, updating) {
            (true, _) => Message::AskStopGame,
            (false, Some(_)) => Message::StopWatchingClientUpdate,
            (false, None) => act.message(),
        };
        let can_press = stoppable || (session.is_none() && (!self.busy || updating.is_some()));

        container(
            row![
                left,
                self.ring(
                    focus::Target::Primary,
                    can_press.then(|| press.clone()),
                    match can_press {
                        false => open,
                        true => open.on_press(press),
                    },
                ),
            ]
            .spacing(theme::XL)
            .align_y(Alignment::Center),
        )
        .padding(theme::LG)
        .style(theme::floating)
        .into()
    }

    /// A page with a title, optionally something at the far end of that line,
    /// and a scrolling body.
    ///
    /// `aside` is a fact (a count, a state), not a control.
    pub(crate) fn page<'a>(
        &'a self,
        title: &'a str,
        subtitle: Option<String>,
        aside: Option<Element<'a, Message>>,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let mut heading = column![text(title).size(theme::TITLE)].spacing(theme::XS);
        if let Some(subtitle) = subtitle {
            heading = heading.push(muted(subtitle, theme::LABEL));
        }

        let mut top = row![heading].align_y(Alignment::Center);
        if let Some(aside) = aside {
            top = top.push(Space::new().width(Length::Fill)).push(aside);
        }

        column![
            self.header(),
            column![
                top,
                focus::region(
                    "page",
                    scrollable(content)
                        .direction(scrollable::Direction::Vertical(theme::scrollbar_shape()))
                        .style(theme::scrollbar)
                        .height(Length::Fill),
                ),
            ]
            .spacing(theme::LG)
            .padding(theme::LG),
        ]
        .into()
    }

    pub(crate) fn dashboard(&self) -> Element<'_, Message> {
        let action = self.action();
        let kind = self.kind_of(&self.selected.code);

        let art = self.drawn_art();
        let (from, shown) = match &self.art_fade {
            Some(fade) => (fade.from.as_ref(), fade.shown()),
            None => (None, 1.0),
        };

        // The wordmark hangs top-left; the centre belongs to the art.
        let logo: Element<Message> = match (from, art) {
            (None, None) if self.art_fade.is_none() => column![
                text(self.selected.label.clone()).size(theme::DISPLAY),
                muted("no artwork configured".to_owned(), theme::LABEL),
            ]
            .spacing(theme::XS)
            .into(),
            _ => stack![wordmark(from, 1.0 - shown), wordmark(art, shown)].into(),
        };

        let content = column![
            self.header(),
            column![
                // Straight under the band, inset by [`theme::LOGO_INSET`].
                row![
                    column![
                        container(logo)
                            .align_x(Alignment::Start)
                            .width(Length::Fill)
                            .padding(iced::Padding {
                                top: 0.0,
                                right: 0.0,
                                bottom: theme::MD,
                                left: theme::LOGO_INSET,
                            }),
                        Space::new().height(Length::Fill),
                    ]
                    .width(Length::Fill),
                ]
                .spacing(theme::MD)
                .height(Length::Fill),
                // Battle.net's games get the hand-off panel, never INSTALL.
                match kind {
                    Kind::Managed | Kind::Standalone => self.action_panel(&action),
                    Kind::HandOff => self.handoff_panel(),
                },
            ]
            .spacing(theme::MD)
            // No top inset: the wordmark hangs from the band.
            .padding(iced::Padding {
                top: 0.0,
                right: theme::LG,
                bottom: theme::LG,
                left: theme::LG,
            }),
        ];

        // Always four layers: with another count iced drops the state of the
        // page above, and a press held while a fade ends would be lost.
        // The old art stays opaque under the new, or the page dims half way.
        let under = match art.is_some() {
            true => 1.0,
            false => 1.0 - shown,
        };
        let scrim: Element<Message> = match from.or(art) {
            Some(_) => scrim(),
            None => Space::new().into(),
        };
        stack![backdrop(from, under), backdrop(art, shown), scrim, content].into()
    }

    /// Status, progress, and every action for the selected product.
    pub(crate) fn action_panel(&self, action: &ActionState) -> Element<'_, Message> {
        container(
            row![self.action_details(action)]
                .extend(self.client_list())
                .push(self.action_buttons(action))
                .spacing(theme::XL)
                .align_y(Alignment::Center),
        )
        .padding(theme::LG)
        .style(theme::floating)
        .into()
    }

    /// The left of the panel: branch, status, progress or the installed
    /// version, optional content, and the links under them.
    fn action_details(&self, action: &ActionState) -> Element<'_, Message> {
        let mut left = column![].spacing(theme::SM).width(Length::Fill);

        // Here, not in the header: every line below refers to the branch.
        if let Some((branches, current)) = self.branch_choices() {
            left = left.push(
                row![
                    muted("version".to_owned(), theme::CAPTION),
                    self.picker(
                        "version".to_owned(),
                        branches,
                        Some(current),
                        "",
                        Message::BranchSelected,
                        Length::Shrink,
                        theme::LABEL,
                    ),
                ]
                .spacing(theme::SM)
                .align_y(Alignment::Center),
            );
        }

        left = left.push(match (&self.error, action) {
            (Some(e), _) => problem(e),
            // The missing drive outranks the version line.
            (None, ActionState::Offline { drive }) => text(format!(
                "{drive} is not mounted: the game is still on it, untouched"
            ))
            .size(theme::LABEL)
            .color(theme::ERROR)
            .into(),
            (None, _) => text(self.status.clone()).size(theme::LABEL).color(theme::MUTED).into(),
        });

        left = self.scan_progress(left);

        if let Some(progress) = progress_of(action) {
            let stage = self
                .download_for(&self.selected.code)
                .map(|d| d.sample.stage.clone())
                .unwrap_or_default();
            left = transfer_lines(left, progress, stage);
        } else if let Some(version) = &self.local.version {
            left = left.push(
                row![muted("installed".to_owned(), theme::CAPTION), mono(version.clone())]
                    .spacing(theme::SM)
                    .align_y(Alignment::Center),
            );
        }
        if action.is_playable() {
            left = self.pre_download_lines(left);
        }

        left.push(self.product_links()).into()
    }

    /// The pre-download beside PLAY: what can be fetched ahead of a release,
    /// how far it has got, or that it is done.
    fn pre_download_lines<'a>(&'a self, left: Column<'a, Message>) -> Column<'a, Message> {
        let code = &self.selected.code;
        let offer = state::pre_download(&self.local, self.remote.as_ref(), self.bgdl.as_ref());
        let version = match &offer {
            Some(state::PreDownload::Available { version } | state::PreDownload::Ready { version }) => {
                version.clone()
            }
            None => String::new(),
        };
        let action = |label: &str, message: Message| {
            self.ring(focus::Target::PreDownload, Some(message.clone()), secondary(label, message).enabled(true))
        };

        if let Some(download) = self.download_for(code).filter(|d| d.pre_download) {
            let control = match download.stage {
                Stage::Running { .. } => action("Pause", Message::PauseDownload(code.clone())),
                Stage::Paused(_) => action("Resume", Message::ResumeDownload(code.clone())),
                Stage::Queued => muted("queued".to_owned(), theme::CAPTION).into(),
            };
            let left = left.push(
                row![muted(format!("pre-downloading {version}"), theme::CAPTION).width(Length::Fill), control]
                    .spacing(theme::SM)
                    .align_y(Alignment::Center),
            );
            return transfer_lines(left, download.progress(), download.sample.stage.clone());
        }
        match offer {
            Some(state::PreDownload::Available { version }) => left.push(
                row![
                    muted(format!("{version} can be pre-downloaded before its release"), theme::CAPTION)
                        .width(Length::Fill),
                    action("Pre-download", Message::PreDownload),
                ]
                .spacing(theme::SM)
                .align_y(Alignment::Center),
            ),
            Some(state::PreDownload::Ready { version }) => {
                left.push(muted(format!("{version} is pre-downloaded, ready for release day"), theme::CAPTION))
            }
            None => left,
        }
    }

    /// Manage Addons, Game Settings, Manage Subscription.
    fn product_links(&self) -> Element<'_, Message> {
        // A mark before each says "control". Padded on all sides, or the
        // text touches the hover fill's edge.
        let link = |mark: image::Handle, label: &'static str, message: Option<Message>| {
            button(
                row![
                    image(mark)
                        .width(Length::Fixed(LINK_GLYPH))
                        .height(Length::Fixed(LINK_GLYPH))
                        .opacity(match message.is_some() {
                            true => 1.0_f32,
                            false => DIMMED,
                        }),
                    text(label).size(theme::tap_text(theme::LABEL)),
                ]
                .spacing(theme::XS)
                .align_y(Alignment::Center),
            )
            .on_press_maybe(message)
            .style(theme::ghost)
            .padding(theme::tap([theme::XS, theme::SM]))
        };
        let mut links = row![].spacing(theme::XS).align_y(Alignment::Center);
        let managed = self.kind_of(&self.selected.code) == Kind::Managed;
        if self.config.addon_manager && managed {
            // Disabled until there is an install.
            let manage = self.local.version.is_some().then_some(Message::Show(Screen::Addons));
            links = links.push(self.ring(
                focus::Target::Addons,
                manage.clone(),
                link(package_icon(), "Manage Addons", manage),
            ));
        }
        links = links.push(self.ring(
            focus::Target::GameSettings,
            Some(Message::OpenGameSettings),
            link(sliders_icon(), "Game Settings", Some(Message::OpenGameSettings)),
        ));
        if managed {
            links = links.push(self.ring(
                focus::Target::Subscription,
                Some(Message::ManageSubscription),
                link(card_icon(), "Manage Subscription", Some(Message::ManageSubscription)),
            ));
        }

        // A direct launch's login server; Battle.net has its own picker.
        if self.local.version.is_some() && managed {
            links = links.push(self.picker(
                "login region".to_owned(),
                Portal::ALL.to_vec(),
                self.local.portal,
                "region",
                Message::LoginRegionPicked,
                Length::Shrink,
                theme::LABEL,
            ));
            if let Some((accounts, picked)) = self.account_picker() {
                links = links.push(self.picker(
                    "wow account".to_owned(),
                    accounts,
                    picked,
                    "account",
                    Message::WowAccountPicked,
                    Length::Shrink,
                    theme::LABEL,
                ));
            }
        }
        links.into()
    }

    /// The right of the panel: the primary action with its cog, Battle.net
    /// under it, and the release date when there is one.
    fn action_buttons(&self, action: &ActionState) -> Element<'_, Message> {
        let color = match action {
            ActionState::Install => theme::INSTALL,
            ActionState::Update { .. } => theme::UPDATE,
            ActionState::Play => theme::PLAY,
            ActionState::Downloading(_) | ActionState::Paused(_) | ActionState::Queued => {
                theme::PAUSE
            }
            ActionState::Error { .. } => theme::ERROR,
            ActionState::Unknown | ActionState::Offline { .. } => theme::PAUSE,
        };

        // Battle.net's pre-install wording, as a caption only: PLAY stays PLAY.
        let release_date = self.families.release_date(self.selected.code.as_str(), "default");
        let session = self.session(&self.selected.code);
        let label = match (session, action, release_date) {
            (Some(session), ..) => stop_label(session),
            (None, ActionState::Install, Some(_)) => "PRE-INSTALL",
            _ => action.label(),
        };
        // This game being up turns its PLAY into STOP, in the colour of the
        // other thing this button never is: an error.
        let stoppable = session.is_some_and(|s| !s.stopping);
        let color = if session.is_some() { theme::ERROR } else { color };
        let primary = button(
            container(text(label).size(theme::HEADING).color(theme::on(color)))
                .center_x(Length::Fill),
        )
        .style(theme::filled_left(color))
        .padding([theme::MD, theme::LG])
        // 190 + the tab's 50 is 240: the width of the Battle.net button
        // underneath, so the two stack flush, not nearly flush.
        .width(Length::Fixed(190.0))
        .height(Length::Fixed(theme::CONTROL_HEIGHT));
        // In Seamless Battle.net Mode PLAY is the hand-off, so this is the
        // direct start; it needs the game ready, as PLAY does. With multi-box
        // on and the game up, it adds a client: always a direct start, so it
        // asks for a login.
        let clients = self.sessions(&self.selected.code).count();
        let adds_client = clients > 0 && self.multibox(&self.selected.code).is_some();
        let second = match (adds_client, self.plays_via_battle_net(&self.selected.code)) {
            (true, _) => Some((
                "Launch additional client",
                (clients < usize::from(lightforge_core::multibox::MAX_CLIENTS)).then_some(Message::LaunchAdditionalClient),
            )),
            (false, true) => {
                Some(("Launch via Lightforge", matches!(action, ActionState::Play).then_some(Message::LaunchViaLightforge)))
            }
            (false, false) => self.config.uses_battle_net().then_some(("Launch via Battle.net", Some(Message::BattleNet))),
        };
        let second = second.map(|(label, press)| {
            let press = press.filter(|_| !self.busy && (adds_client || session.is_none()));
            let launch = button(container(text(label).size(theme::tap_text(theme::LABEL))).center_x(Length::Fill))
                .style(theme::outlined)
                .padding(theme::tap([theme::SM, theme::MD]))
                .width(Length::Fixed(240.0));
            self.ring(focus::Target::SecondLaunch, press.clone(), launch.on_press_maybe(press))
        });

        // A split button, as Battle.net's. The cog is an image: the font has no U+2699.
        let gear = button(
            image(gear_icon_on(color))
                .width(Length::Fixed(18.0))
                .height(Length::Fixed(18.0)),
        )
        .style(theme::filled_right(color))
        .padding([theme::MD, theme::MD])
        // Fixed, never `Fill`, which resolves against the whole column.
        .height(Length::Fixed(theme::CONTROL_HEIGHT))
        .on_press(Message::ToggleGear);

        let primary_press = match () {
            _ if stoppable => Some(Message::AskStopGame),
            _ if session.is_some() || self.busy || matches!(action, ActionState::Unknown) => None,
            // Beside another game only PLAY: downloads and repairs wait for it.
            _ if !self.playing.is_empty() && !matches!(action, ActionState::Play) => None,
            _ => Some(Message::Primary),
        };

        // A popover: layout cannot put a child over its sibling.
        let control = popover::popover(
            row![
                self.ring(
                    focus::Target::Primary,
                    primary_press.clone(),
                    match primary_press {
                        Some(message) => primary.on_press(message),
                        None => primary,
                    },
                ),
                self.ring(focus::Target::Gear, Some(Message::ToggleGear), gear),
            ]
            .align_y(Alignment::Center),
            self.gear_open.then(|| self.gear_menu()),
        );

        column![control]
        .extend(second)
        .push(release_date.map(|date| muted(servers_open(date), theme::CAPTION)))
        .spacing(theme::SM)
        .align_x(Alignment::Center)
        .width(Length::Shrink)
        .into()
    }
}

impl Lightforge {
    /// Multi-box: the selected game's running clients, each with its own Stop.
    fn client_list(&self) -> Option<Element<'_, Message>> {
        let code = &self.selected.code;
        self.multibox(code)?;
        let mut clients: Vec<&Session> = self.sessions(code).collect();
        if clients.is_empty() {
            return None;
        }
        clients.sort_by_key(|s| s.slot);
        let rows = clients.into_iter().map(|session| {
            let stop = match session.stopping {
                true => secondary("Stopping…", Message::StopClient(session.game.pid)).enabled(false),
                false => secondary("Stop", Message::StopClient(session.game.pid)).enabled(true),
            };
            row![text(format!("Client {}", session.slot)).size(theme::LABEL).width(Length::Fill), stop]
                .spacing(theme::SM)
                .align_y(Alignment::Center)
                .into()
        });
        Some(Column::with_children(rows).spacing(theme::XS).width(Length::Fixed(180.0)).into())
    }
}

/// The word on a running game's button.
fn stop_label(session: &Session) -> &'static str {
    match session.stopping {
        true => "STOPPING…",
        false => "STOP",
    }
}

/// A transfer's bar, its figures, and what it is doing.
fn transfer_lines<'a>(left: Column<'a, Message>, progress: state::Progress, stage: String) -> Column<'a, Message> {
    // Sweeps while there is work but no fraction: before the total, and
    // while extracting after the last byte.
    let sweeping = progress.total_bytes == 0 || progress.downloaded_bytes >= progress.total_bytes;
    let value = match sweeping {
        true => sweep(),
        false => progress.fraction(),
    };
    let left = left.push(progress_bar(0.0..=1.0, value).girth(6)).push(
        row![
            mono(bytes_of(progress.downloaded_bytes, progress.total_bytes)),
            dot(),
            mono(rate_of(progress.bytes_per_second)),
            dot(),
            mono(eta_of(progress)),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center),
    );
    match stage.is_empty() {
        true => left,
        false => left.push(muted(stage, theme::CAPTION)),
    }
}

/// One game's background over the whole page, or an empty layer.
fn backdrop<'a>(art: Option<&Art>, opacity: f32) -> Element<'a, Message> {
    match art {
        Some(art) => image(art.background.clone())
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .opacity(opacity)
            .into(),
        None => Space::new().width(Length::Fill).height(Length::Fill).into(),
    }
}

/// A scrim at both ends of the art, bottom 0.0 to top 1.0. The top pair holds,
/// so the nav row sits on full cover.
fn scrim<'a>() -> Element<'a, Message> {
    container(Space::new().height(Length::Fill))
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(iced::Background::Gradient(iced::Gradient::Linear(
                iced::gradient::Linear::new(0.0)
                    .add_stop(0.0, iced::Color { a: 0.95, ..theme::BG })
                    .add_stop(0.45, iced::Color { a: 0.35, ..theme::BG })
                    .add_stop(0.84, iced::Color { a: 0.12, ..theme::BG })
                    .add_stop(0.93, iced::Color { a: 0.75, ..theme::BG })
                    .add_stop(1.0, iced::Color { a: 0.75, ..theme::BG }),
            ))),
            ..container::Style::default()
        })
        .into()
}

/// Equal area per mark (see [`theme::logo_size`]) in a box that never moves:
/// centred down it and near its left edge, with [`theme::logo_offset`] nudging
/// the narrowest marks in so they do not hang further out than the rest.
fn wordmark<'a>(art: Option<&Art>, opacity: f32) -> Element<'a, Message> {
    let Some(art) = art else {
        return Space::new().width(theme::LOGO_BOX_WIDTH).height(theme::LOGO_BOX_HEIGHT).into();
    };
    let (width, height) = theme::logo_size(art.logo_aspect, art.logo_ink);
    container(
        image(art.logo.clone())
            .content_fit(ContentFit::Contain)
            .width(Length::Fixed(width))
            .height(Length::Fixed(height))
            .opacity(opacity),
    )
    .align_x(Alignment::Start)
    .center_y(Length::Fixed(theme::LOGO_BOX_HEIGHT))
    .width(Length::Fixed(theme::LOGO_BOX_WIDTH))
    .padding(iced::Padding {
        left: theme::logo_offset(width),
        ..iced::Padding::ZERO
    })
    .into()
}

//! The modal cards: install, uninstall, versions, reports and the rest.

use crate::*;
use iced::widget::column;

mod bug_report;
mod installs;
mod versions;

impl Lightforge {
    /// Ask for the open Game Settings popup's backups.
    pub(crate) fn list_backups(&self) -> Task<Message> {
        match &self.game_settings {
            Some(settings) => {
                let code = settings.code.clone();
                Task::perform(
                    tasks::list_backups(self.layout.clone(), code.clone()),
                    move |result| Message::BackupsListed(code.clone(), result),
                )
            }
            None => Task::none(),
        }
    }

    /// All the app shows when `config.toml` did not load.
    pub(crate) fn broken_config_screen<'a>(&'a self, error: &'a str) -> Element<'a, Message> {
        let body = column![
            text("Lightforge can't read its settings").size(theme::TITLE),
            muted(
                "Nothing has been changed. Fix the file, or move it aside to start over \
                 with defaults, then restart Lightforge. A copy was saved next to it as \
                 config.toml.broken."
                    .to_owned(),
                theme::BODY,
            ),
            container(mono(error.to_owned()))
                .padding(theme::MD)
                .width(Length::Fill)
                .style(theme::row),
            row![
                secondary("Open config folder", Message::OpenConfigFolder).enabled(true),
            ],
        ]
        .spacing(theme::MD)
        .max_width(MESSAGE_WIDTH);

        container(body).center(Length::Fill).padding(theme::XL).style(theme::scrim).into()
    }

    /// What changed in the version that has just started.
    ///
    /// A dialog, the one thing that opens itself; also on the Updates page.
    pub(crate) fn patch_notes_card<'a>(&'a self, notes: &'a PatchNotes) -> Element<'a, Message> {
        // Only the notes scroll; about 630pt in all, inside the 820 minimum.
        const NOTES_MAX: f32 = 480.0;

        let body = column![
            muted(format!("Version {}", notes.release.version), theme::LABEL),
            container(focus::region(
                "notes",
                scrollable(release_notes(&notes.release))
                    .direction(scrollable::Direction::Vertical(theme::scrollbar_shape()))
                    .style(theme::scrollbar),
            ))
            .max_height(NOTES_MAX),
        ]
        .spacing(theme::SM);

        let actions = row![
            self.ring(
                focus::Target::Key("mute notes".to_owned()),
                Some(Message::MutePatchNotes(!notes.mute)),
                tick(notes.mute)
                    .label("Never show this again")
                    .on_toggle(Message::MutePatchNotes)
                    .text_size(theme::tap_text(theme::BODY)),
            ),
            Space::new().width(Length::Fill),
            self.ring(
                focus::Target::NotesDismiss,
                Some(Message::DismissPatchNotes),
                button(text("Got it").size(theme::LABEL).width(Length::Fill).center())
                    .width(Length::Fixed(150.0))
                    .padding(theme::tap([theme::SM, theme::MD]))
                    .style(theme::filled(theme::ACCENT))
                    .on_press(Message::DismissPatchNotes),
            ),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center);

        dialog_card(
            560.0,
            column![section("What's new in Lightforge".to_owned(), body.into()), actions]
                .spacing(theme::LG),
        )
    }

    /// The question before Battle.net is closed under a running game, which
    /// may need it (Overwatch does).
    pub(crate) fn quit_client_card<'a>(&'a self, dialog: &'a QuitClientDialog) -> Element<'a, Message> {
        let actions = row![
            Space::new().width(Length::Fill),
            tappable(
                "keep battle.net",
                Some(Message::QuitBattleNetDismiss),
                dialog_choice("Keep it open", 170.0).style(theme::outlined),
            ),
            tappable(
                "quit battle.net",
                Some(Message::QuitBattleNetConfirm),
                dialog_choice("Quit Battle.net", 170.0).style(theme::filled(theme::ERROR)),
            ),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center);

        let running = match dialog.games.as_slice() {
            [one] => format!("{one} is still running and may need it."),
            many => format!("{} are still running and may need it.", many.join(", ")),
        };
        dialog_card(
            520.0,
            column![
                text("Quit Battle.net?").size(theme::HEADING + 2.0),
                muted(running, theme::BODY),
                actions,
            ]
            .spacing(theme::LG),
        )
    }

    /// The offer to restart after Seamless Battle.net Mode was switched.
    pub(crate) fn mode_restart_card(&self, on: bool) -> Element<'_, Message> {
        // A restart would lose track of a running game, and stop a download.
        let can_restart = self.can_restart() && !self.in_play() && !self.busy;
        let actions = row![
            Space::new().width(Length::Fill),
            tappable(
                "mode restart later",
                Some(Message::ModeRestartLater),
                dialog_choice("Later", 170.0).style(theme::outlined),
            ),
            tappable(
                "mode restart",
                can_restart.then_some(Message::ModeRestart),
                dialog_choice("Restart Lightforge", 170.0).style(theme::filled(theme::ACCENT)),
            ),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center);

        let state = match on {
            true => "Seamless Battle.net Mode is on. It takes full effect after a restart.",
            false => "Seamless Battle.net Mode is off. It takes full effect after a restart.",
        };
        let mut body = column![
            text("Restart Lightforge?").size(theme::HEADING + 2.0),
            muted(state.to_owned(), theme::BODY),
        ]
        .spacing(theme::LG);
        if !can_restart {
            body = body.push(muted("A game or a download is running, so restart once it is done.".to_owned(), theme::LABEL));
        }
        dialog_card(520.0, body.push(actions))
    }

    /// The question before a running game is stopped.
    pub(crate) fn stop_card<'a>(&'a self, dialog: &'a StopDialog) -> Element<'a, Message> {
        let actions = row![
            Space::new().width(Length::Fill),
            tappable(
                "keep playing",
                Some(Message::StopGameDismiss),
                dialog_choice("Keep playing", 170.0).style(theme::outlined),
            ),
            tappable(
                "stop game",
                Some(Message::StopGameConfirm),
                dialog_choice("Stop game", 170.0).style(theme::filled(theme::ERROR)),
            ),
        ]
        .spacing(theme::SM)
        .align_y(Alignment::Center);

        let title = text(format!("Stop {}?", dialog.label)).size(theme::HEADING + 2.0);
        dialog_card(520.0, column![title, actions].spacing(theme::LG))
    }
}

/// The warning in front of the own sign-in, which stays off until accepted.
pub(crate) fn own_login_risk_card<'a>(seamless: bool) -> Element<'a, Message> {
    let actions = row![
        Space::new().width(Length::Fill),
        tappable(
            "own login decline",
            Some(Message::OwnLoginDecline),
            dialog_choice("Not now", 170.0).style(theme::outlined),
        ),
        tappable(
            "own login accept",
            Some(Message::OwnLoginAccept),
            dialog_choice("Turn it on", 170.0).style(theme::filled(theme::ACCENT)),
        ),
    ]
    .spacing(theme::SM)
    .align_y(Alignment::Center);

    let seamless = seamless.then(|| muted("Seamless Battle.net Mode is switched off with it.".to_owned(), theme::BODY));
    dialog_card(
        520.0,
        column![
            text("Use at your own risk").size(theme::HEADING + 2.0),
            muted(lightforge_bnet::RISK.to_owned(), theme::BODY),
            muted(
                "While it is on, Lightforge works without Battle.net and hides it. World of Warcraft, \
                 Hearthstone, Warcraft I: Remastered and Diablo II: Resurrected are the only games it can start that \
                 way so far. You can switch it off at any time."
                    .to_owned(),
                theme::BODY,
            ),
        ]
        .extend(seamless.map(Element::from))
        .push(actions)
        .spacing(theme::LG),
    )
}

/// The offer to remove Battle.net, once Lightforge signs in without it.
pub(crate) fn uninstall_client_card(dialog: &UninstallClientDialog) -> Element<'_, Message> {
    let press = |message| (!dialog.working).then_some(message);
    let actions = row![
        Space::new().width(Length::Fill),
        tappable(
            "keep client",
            press(Message::UninstallClientDismiss),
            dialog_choice("Keep it", 170.0).style(theme::outlined),
        ),
        tappable(
            "uninstall client",
            press(Message::UninstallClientConfirm),
            dialog_choice(if dialog.working { "Uninstalling…" } else { "Uninstall" }, 170.0)
                .style(theme::filled(theme::ERROR)),
        ),
    ]
    .spacing(theme::SM)
    .align_y(Alignment::Center);

    let stranded = (!dialog.games.is_empty()).then(|| {
        muted(
            format!("Lightforge cannot start these without it yet: {}. Their files stay.", dialog.games.join(", ")),
            theme::BODY,
        )
    });
    dialog_card(
        520.0,
        column![
            text("Uninstall Battle.net?").size(theme::HEADING + 2.0),
            muted(
                "Lightforge signs you in itself now, so World of Warcraft no longer needs it. Your games stay, \
                 and so do Battle.net's settings, in case you install it again."
                    .to_owned(),
                theme::BODY,
            ),
        ]
        .extend(stranded.map(Element::from))
        .push(actions)
        .spacing(theme::LG),
    )
}

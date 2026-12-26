//! The window under the first-run wizard: a screen, and what is over it.

use crate::*;
use iced::widget::column;

use super::dialogs::{own_login_risk_card, uninstall_client_card};

impl Lightforge {
    /// The wizard's card, on the backdrop the rest of the app is drawn on.
    pub(crate) fn wizard_layer<'a>(&'a self, open: &'a wizard::Wizard) -> Element<'a, Message> {
        let card = wizard::view(self, open);
        // An open dropdown closes on a click anywhere else, as it does
        // on every other page. Wrapped either way: see `screen_stack`.
        let card = mouse_area(card);
        let card = Element::from(match self.panel_open() {
            true => card.on_press(Message::Dismiss),
            false => card,
        });
        let card = container(card).width(Length::Fill).height(Length::Fill).style(theme::backdrop);
        // The dialogs the wizard's own controls open.
        let dialog = match self.top_dialog() {
            Some(Dialog::OwnLoginRisk) => own_login_risk_card(self.config.battle_net_in_background),
            Some(Dialog::UninstallClient(dialog)) => uninstall_client_card(dialog),
            Some(Dialog::QuitClient(dialog)) => self.quit_client_card(dialog),
            _ => return card.into(),
        };
        stack![card, modal(dialog, Message::MenuClick)].into()
    }

    /// The screen being shown, with the download manager hanging off its
    /// button, any dialog over both, and the click that closes a dropdown.
    pub(crate) fn screen_stack(&self) -> Element<'_, Message> {
        let screen = match self.screen {
            Screen::Dashboard => self.dashboard(),
            Screen::Updates => self.updates_screen(),
            Screen::Settings => self.settings(),
            Screen::Addons => self.addons_screen(),
            Screen::Games => self.games_screen(),
            Screen::Companions => self.companions_screen(),
        };

        // The download manager, top right on every screen, under its button.
        // The setup note sits there too, under the manager when both want it,
        // but below the band: it is no dropdown, and the band's Battle.net
        // button is under that corner.
        let under_header = theme::XL + theme::LG;
        let overlay: Option<(Element<Message>, f32)> =
            match (self.manager_open && !self.queue.is_empty(), &self.setup_notice) {
                (true, _) => Some((self.manager(), under_header)),
                (false, Some(missing)) => {
                    let band = if self.shows_band() { strip_height() + theme::SM } else { 0.0 };
                    Some((setup_notice(missing), under_header + band))
                }
                (false, None) => None,
            };

        let screen = match overlay {
            Some((panel, top)) => stack![
                screen,
                // Clicks inside a panel never reach the dismissal beneath.
                container(focus::layer(mouse_area(panel).on_press(Message::MenuClick)))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::End)
                    .align_y(Alignment::Start)
                    .padding(iced::Padding { top, right: theme::LG, bottom: 0.0, left: theme::LG }),
            ]
            .into(),
            None => screen,
        };

        // Modal: the scrim captures every press the card does not.
        let screen = match self.dialog() {
            Some((card, on_scrim)) => stack![screen, modal(card, on_scrim)].into(),
            None => screen,
        };

        // A click no widget wanted closes what is open. Always wrapped: adding
        // the wrapper later changes the tree and iced drops the scroll state.
        let screen = mouse_area(screen);
        let screen = Element::from(match self.panel_open() {
            true => screen.on_press(Message::Dismiss),
            false => screen,
        });

        // The lit corner, behind everything; key art covers it.
        let screen = Element::from(
            container(screen)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::backdrop),
        );
        screen
    }

    /// The dialog on top, if one is open, and what a click on the scrim
    /// around it sends.
    fn dialog(&self) -> Option<(Element<'_, Message>, Message)> {
        let top = self.top_dialog()?;
        // Game Settings is the one card a click outside closes: it holds no
        // half-finished input.
        let settings_on_top = matches!(top, Dialog::GameSettings(_));
        let card = match top {
            Dialog::Stop(dialog) => self.stop_card(dialog),
            Dialog::QuitClient(dialog) => self.quit_client_card(dialog),
            Dialog::ModeRestart(on) => self.mode_restart_card(on),
            Dialog::OwnLoginRisk => own_login_risk_card(self.config.battle_net_in_background),
            Dialog::UninstallClient(dialog) => uninstall_client_card(dialog),
            Dialog::Version(dialog) => self.version_card_info(dialog),
            Dialog::Modify(dialog) => self.modify_card(dialog),
            Dialog::Install(dialog) => self.install_card(dialog),
            Dialog::Uninstall(dialog) => self.uninstall_card(dialog),
            Dialog::CancelDownload(dialog) => self.cancel_card(dialog),
            Dialog::Downgrade(dialog) => self.downgrade_card(dialog),
            Dialog::VersionPicker(picker) => self.version_card(picker),
            Dialog::AddonDetail(detail) => self.detail_card(detail),
            Dialog::Report(dialog) => self.report_card(dialog),
            // Closes on a click outside it, so a click inside that no control
            // wanted has to stop at the card, not reach the scrim.
            Dialog::GameSettings(settings) => {
                mouse_area(self.game_settings_card(settings)).on_press(Message::MenuClick).into()
            }
            Dialog::ProtonInstaller(tab) => self.proton_installer_card(tab),
            Dialog::PatchNotes(notes) => self.patch_notes_card(notes),
            Dialog::UpdateNotice(available) => self.update_card(available),
        };
        // A click no control in the dialog wanted closes a dropdown open in
        // it, as a click on a page does; otherwise it only stops at the dialog.
        let on_scrim = match (self.panel_open(), settings_on_top) {
            (true, _) => Message::Dismiss,
            (false, true) => Message::CloseGameSettings,
            (false, false) => Message::MenuClick,
        };
        Some((card, on_scrim))
    }
}

/// `card` over a scrim, which keeps every press the card does not take.
fn modal<'a>(card: Element<'a, Message>, on_scrim: Message) -> Element<'a, Message> {
    focus::layer(mouse_area(container(card).center(Length::Fill).style(theme::scrim)).on_press(on_scrim))
}

/// Setup is not finished: says what is missing, the way there, and a close.
fn setup_notice(missing: &str) -> Element<'_, Message> {
    container(
        column![
            text(missing).size(theme::BODY),
            row![
                secondary("Ignore", Message::ShowSetupNotice(false)).enabled(true),
                Space::new().width(Length::Fill),
                secondary("Close", Message::SetupNoticeClose).enabled(true),
                secondary("Open setup", Message::SetupNoticeOpen).enabled(true),
            ]
            .spacing(theme::SM),
        ]
        .spacing(theme::SM)
        .width(Length::Fixed(380.0)),
    )
    .padding(theme::MD)
    .style(theme::floating)
    .into()
}

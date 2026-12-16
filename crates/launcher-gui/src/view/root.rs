//! The window under the first-run wizard: a screen, and what is over it.

use crate::*;
use iced::widget::column;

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
        container(card).width(Length::Fill).height(Length::Fill).style(theme::backdrop).into()
    }

    /// The screen being shown, with the download manager hanging off its
    /// button, any dialog over both, and the click that closes a dropdown.
    pub(crate) fn screen_stack(&self) -> Element<'_, Message> {
        let screen = match self.screen {
            Screen::Dashboard => self.dashboard(),
            Screen::Updates => self.updates_screen(),
            Screen::Settings => self.settings(),
            Screen::Addons => self.addons_screen(),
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
            Some((card, on_scrim)) => stack![
                screen,
                focus::layer(
                    mouse_area(container(card).center(Length::Fill).style(theme::scrim))
                        .on_press(on_scrim),
                ),
            ]
            .into(),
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
        let card = match (
            &self.install_dialog,
            &self.uninstall_dialog,
            &self.cancel_dialog,
            &self.downgrade_dialog,
            &self.version_picker,
            &self.addon_detail,
            &self.report_dialog,
            &self.game_settings,
            &self.patch_notes,
            &self.update_notice,
        ) {
            (Some(dialog), ..) => Some(self.install_card(dialog)),
            (_, Some(dialog), ..) => Some(self.uninstall_card(dialog)),
            (_, _, Some(dialog), ..) => Some(self.cancel_card(dialog)),
            (_, _, _, Some(dialog), ..) => Some(self.downgrade_card(dialog)),
            (_, _, _, _, Some(picker), ..) => Some(self.version_card(picker)),
            (_, _, _, _, _, Some(detail), ..) => Some(self.detail_card(detail)),
            (_, _, _, _, _, _, Some(dialog), ..) => Some(self.report_card(dialog)),
            // Closes on a click outside it, so a click inside that no control
            // wanted has to stop at the card, not reach the scrim.
            (_, _, _, _, _, _, _, Some(settings), ..) => Some(
                mouse_area(self.game_settings_card(settings)).on_press(Message::MenuClick).into(),
            ),
            // Last, under dialogs the user opened; notes before the update notice.
            (.., Some(notes), _) => Some(self.patch_notes_card(notes)),
            (.., Some(available)) => Some(self.update_card(available)),
            _ => None,
        };
        let card = card
            .or_else(|| self.stop_dialog.as_ref().map(|d| self.stop_card(d)))
            .or_else(|| self.quit_client_dialog.as_ref().map(|d| self.quit_client_card(d)))
            .or_else(|| self.mode_restart.map(|on| self.mode_restart_card(on)))
            .or_else(|| self.version_dialog.as_ref().map(|d| self.version_card_info(d)))
            .or_else(|| self.modify_dialog.as_ref().map(|d| self.modify_card(d)))
            .or_else(|| self.proton_installer.map(|tab| self.proton_installer_card(tab)));
        let settings_on_top = self.game_settings.is_some()
            && self.install_dialog.is_none()
            && self.uninstall_dialog.is_none()
            && self.cancel_dialog.is_none()
            && self.downgrade_dialog.is_none()
            && self.version_picker.is_none()
            && self.addon_detail.is_none()
            && self.report_dialog.is_none();
        // A click no control in the dialog wanted closes a dropdown open in
        // it, as a click on a page does; otherwise it only stops at the dialog.
        let on_scrim = match (self.panel_open(), settings_on_top) {
            (true, _) => Message::Dismiss,
            // Game Settings is the one card a click outside closes: it holds
            // no half-finished input.
            (false, true) => Message::CloseGameSettings,
            (false, false) => Message::MenuClick,
        };
        card.map(|card| (card, on_scrim))
    }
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

//! Lightforge's own Battle.net sign-in.

use crate::*;
use iced::widget::column;
use lightforge_bnet::Method;

impl Lightforge {
    pub(crate) fn own_login_group(&self) -> Element<'_, Message> {
        let mut rows = vec![setting(
            "Sign in without Battle.net (Experimental)",
            "Play signs you in to your games by itself, and Battle.net is no longer needed.",
            self.hint(
                "You sign in on Blizzard's page in your browser, and Lightforge never sees the \
                 password. The sign-in is kept in your keyring. Switching this off deletes it.",
            ),
            switch("own login", self.config.own_login, Message::OwnLogin),
        )];
        if self.config.own_login {
            rows.push(self.account_row());
            if self.setup.as_ref().is_some_and(|status| status.battle_net) {
                rows.push(setting(
                    "Battle.net is still installed",
                    "The games Lightforge starts itself no longer need it.",
                    None,
                    secondary("Uninstall", Message::AskUninstallClient)
                        .enabled(matches!(self.account, Account::SignedIn) && !self.setup_running),
                ));
            }
        }
        column![setting_group(rows)]
            .extend(self.account_problem.as_ref().map(problem))
            .spacing(theme::SM)
            .into()
    }

    fn account_row(&self) -> Element<'_, Message> {
        // Both sign in as the same program, and the later one ends the other.
        let free = !self.client_up;
        let about = match &self.account {
            Account::Checking => "Asking the keyring.".to_owned(),
            Account::SigningIn(_) => "Finish signing in on Blizzard's page.".to_owned(),
            Account::Reading(_) => "Reading your games.".to_owned(),
            Account::SignedOut | Account::SignedIn if !free => "Quit Battle.net first: only one of the two can be signed in.".to_owned(),
            Account::SignedOut => "Not signed in.".to_owned(),
            Account::SignedIn => match self.config.wow_accounts.as_slice() {
                [] if self.config.owned_games.is_none() => "Signed in. Refresh to list your games.".to_owned(),
                [] => "Signed in. There is no World of Warcraft on this account.".to_owned(),
                accounts => {
                    let names: Vec<String> = accounts.iter().map(ToString::to_string).collect();
                    format!("Signed in: {}", names.join(", "))
                }
            },
        };
        let more = self.hint(
            "Use a window if your browser does not come back to Lightforge. It needs Chrome or \
             Chromium, and forgets everything when it closes.",
        );
        let controls = match &self.account {
            Account::Checking => row![],
            Account::SigningIn(_) => row![secondary("Cancel", Message::AccountSignInCancel).enabled(true)],
            Account::SignedOut if !free => row![self.quit_client_button()],
            Account::SignedOut => row![
                secondary("Use a window", Message::AccountSignIn(Method::Window)).enabled(free),
                action_button("Sign in", theme::ACCENT, Message::AccountSignIn(Method::DefaultBrowser)).enabled(free),
            ],
            Account::SignedIn => row![
                match free {
                    true => secondary("Refresh", Message::AccountRead).enabled(true),
                    false => self.quit_client_button(),
                },
                secondary("Sign out", Message::AccountSignOut).enabled(true),
            ],
            Account::Reading(_) => row![secondary("Sign out", Message::AccountSignOut).enabled(true)],
        };
        setting("Battle.net account", about, more, controls.spacing(theme::SM))
    }

    /// The header has no button for a client that is open all the same.
    fn quit_client_button(&self) -> Element<'static, Message> {
        secondary("Quit Battle.net", Message::AskQuitBattleNet).enabled(!self.busy && !self.quitting_client)
    }
}

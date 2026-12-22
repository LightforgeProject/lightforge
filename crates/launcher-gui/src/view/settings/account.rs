//! Lightforge's own Battle.net sign-in, above the client's settings.

use crate::*;
use iced::widget::column;
use lightforge_bnet::Method;

impl Lightforge {
    pub(crate) fn own_login_group(&self) -> Element<'_, Message> {
        let mut rows = vec![setting(
            "Sign in without Battle.net (Experimental)",
            "Play signs World of Warcraft in by itself. Other games still use Battle.net.",
            self.hint(
                "You sign in on Blizzard's page in your browser, and Lightforge never sees the \
                 password. The sign-in is kept in your keyring. Switching this off deletes it. \
                 Play closes Battle.net first, since only one of the two can be signed in.",
            ),
            switch("own login", self.config.own_login, Message::OwnLogin),
        )];
        if self.config.own_login {
            rows.push(self.account_row());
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
            Account::Reading(_) => "Reading your World of Warcraft accounts.".to_owned(),
            Account::SignedOut | Account::SignedIn if !free => "Quit Battle.net first: only one of the two can be signed in.".to_owned(),
            Account::SignedOut => "Not signed in.".to_owned(),
            Account::SignedIn => match self.config.wow_accounts.as_slice() {
                [] => "Signed in. Refresh to list your World of Warcraft accounts.".to_owned(),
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
            Account::SignedOut => row![
                secondary("Use a window", Message::AccountSignIn(Method::Window)).enabled(free),
                action_button("Sign in", theme::ACCENT, Message::AccountSignIn(Method::DefaultBrowser)).enabled(free),
            ],
            Account::SignedIn => row![
                secondary("Refresh", Message::AccountRead).enabled(free),
                secondary("Sign out", Message::AccountSignOut).enabled(true),
            ],
            Account::Reading(_) => row![secondary("Sign out", Message::AccountSignOut).enabled(true)],
        };
        setting("Battle.net account", about, more, controls.spacing(theme::SM))
    }
}

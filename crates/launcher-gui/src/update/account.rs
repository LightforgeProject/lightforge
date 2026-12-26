//! Lightforge's own Battle.net sign-in: agreeing to it, signing in and out,
//! and which World of Warcraft account a game plays on.

use lightforge_bnet::site::TEST_REALMS;
use lightforge_core::portal::{self, Portal};

use crate::*;

impl Lightforge {
    pub(crate) fn update_account(&mut self, message: Message) -> Result<Task<Message>, Message> {
        Ok(match message {
            Message::OwnLogin(true) => {
                self.own_login_risk = true;
                Task::none()
            }

            // Off leaves nothing behind that could sign in.
            Message::OwnLogin(false) => {
                self.config.own_login = false;
                let forgotten = self.forget_account();
                Task::batch([forgotten, self.setup_status(), self.way_in_changed()])
            }

            Message::OwnLoginAccept => {
                self.own_login_risk = false;
                self.config.own_login = true;
                self.config.use_cdn_codes();
                if let Some(code) = lightforge_core::standalone::cdn_code(&self.selected.code) {
                    self.selected.code = code;
                }
                let seamless = std::mem::take(&mut self.config.battle_net_in_background);
                self.save_config();
                let close = match seamless {
                    true => self.apply_mode(),
                    false => Task::none(),
                };
                Task::batch([close, self.check_account(), self.setup_status(), self.way_in_changed()])
            }

            Message::OwnLoginDecline => {
                self.own_login_risk = false;
                Task::none()
            }

            Message::AccountChecked(answer) => {
                // Overtaken by the switch or a sign-in.
                if !matches!(self.account, Account::Checking) {
                    return Ok(Task::none());
                }
                self.account = match answer {
                    Ok(true) => Account::SignedIn,
                    Ok(false) => Account::SignedOut,
                    Err(e) => {
                        self.account_problem = Some(e);
                        Account::SignedOut
                    }
                };
                // Reading the games renews the sign-in as well.
                match self.config.owned_games.is_none() {
                    true => self.read_missing_accounts(),
                    false => self.refresh_sign_in(),
                }
            }

            Message::AccountRefresh => self.refresh_sign_in(),

            Message::AccountSignIn(method) => {
                self.account_problem = None;
                let (task, handle) =
                    Task::perform(tasks::account_sign_in(method), Message::AccountSignedIn).abortable();
                self.account = Account::SigningIn(handle.abort_on_drop());
                task
            }

            // Asked again: it may have been kept just before the click.
            Message::AccountSignInCancel => self.check_account(),

            Message::AccountSignedIn(outcome) => {
                if !matches!(self.account, Account::SigningIn(_)) {
                    return Ok(Task::none());
                }
                match outcome {
                    Ok(()) => {
                        // PLAY may have asked for this.
                        self.error = None;
                        // Only now: until a sign-in worked, the client is the way in.
                        if self.setup.as_ref().is_some_and(|status| status.battle_net) {
                            self.offer_client_uninstall();
                        }
                        self.read_accounts()
                    }
                    Err(e) => {
                        self.account_problem = Some(e);
                        self.account = Account::SignedOut;
                        Task::none()
                    }
                }
            }

            Message::AccountRead => self.read_accounts(),

            Message::AccountsRead(answer) => {
                if !matches!(self.account, Account::Reading(_)) {
                    return Ok(Task::none());
                }
                self.account = Account::SignedIn;
                match answer {
                    Ok(Some(games)) => {
                        self.config.wow_accounts = games.wow_accounts;
                        self.config.owned_games = Some(games.owned);
                        self.save_config();
                    }
                    Ok(None) => {
                        self.account = Account::SignedOut;
                        self.account_problem = Some("the saved sign-in is gone or no longer accepted: sign in again".into());
                    }
                    Err(e) => self.account_problem = Some(e),
                }
                Task::none()
            }

            Message::AccountSignOut => self.forget_account(),

            Message::AccountSignedOut(outcome) => {
                if let Err(e) = outcome {
                    self.account_problem = Some(e);
                    // Still in the keyring, so still offered to sign out.
                    if self.config.own_login {
                        self.account = Account::SignedIn;
                    }
                }
                Task::none()
            }

            Message::WowAccountPicked(account) => {
                match self.config.product_mut(&self.selected.code) {
                    Some(product) => product.profile.wow_account = Some(account),
                    None => {
                        self.error = Some(format!("{} is not a managed game", self.selected.label).into());
                        return Ok(Task::none());
                    }
                }
                self.save_config();
                // PLAY may have asked for this.
                self.error = None;
                Task::none()
            }

            other => return Err(other),
        })
    }

    /// A standalone game changes hands with the switch.
    fn way_in_changed(&mut self) -> Task<Message> {
        self.refresh_catalog();
        self.sync_choices();
        Task::batch([self.read_installed_versions(), self.reload(self.selected.code.clone())])
    }

    pub(crate) fn offer_client_uninstall(&mut self) {
        let games = self
            .installed_products()
            .into_iter()
            .filter(|(code, _)| self.kind_of(code) == Kind::HandOff)
            .map(|(_, label)| label)
            .collect();
        self.uninstall_client_dialog = Some(UninstallClientDialog { games, working: false });
    }

    /// Ask the keyring whether there is a sign-in. Never prompts.
    pub(crate) fn check_account(&mut self) -> Task<Message> {
        if !self.config.own_login {
            return Task::none();
        }
        self.account_problem = None;
        self.account = Account::Checking;
        Task::perform(tasks::account_saved(), Message::AccountChecked)
    }

    /// Read the games of a sign-in that has none listed yet, one made in the
    /// terminal, while Battle.net was still up, or before they were kept.
    pub(crate) fn read_missing_accounts(&mut self) -> Task<Message> {
        match &self.account {
            Account::SignedIn if self.config.owned_games.is_none() && !self.client_up && !self.in_play() => {
                self.read_accounts()
            }
            _ => Task::none(),
        }
    }

    fn refresh_sign_in(&self) -> Task<Message> {
        // PLAY renews it too, and a game being played needs nothing.
        if !matches!(self.account, Account::SignedIn) || self.in_play() {
            return Task::none();
        }
        Task::future(tasks::refresh_sign_in(self.layout.clone())).discard()
    }

    fn read_accounts(&mut self) -> Task<Message> {
        self.account_problem = None;
        let (task, handle) = Task::perform(tasks::account_games(), Message::AccountsRead).abortable();
        self.account = Account::Reading(handle.abort_on_drop());
        task
    }

    fn forget_account(&mut self) -> Task<Message> {
        self.account_problem = None;
        self.account = Account::SignedOut;
        self.config.wow_accounts.clear();
        self.config.owned_games = None;
        if self.games_filter == GamesFilter::Mine {
            self.games_filter = GamesFilter::All;
        }
        for product in &mut self.config.products {
            product.profile.wow_account = None;
        }
        self.save_config();
        Task::perform(tasks::account_sign_out(), Message::AccountSignedOut)
    }

    /// The accounts `code` can sign in with where `portal` logs in.
    fn accounts_for(&self, code: &ProductCode, portal: Option<Portal>) -> Vec<WowAccount> {
        if !self.config.own_login {
            return Vec::new();
        }
        let branch = self.catalog.get(code).map(|entry| entry.branch);
        let on_branch = |account: &WowAccount| match branch {
            Some(Branch::Live) => account.region != TEST_REALMS,
            Some(Branch::Ptr | Branch::Ptr2) => account.region == TEST_REALMS,
            Some(Branch::Beta) | None => true,
        };
        self.config
            .wow_accounts
            .iter()
            .filter(|account| on_branch(account) && portal::reaches(portal, &account.region))
            .cloned()
            .collect()
    }

    fn picked_account(&self, code: &ProductCode, accounts: &[WowAccount]) -> Option<WowAccount> {
        let picked = self.config.product(code)?.profile.wow_account.as_ref()?;
        accounts.iter().find(|account| *account == picked).cloned()
    }

    /// The play card's account picker: the choices and the one made. `None`
    /// where there is nothing to choose.
    pub(crate) fn account_picker(&self) -> Option<(Vec<WowAccount>, Option<WowAccount>)> {
        let accounts = self.accounts_for(&self.selected.code, self.local.portal);
        let picked = self.picked_account(&self.selected.code, &accounts);
        (accounts.len() > 1).then_some((accounts, picked))
    }

    /// What a direct start of `code` signs in with; see [`Self::login_for`].
    ///
    /// # Errors
    /// Also when a standalone game has no sign-in to use: it has no login
    /// screen of its own.
    pub(crate) fn sign_in_for(&self, code: &ProductCode) -> Result<Option<tasks::Login>, String> {
        if self.kind_of(code) != Kind::Standalone {
            return Ok(self.login_for(code)?.map(tasks::Login::Wow));
        }
        match self.account {
            Account::SignedOut => {
                Err(format!("sign in under Settings › Account first: {} does not start without it", self.label_of(code)))
            }
            _ => Ok(Some(tasks::Login::Standalone)),
        }
    }

    /// Who a direct start of `code` signs in as, `None` for the game's own
    /// login screen. A second client is on its own: an account plays once.
    ///
    /// # Errors
    /// When there are several accounts and none was picked.
    pub(crate) fn login_for(&self, code: &ProductCode) -> Result<Option<WowAccount>, String> {
        if matches!(self.account, Account::SignedOut)
            || self.kind_of(code) != Kind::Managed
            || self.session(code).is_some()
        {
            return Ok(None);
        }
        let portal = portal::read(&self.layout.wtf_dir(code).join("Config.wtf"));
        let mut accounts = self.accounts_for(code, portal);
        match self.picked_account(code, &accounts) {
            Some(picked) => Ok(Some(picked)),
            None if accounts.len() > 1 => {
                Err(format!("choose which World of Warcraft account {} plays on, next to its region", self.label_of(code)))
            }
            None => Ok(accounts.pop()),
        }
    }
}

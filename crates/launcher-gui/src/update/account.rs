//! Lightforge's own Battle.net sign-in: agreeing to it, signing in and out,
//! and which World of Warcraft account a game plays on.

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
                self.forget_account()
            }

            Message::OwnLoginAccept => {
                self.own_login_risk = false;
                self.config.own_login = true;
                self.save_config();
                self.check_account()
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
                Task::none()
            }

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
                    Ok(()) => self.read_accounts(),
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
                    Ok(Some(accounts)) => {
                        self.config.wow_accounts = accounts;
                        self.save_config();
                    }
                    Ok(None) => {
                        self.account = Account::SignedOut;
                        self.account_problem = Some("Battle.net no longer accepts the saved sign-in".into());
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
                Task::none()
            }

            other => return Err(other),
        })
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

    fn read_accounts(&mut self) -> Task<Message> {
        self.account_problem = None;
        let (task, handle) = Task::perform(tasks::wow_accounts(), Message::AccountsRead).abortable();
        self.account = Account::Reading(handle.abort_on_drop());
        task
    }

    fn forget_account(&mut self) -> Task<Message> {
        self.account_problem = None;
        self.account = Account::SignedOut;
        self.config.wow_accounts.clear();
        for product in &mut self.config.products {
            product.profile.wow_account = None;
        }
        self.save_config();
        Task::perform(tasks::account_sign_out(), Message::AccountSignedOut)
    }

    /// The accounts the selected game can sign in with, where there is a
    /// choice to make.
    pub(crate) fn account_choices(&self) -> Vec<WowAccount> {
        if !self.config.own_login {
            return Vec::new();
        }
        let mut accounts = self.config.wow_accounts.clone();
        accounts.retain(|account| lightforge_core::portal::reaches(self.local.portal, &account.region));
        match accounts.len() {
            1 => Vec::new(),
            _ => accounts,
        }
    }
}

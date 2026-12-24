//! Lightforge's own Battle.net sign-in: the keyring, the browser, the accounts.

use lightforge_bnet::site::{GameAccount, TEST_REALMS};
use lightforge_bnet::{keyring, Error, Method, Token};
use lightforge_core::paths::Layout;
use lightforge_core::product::{self, ProductCode, WowAccount};

use super::{off_runtime, Problem};

pub(crate) async fn account_saved() -> Result<bool, Problem> {
    off_runtime("keyring", keyring::is_saved).await?.map_err(|e| Problem::of(&e))
}

pub(crate) async fn account_sign_in(method: Method) -> Result<(), Problem> {
    lightforge_bnet::sign_in(method).await.map_err(|e| Problem::of(&e))
}

/// What the signed-in account can play.
#[derive(Debug, Clone)]
pub(crate) struct AccountGames {
    pub(crate) wow_accounts: Vec<WowAccount>,
    /// Program codes, each once.
    pub(crate) owned: Vec<String>,
}

impl AccountGames {
    fn of(accounts: &[GameAccount]) -> Self {
        // A test realm account is handed out without the game being bought.
        let mut owned: Vec<String> =
            accounts.iter().filter(|a| a.region != TEST_REALMS).map(|a| a.program.clone()).collect();
        owned.sort();
        owned.dedup();
        Self { wow_accounts: accounts.iter().filter_map(GameAccount::wow_account).collect(), owned }
    }
}

/// `None` when Battle.net no longer takes the saved sign-in.
pub(crate) async fn account_games() -> Result<Option<AccountGames>, Problem> {
    match lightforge_bnet::connect().await {
        Ok(mut server) => {
            let accounts = lightforge_bnet::game_accounts(&mut server).await;
            server.close().await;
            let accounts = accounts.map_err(|e| Problem::of(&e))?;
            Ok(Some(AccountGames::of(&accounts)))
        }
        Err(Error::NotSignedIn | Error::SignInExpired) => Ok(None),
        Err(e) => Err(Problem::of(&e)),
    }
}

/// What one start of World of Warcraft signs in with. May open the browser.
pub(crate) async fn wow_token() -> Result<Token, Error> {
    let mut server = lightforge_bnet::connect_or_renew().await?;
    let token = lightforge_bnet::wow_token(&mut server).await;
    server.close().await;
    token
}

/// What one start of a standalone game signs in with. May open the browser.
pub(crate) async fn standalone_login(code: &ProductCode) -> Result<(GameAccount, Token), Problem> {
    let program = product::program(code).ok_or_else(|| format!("no program code known for {code}"))?;
    let mut server = lightforge_bnet::connect_or_renew().await.map_err(|e| Problem::of(&e))?;
    let login = lightforge_bnet::game_login(&mut server, program).await;
    server.close().await;
    login.map_err(|e| Problem::of(&e))
}

/// Keep the sign-in from getting old enough for Blizzard to question it.
/// Nothing the user has to know about when it fails: PLAY tries again.
pub(crate) async fn refresh_sign_in(layout: Layout) {
    // Signing in would end the official client's session.
    if lightforge_core::preflight::client_running(&layout) {
        return;
    }
    if let Err(e) = lightforge_bnet::refresh().await {
        tracing::warn!("could not renew the Battle.net sign-in: {}", Problem::of(&e).message);
    }
}

pub(crate) async fn account_sign_out() -> Result<(), Problem> {
    off_runtime("keyring", keyring::delete).await?.map(drop).map_err(|e| Problem::of(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_counts_once_and_not_for_its_test_realm() {
        let account = |program: &str, region: &str| GameAccount {
            program: program.into(),
            name: String::new(),
            region: region.into(),
            game: String::new(),
            status: String::new(),
        };
        let games = AccountGames::of(&[
            account("WoW", "EU"),
            account("WoW", "US"),
            account("Fen", "PTR"),
            account("D3", "EU"),
        ]);
        assert_eq!(games.owned, ["D3", "WoW"]);
        assert_eq!(games.wow_accounts.len(), 2);
    }
}

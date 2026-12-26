//! Lightforge's own Battle.net sign-in: the keyring, the browser, the accounts.

use lightforge_bnet::site::GameAccount;
use lightforge_bnet::{keyring, Error, Method, Token};
use lightforge_core::paths::Layout;
use lightforge_core::product::{ProductCode, WowAccount};
use lightforge_core::tact::version::Region;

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

/// `None` when there is no saved sign-in, or Battle.net no longer takes it.
pub(crate) async fn account_games() -> Result<Option<AccountGames>, Problem> {
    match lightforge_bnet::connect().await {
        Ok(mut server) => {
            let games = async {
                let accounts = lightforge_bnet::game_accounts(&mut server).await?;
                let owned = lightforge_bnet::playable(&mut server, &accounts).await?;
                Ok(AccountGames { wow_accounts: accounts.iter().filter_map(GameAccount::wow_account).collect(), owned })
            }
            .await;
            server.close().await;
            games.map(Some).map_err(|e: Error| Problem::of(&e))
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
pub(crate) async fn standalone_login(code: &ProductCode, region: Region) -> Result<(GameAccount, Token), Problem> {
    let mut server = lightforge_bnet::connect_or_renew().await.map_err(|e| Problem::of(&e))?;
    let login = lightforge_bnet::game_login(&mut server, code, region).await;
    server.close().await;
    login.map_err(|e| Problem::of(&e))
}

/// Whether the login server lets the account play `code`. Yes when it cannot be
/// asked: PLAY asks again.
pub(crate) async fn may_play(code: &ProductCode) -> bool {
    let Some(program) = lightforge_core::product::program(code) else { return true };
    let unknown = |e: Error| {
        tracing::warn!("could not ask whether {code} is on the account: {}", Problem::of(&e).message);
        true
    };
    let mut server = match lightforge_bnet::connect().await {
        Ok(server) => server,
        Err(e) => return unknown(e),
    };
    let token = server.game_token(program).await;
    server.close().await;
    match token {
        Ok(_) => true,
        Err(Error::Refused { .. }) => false,
        Err(e) => unknown(e),
    }
}

/// Keep the sign-in from getting old enough for Blizzard to question it.
/// Nothing the user has to know about when it fails: PLAY tries again.
pub(crate) async fn refresh_sign_in(layout: Layout) {
    // Signing in would end the official client's session.
    if lightforge_core::preflight::client_running(&layout) {
        return;
    }
    match lightforge_bnet::refresh().await {
        Ok(()) => {}
        Err(Error::SignInExpired) => {
            tracing::info!("the saved Battle.net sign-in is too old to renew quietly: the next PLAY opens the browser");
        }
        Err(e) => tracing::warn!("could not renew the Battle.net sign-in: {}", Problem::of(&e).message),
    }
}

pub(crate) async fn account_sign_out() -> Result<(), Problem> {
    off_runtime("keyring", keyring::delete).await?.map(drop).map_err(|e| Problem::of(&e))
}

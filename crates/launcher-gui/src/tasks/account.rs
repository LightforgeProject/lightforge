//! Lightforge's own Battle.net sign-in: the keyring, the browser, the accounts.

use lightforge_bnet::site::GameAccount;
use lightforge_bnet::{keyring, Error, Method, Token};
use lightforge_core::paths::Layout;
use lightforge_core::product::WowAccount;

use super::{off_runtime, Problem};

pub(crate) async fn account_saved() -> Result<bool, Problem> {
    off_runtime("keyring", keyring::is_saved).await?.map_err(|e| Problem::of(&e))
}

pub(crate) async fn account_sign_in(method: Method) -> Result<(), Problem> {
    lightforge_bnet::sign_in(method).await.map_err(|e| Problem::of(&e))
}

/// `None` when Battle.net no longer takes the saved sign-in.
pub(crate) async fn wow_accounts() -> Result<Option<Vec<WowAccount>>, Problem> {
    match lightforge_bnet::connect().await {
        Ok(mut server) => {
            let accounts = lightforge_bnet::game_accounts(&mut server).await;
            server.close().await;
            let accounts = accounts.map_err(|e| Problem::of(&e))?;
            Ok(Some(accounts.iter().filter_map(GameAccount::wow_account).collect()))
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

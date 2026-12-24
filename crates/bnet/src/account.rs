//! The saved sign-in, put to use.

use crate::site::{self, GameAccount};
use crate::{keyring, signin, Error, LoginServer, Result, Token, Verdict};

/// Every World of Warcraft version, test realms included.
pub(crate) const WOW: &str = "WoW";

/// What the user has to agree to before anything here runs.
pub const RISK: &str = "Blizzard's terms only allow its own client to sign you in, so using this could get your \
    account suspended.";

/// Signed in to the login server with the saved sign-in.
///
/// # Errors
/// [`Error::NotSignedIn`] without a saved sign-in, [`Error::SignInExpired`]
/// when the server no longer takes it.
pub async fn connect() -> Result<LoginServer> {
    let login = keyring::on_thread(keyring::load).await?.ok_or(Error::NotSignedIn)?;
    let mut server = LoginServer::connect().await?;
    match server.sign_in(&login).await? {
        Verdict::SignedIn => return Ok(server),
        Verdict::Refused => tracing::info!("the login server refused the saved sign-in"),
        Verdict::Checkpoint(_) => tracing::info!("the login server wants a page seen before it takes the saved sign-in"),
    }
    server.close().await;
    Err(Error::SignInExpired)
}

/// [`connect`], with the user's browser opened for a new sign-in when the
/// saved one is turned down.
///
/// Not at the checkpoint's own page: that returns to an address of
/// Blizzard's, where only the official client can pick the token up.
pub async fn connect_or_renew() -> Result<LoginServer> {
    match connect().await {
        Err(Error::SignInExpired) => {}
        connected => return connected,
    }
    signin::renew().await?;
    connect().await
}

/// Every game account of whoever is signed in.
pub async fn game_accounts(server: &mut LoginServer) -> Result<Vec<GameAccount>> {
    site::game_accounts(&server.game_token(site::SITE_PROGRAM).await?).await
}

/// A token World of Warcraft signs in with, once.
pub async fn wow_token(server: &mut LoginServer) -> Result<Token> {
    server.game_token(WOW).await
}

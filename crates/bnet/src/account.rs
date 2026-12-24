//! The saved sign-in, put to use.

use crate::keyring::Saved;
use crate::server::CLIENT_PROGRAM;
use crate::site::{self, GameAccount};
use crate::{keyring, signin, Error, LoginServer, Result, Token, Verdict};

/// Every World of Warcraft version, test realms included.
pub(crate) const WOW: &str = "WoW";

/// What the user has to agree to before anything here runs.
pub const RISK: &str = "Blizzard's terms only allow its own client to sign you in, so using this could get your \
    account suspended.";

/// Signed in to the login server with the saved sign-in, which is renewed on
/// the way: the server wants a web page seen before it takes an old one.
///
/// # Errors
/// [`Error::NotSignedIn`] without a saved sign-in, [`Error::SignInExpired`]
/// when the server no longer takes it.
pub async fn connect() -> Result<LoginServer> {
    connect_with(true).await
}

/// Renew the saved sign-in while the server still takes it. Shows nothing: a
/// locked keyring stays locked.
pub async fn refresh() -> Result<()> {
    connect_with(false).await?.close().await;
    Ok(())
}

async fn connect_with(may_ask: bool) -> Result<LoginServer> {
    let saved = keyring::on_thread(move || keyring::load(may_ask)).await?.ok_or(Error::NotSignedIn)?;
    // The spare first: it is the newer one, and works only once anyway.
    for (login, which) in saved.spare.iter().map(|spare| (spare, "renewed")).chain([(&saved.login, "original")]) {
        let mut server = LoginServer::connect().await?;
        match server.sign_in(login).await? {
            Verdict::SignedIn => {
                tracing::info!("signed in to the login server with the {which} sign-in");
                keep_spare(&mut server, saved.login.clone()).await;
                return Ok(server);
            }
            Verdict::Refused => tracing::info!("the login server refused the {which} sign-in"),
            Verdict::Checkpoint(_) => {
                tracing::info!("the login server wants a page seen before it takes the {which} sign-in");
            }
        }
        server.close().await;
    }
    Err(Error::SignInExpired)
}

/// Never fatal: without one the original login is tried again.
async fn keep_spare(server: &mut LoginServer, login: Token) {
    let kept = async {
        let spare = server.game_token(CLIENT_PROGRAM).await?;
        keyring::on_thread(move || keyring::replace(&login, &Saved { login: login.clone(), spare: Some(spare) })).await
    };
    if let Err(e) = kept.await {
        tracing::warn!("could not renew the saved sign-in: {e}");
    }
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
    site::game_accounts(&server.game_token(CLIENT_PROGRAM).await?).await
}

/// The account and one-time token to sign in to `program` with, for a game
/// that has one account per person.
///
/// # Errors
/// [`Error::NotOwned`] when the account does not have the game.
pub async fn game_login(server: &mut LoginServer, program: &str) -> Result<(GameAccount, Token)> {
    let account = game_accounts(server).await?.into_iter().find(|account| account.program == program);
    let account = account.ok_or(Error::NotOwned)?;
    Ok((account, server.game_token(program).await?))
}

/// A token World of Warcraft signs in with, once.
pub async fn wow_token(server: &mut LoginServer) -> Result<Token> {
    server.game_token(WOW).await
}

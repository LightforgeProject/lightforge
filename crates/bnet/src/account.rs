//! The saved sign-in, put to use.

use crate::site::{self, GameAccount};
use crate::{keyring, Error, LoginServer, Result, Token, Verdict};

/// Every World of Warcraft version, test realms included.
pub(crate) const WOW: &str = "WoW";

/// What the user has to agree to before anything here runs.
pub const RISK: &str = "Blizzard has not authorised Lightforge to connect to its login server, and its \
    licence agreement (section 1.C.ix) forbids programs it has not authorised. The server can tell it is \
    not the official client. Your account could be suspended.";

/// Signed in to the login server with the saved sign-in.
///
/// # Errors
/// [`Error::NotSignedIn`] without a saved sign-in, [`Error::SignInExpired`]
/// when the server no longer takes it.
pub async fn connect() -> Result<LoginServer> {
    let login = keyring::on_thread(keyring::load).await?.ok_or(Error::NotSignedIn)?;
    let mut server = LoginServer::connect().await?;
    match server.sign_in(&login).await? {
        Verdict::SignedIn => Ok(server),
        Verdict::Refused | Verdict::Checkpoint(_) => Err(Error::SignInExpired),
    }
}

/// Every game account of whoever is signed in.
pub async fn game_accounts(server: &mut LoginServer) -> Result<Vec<GameAccount>> {
    site::game_accounts(&server.game_token(site::SITE_PROGRAM).await?).await
}

/// A token World of Warcraft signs in with, once.
pub async fn wow_token(server: &mut LoginServer) -> Result<Token> {
    server.game_token(WOW).await
}

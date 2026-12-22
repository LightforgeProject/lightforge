//! The saved sign-in, put to use.

use crate::site::{self, GameAccount};
use crate::{keyring, Error, LoginServer, Result, Verdict};

/// What the user has to agree to before anything here runs.
pub const RISK: &str = "Blizzard has not authorised Lightforge to connect to its login server, and its \
    licence agreement (section 1.C.ix) forbids programs it has not authorised. The server can tell it is \
    not the official client. Your account could be suspended.";

/// Signed in to the login server, with what the account owns.
///
/// # Errors
/// [`Error::NotSignedIn`] without a saved sign-in, [`Error::SignInExpired`]
/// when the server no longer takes it.
pub async fn connect() -> Result<(LoginServer, Vec<GameAccount>)> {
    let login = keyring::on_thread(keyring::load).await?.ok_or(Error::NotSignedIn)?;
    let mut server = LoginServer::connect().await?;
    match server.sign_in(&login).await? {
        Verdict::SignedIn => {}
        Verdict::Refused | Verdict::Checkpoint(_) => return Err(Error::SignInExpired),
    }
    let accounts = site::game_accounts(&server.game_token(site::SITE_PROGRAM).await?).await?;
    Ok((server, accounts))
}

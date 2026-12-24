//! Signing in on Blizzard's own page.

use std::time::Duration;

use reqwest::Url;

use crate::{browser, keyring, window};
use crate::{Error, LoginServer, Result, Token, Verdict};

/// The official client's sign-in page, which ends with a login token.
const SIGN_IN: &str = "https://us.account.battle.net/login/en/?externalChallenge=login&app=app";

/// Enough for a password, an authenticator and a recovered account.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// The user's own browser, which returns to a port on localhost.
    DefaultBrowser,
    /// Chrome or Chromium with a throw-away profile, watched until it is done.
    Window,
}

/// How long a game waits for its user to sign in again before it starts
/// without.
const RENEWAL_PATIENCE: Duration = Duration::from_secs(3 * 60);

/// Let the user sign in, check the result with the login server and keep it
/// in the keyring. Nothing is kept that the server did not accept.
pub async fn sign_in(method: Method) -> Result<()> {
    keyring::save_unless_cancelled(accepted_login(method).await?).await
}

/// Replace a saved sign-in the server turned down. A browser that is still
/// signed in to Battle.net may need nothing from the user.
pub(crate) async fn renew() -> Result<()> {
    let login = tokio::time::timeout(RENEWAL_PATIENCE, accepted_login(Method::DefaultBrowser))
        .await
        .map_err(|_| Error::SignInTimeout)??;
    // Signed out while the browser was open.
    if !keyring::on_thread(keyring::is_saved).await? {
        return Err(Error::NotSignedIn);
    }
    keyring::save_unless_cancelled(login).await
}

async fn accepted_login(method: Method) -> Result<Token> {
    // Before the user types a password for nothing.
    keyring::on_thread(keyring::available).await?;

    let mut login = ask(method, SIGN_IN.parse().expect("a constant address")).await?;
    let mut server = LoginServer::connect().await?;
    let mut verdict = server.sign_in(&login).await?;
    if let Verdict::Checkpoint(page) = verdict {
        tracing::info!("the login server wants a page seen first");
        // It hangs up long before anyone has read the page.
        server.close().await;
        login = ask(method, page).await?;
        server = LoginServer::connect().await?;
        verdict = server.sign_in(&login).await?;
    }
    server.close().await;
    match verdict {
        Verdict::SignedIn => Ok(login),
        Verdict::Refused | Verdict::Checkpoint(_) => Err(Error::SignInExpired),
    }
}

async fn ask(method: Method, page: Url) -> Result<Token> {
    let asked = async {
        match method {
            Method::DefaultBrowser => browser::token_from(page).await,
            Method::Window => window::token_from(page).await,
        }
    };
    tokio::time::timeout(PATIENCE, asked).await.map_err(|_| Error::SignInTimeout)?
}

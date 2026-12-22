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

/// Let the user sign in, check the result with the login server and keep it
/// in the keyring. Nothing is kept that the server did not accept.
pub async fn sign_in(method: Method) -> Result<()> {
    // Before the user types a password for nothing.
    blocking(keyring::available).await?;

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
        Verdict::SignedIn => blocking(move || keyring::save(&login)).await,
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

/// The keyring blocks, for as long as its unlock prompt is open.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

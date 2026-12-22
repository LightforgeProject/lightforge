//! Lightforge's own Battle.net sign-in: the keyring, the browser, the accounts.

use lightforge_bnet::{keyring, Error, Method};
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
        Ok((server, accounts)) => {
            server.close().await;
            Ok(Some(accounts.iter().filter_map(|account| account.wow_account()).collect()))
        }
        Err(Error::NotSignedIn | Error::SignInExpired) => Ok(None),
        Err(e) => Err(Problem::of(&e)),
    }
}

pub(crate) async fn account_sign_out() -> Result<(), Problem> {
    off_runtime("keyring", keyring::delete).await?.map(drop).map_err(|e| Problem::of(&e))
}

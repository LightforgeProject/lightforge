//! Lightforge's own Battle.net sign-in, without the official client.
//!
//! 1. The user signs in on Blizzard's page, in a browser. Lightforge never
//!    sees the password; the page ends at an address holding a login token.
//! 2. The token is checked with the login server and kept in the keyring.
//!    Every connection to that server renews it.
//! 3. Each launch trades it for a game token that works once, which
//!    `lightforge-gamelogin.exe` leaves where the game looks for it.
//!
//! Blizzard has not authorised other programs to connect to its login server
//! (EULA 1.C.ix), so nothing here may run before the user has agreed to that.
//!
//! The protocol was learned from openbnet (GPL-3.0-or-later,
//! <https://github.com/GloriousEggroll/openbnet>); the code is our own.

mod account;
mod browser;
mod error;
pub mod keyring;
pub mod launch;
mod server;
mod signin;
pub mod site;
mod token;
mod window;
mod wire;

pub use account::{connect, connect_or_renew, game_accounts, game_login, playable, refresh, wow_token, RISK};
pub use error::{Error, Result};
pub use server::LoginServer;
pub(crate) use server::Verdict;
pub use signin::{sign_in, Method};
pub use token::Token;

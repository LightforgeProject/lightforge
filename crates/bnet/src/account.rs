//! The saved sign-in, put to use.

use lightforge_core::product::{self, Ownership, ProductCode};
use lightforge_core::standalone;
use lightforge_core::tact::version::Region;
use tokio::sync::Mutex;

use crate::keyring::Saved;
use crate::server::CLIENT_PROGRAM;
use crate::site::{self, GameAccount, TEST_REALMS};
use crate::{keyring, signin, window, Error, LoginServer, Result, Token, Verdict};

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
    // From the read to the renewal: a spare works once, so a second reader
    // would come with one that is spent.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    let saved = keyring::on_thread(move || keyring::load(may_ask)).await?.ok_or(Error::NotSignedIn)?;
    let mut check = None;
    // The spare first: it is the newer one, and works only once anyway.
    for (login, which) in saved.spare.iter().map(|spare| (spare, "renewed")).chain([(&saved.login, "original")]) {
        let mut server = LoginServer::connect().await?;
        match server.sign_in(login).await? {
            Verdict::SignedIn => {
                tracing::info!("signed in to the login server with the {which} sign-in");
                keep(&mut server, saved.login.clone(), saved.login.clone()).await;
                return Ok(server);
            }
            Verdict::Refused => tracing::info!("the login server refused the {which} sign-in"),
            Verdict::Checkpoint(page) => {
                tracing::info!("the login server wants a page seen before it takes the {which} sign-in");
                check = Some(page);
            }
        }
        server.close().await;
    }

    // The official client gets this page after a break too. It loads it, and
    // the page finishes by itself.
    let login = match check {
        Some(page) => window::token_unattended(page).await,
        None => return Err(Error::SignInExpired),
    };
    let login = match login {
        Ok(login) => login,
        Err(e) => {
            tracing::info!("the login server's page did not finish by itself: {e}");
            return Err(Error::SignInExpired);
        }
    };
    let mut server = LoginServer::connect().await?;
    match server.sign_in(&login).await? {
        Verdict::SignedIn => {
            tracing::info!("signed in to the login server after its page, which needed nobody");
            keep(&mut server, saved.login, login).await;
            Ok(server)
        }
        Verdict::Refused | Verdict::Checkpoint(_) => {
            tracing::info!("the login server did not take the sign-in its own page gave");
            server.close().await;
            Err(Error::SignInExpired)
        }
    }
}

/// Put `login` and a fresh spare where `old` was. Never fatal: at worst the
/// next connection takes longer.
async fn keep(server: &mut LoginServer, old: Token, login: Token) {
    let spare = match server.game_token(CLIENT_PROGRAM).await {
        Ok(spare) => Some(spare),
        Err(e) => {
            tracing::warn!("could not renew the saved sign-in: {e}");
            None
        }
    };
    if let Err(e) = keyring::on_thread(move || keyring::replace(&old, &Saved { login, spare })).await {
        tracing::warn!("could not keep the renewed sign-in: {e}");
    }
}

/// [`connect`], with the user's browser opened for a new sign-in when the
/// saved one is turned down.
///
/// At the sign-in page, not the one the server asked for: that one returns to
/// an address of Blizzard's, where the user's browser cannot pass the token on.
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

/// The programs of whoever is signed in, each once: those of `accounts`, and
/// the paid games the web site leaves out. It lists a game once it was played,
/// so one from Xbox Game Pass can be missing (Diablo IV, 2026-12-25); the login
/// server knows.
///
/// # Errors
/// When the connection fails part-way: a short list would read as games the
/// account does not have.
pub async fn playable(server: &mut LoginServer, accounts: &[GameAccount]) -> Result<Vec<String>> {
    let mut programs = listed_programs(accounts);
    for program in product::paid_programs() {
        if programs.iter().any(|listed| listed == program) {
            continue;
        }
        match server.game_token(program).await {
            Ok(_) => programs.push(program.to_owned()),
            Err(e @ (Error::Refused { .. } | Error::Protocol(_))) => tracing::info!("{program} is not on this account: {e}"),
            Err(e) => return Err(e),
        }
    }
    programs.sort();
    Ok(programs)
}

fn listed_programs(accounts: &[GameAccount]) -> Vec<String> {
    // A test realm account is handed out without the game being bought.
    let mut programs: Vec<String> =
        accounts.iter().filter(|account| account.region != TEST_REALMS).map(|account| account.program.clone()).collect();
    programs.sort();
    programs.dedup();
    programs
}

/// The account and one-time token to sign in to `code` with, for a game that
/// has one account per person. `region` is where to play, for a game that asks.
///
/// # Errors
/// [`Error::NotOwned`] when the account may not play the game.
pub async fn game_login(server: &mut LoginServer, code: &ProductCode, region: Region) -> Result<(GameAccount, Token)> {
    let accounts = game_accounts(server).await?;
    let program = product::program(code).ok_or(Error::NotOwned)?;
    let listed = listed_programs(&accounts).iter().any(|own| own == program);
    let mut account = account_for(code, program, region, accounts);
    if let Some(region) = standalone::of(code).and_then(|game| game.play_region(region)) {
        account.region = region.to_owned();
    }
    match server.game_token(program).await {
        Err(Error::Refused { .. }) if !listed => Err(Error::NotOwned),
        token => Ok((account, token?)),
    }
}

/// The one in `region` if there are several. A game that was never played has
/// none, and makes it then.
fn account_for(code: &ProductCode, program: &str, region: Region, accounts: Vec<GameAccount>) -> GameAccount {
    let here = standalone::region_name(region);
    let mut own: Vec<GameAccount> =
        accounts.into_iter().filter(|account| account.program == program && account.region != TEST_REALMS).collect();
    own.sort_by_key(|account| account.region != here);
    own.into_iter().next().unwrap_or_else(|| GameAccount {
        program: program.to_owned(),
        name: String::new(),
        region: match Ownership::of(code, &[]) {
            Some(Ownership::FreeToPlay) => here.to_owned(),
            _ => "GLOBAL".to_owned(),
        },
        game: String::new(),
        status: String::new(),
    })
}

/// A token World of Warcraft signs in with, once.
pub async fn wow_token(server: &mut LoginServer) -> Result<Token> {
    server.game_token(WOW).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(program: &str, region: &str) -> GameAccount {
        GameAccount {
            program: program.to_owned(),
            name: String::new(),
            region: region.to_owned(),
            game: String::new(),
            status: "Good".to_owned(),
        }
    }

    fn region(code: &str, accounts: &[GameAccount]) -> String {
        let code = ProductCode::from(code.to_owned());
        account_for(&code, product::program(&code).unwrap(), Region::Eu, accounts.to_vec()).region
    }

    #[test]
    fn hearthstone_is_played_where_the_account_is_and_in_the_chosen_region_if_it_has_both() {
        assert_eq!(region("hsb", &[account("W3", "EU"), account("WTCG", "US")]), "US");
        assert_eq!(region("hsb", &[account("WTCG", "US"), account("WTCG", "EU")]), "EU");
    }

    #[test]
    fn a_game_that_was_never_played_gets_an_account_made_up() {
        assert_eq!(region("hsb", &[]), "EU");
        assert_eq!(region("fenris", &[account("WoW", "EU")]), "GLOBAL");
        assert_eq!(region("fenris", &[account("Fen", TEST_REALMS)]), "GLOBAL", "not on the test realm");
    }

    #[test]
    fn a_game_counts_once_and_not_for_its_test_realm() {
        let accounts = [account("WoW", "EU"), account("WoW", "US"), account("Fen", TEST_REALMS), account("D3", "EU")];
        assert_eq!(listed_programs(&accounts), ["D3", "WoW"]);
    }
}

//! What the account owns, from Blizzard's account site.
//!
//! The site's session is made from a token for this one read and dropped
//! again: no cookie is ever stored.

use std::time::Duration;

use lightforge_core::product::WowAccount;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;

use crate::{Error, Result, Token};

const SSO: &str = "https://us.account.battle.net/login/sso";
/// Where the site sets its own session up from the sign-in.
const ACCOUNT_LOGIN: &str = "https://account.battle.net/oauth2/authorization/account-settings";
const GAMES: &str = "https://account.battle.net/api/games-and-subs";

const USER_AGENT: &str = concat!("Lightforge/", env!("CARGO_PKG_VERSION"));
const PATIENCE: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 10;
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;

/// The program code the account site's session is made for.
pub const SITE_PROGRAM: &str = "App";

/// One licence to play one game in one region. A Battle.net account can hold
/// several for World of Warcraft, each with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameAccount {
    /// `WoW`, `Fen`, `WTCG`.
    pub program: String,
    /// `WoW1`. Empty for games that allow only one.
    pub name: String,
    /// As the site labels it: `US`, `EU`, `PTR`.
    pub region: String,
    pub game: String,
    pub status: String,
}

impl GameAccount {
    pub fn is_wow(&self) -> bool {
        self.program == "WoW"
    }

    /// Which World of Warcraft account this is, if it is one.
    pub fn wow_account(&self) -> Option<WowAccount> {
        self.is_wow().then(|| WowAccount { name: self.name.clone(), region: self.region.clone() })
    }

    /// `WoW1 (EU)`: the name alone repeats across regions.
    pub fn label(&self) -> String {
        match self.name.is_empty() {
            true => self.region.clone(),
            false => format!("{} ({})", self.name, self.region),
        }
    }
}

/// Every game account of whoever `token` signs in. The token must be one made
/// for [`SITE_PROGRAM`]; it is spent.
pub async fn game_accounts(token: &Token) -> Result<Vec<GameAccount>> {
    let client = Client::builder()
        .user_agent(USER_AGENT)
        .cookie_store(true)
        .https_only(true)
        .timeout(PATIENCE)
        // The address before the first redirect holds the token.
        .referer(false)
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() > MAX_REDIRECTS {
                return attempt.error("too many redirects");
            }
            match is_blizzards(attempt.url()) {
                true => attempt.follow(),
                false => attempt.error("redirected away from Blizzard"),
            }
        }))
        .build()
        .map_err(site)?;

    client.get(sso_address(token)).send().await.and_then(reqwest::Response::error_for_status).map_err(site)?;

    let mut response = client.get(GAMES).header("Accept", "application/json").send().await.map_err(site)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err(Error::SiteAnswer("the account site did not accept the sign-in"));
        }
        _ => return Err(response.error_for_status().map_or_else(site, |_| Error::SiteAnswer("unexpected status"))),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(site)? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(Error::SiteAnswer("the answer is far too large"));
        }
        body.extend_from_slice(&chunk);
    }
    parse(&body)
}

/// Https on battle.net or blizzard.com, on the usual port.
pub(crate) fn is_blizzards(url: &Url) -> bool {
    let ours = |host: &str| {
        ["battle.net", "blizzard.com"]
            .iter()
            .any(|site| host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
    };
    url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && url.host_str().is_some_and(ours)
}

/// Holds the token: never logged, and errors about it carry no address.
fn sso_address(token: &Token) -> Url {
    Url::parse_with_params(SSO, [("token", token.secret()), ("ref", ACCOUNT_LOGIN)]).expect("a constant base")
}

fn site(error: reqwest::Error) -> Error {
    Error::Site(error.without_url())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    game_accounts: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    title_id: Option<u32>,
    localized_game_name: Option<String>,
    game_account_name: Option<String>,
    game_account_region: Option<String>,
    game_account_status: Option<String>,
}

fn parse(body: &[u8]) -> Result<Vec<GameAccount>> {
    // serde's own message can quote the answer, which is personal.
    let answer: Answer =
        serde_json::from_slice(body).map_err(|_| Error::SiteAnswer("no readable list of game accounts"))?;
    let accounts = answer.game_accounts.into_iter().filter_map(|entry| {
        Some(GameAccount {
            program: program_code(entry.title_id?)?,
            name: entry.game_account_name.unwrap_or_default(),
            region: entry.game_account_region.unwrap_or_default(),
            game: entry.localized_game_name.unwrap_or_default(),
            status: entry.game_account_status.unwrap_or_default(),
        })
    });
    Ok(accounts.collect())
}

/// `5730135` is `WoW`: the code's bytes, as a number.
fn program_code(title_id: u32) -> Option<String> {
    let bytes: Vec<u8> = title_id.to_be_bytes().into_iter().skip_while(|&b| b == 0).collect();
    let plain = !bytes.is_empty() && bytes.iter().all(u8::is_ascii_alphanumeric);
    plain.then(|| bytes.into_iter().map(char::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shape openbnet reads from the live site; no answer of our own yet.
    const ANSWER: &str = r#"{"gameAccounts":[
        {"titleId":5730135,"localizedGameName":"World of Warcraft®","gameAccountName":"WoW1","gameAccountRegion":"EU","gameAccountStatus":"Good"},
        {"titleId":5730135,"localizedGameName":"World of Warcraft®","gameAccountName":"WoW2","gameAccountRegion":"EU","gameAccountStatus":"Trial"},
        {"titleId":4613486,"localizedGameName":"Diablo® IV","gameAccountRegion":"GLOBAL"},
        {"titleId":1}
    ]}"#;

    #[test]
    fn every_wow_account_is_listed_by_its_own_name() {
        let accounts = parse(ANSWER.as_bytes()).unwrap();
        let wow: Vec<String> = accounts.iter().filter(|a| a.is_wow()).map(GameAccount::label).collect();
        assert_eq!(wow, ["WoW1 (EU)", "WoW2 (EU)"]);
        assert_eq!(accounts.len(), 3);
        assert_eq!((accounts[2].program.as_str(), accounts[2].label().as_str()), ("Fen", "GLOBAL"));
    }

    #[test]
    fn a_changed_answer_is_an_error_not_an_empty_account() {
        assert!(matches!(parse(br#"{"accounts":[]}"#), Err(Error::SiteAnswer(_))));
        assert!(matches!(parse(b"<html>"), Err(Error::SiteAnswer(_))));
    }

    #[test]
    fn only_blizzards_https_hosts_count() {
        for good in ["https://account.battle.net/x", "https://battle.net/", "https://oauth.battle.net", "https://shop.blizzard.com/"] {
            assert!(is_blizzards(&good.parse().unwrap()), "{good}");
        }
        for bad in [
            "http://account.battle.net/",
            "https://evilbattle.net/",
            "https://battle.net.example/",
            "https://account.battle.net:8443/",
            "https://battle.net@example.com/",
        ] {
            assert!(!is_blizzards(&bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn the_token_reaches_the_site_escaped_with_the_page_to_go_to() {
        let address = sso_address(&Token::parse("US-0123456789abcdef").unwrap());
        assert!(is_blizzards(&address));
        assert!(address.query().unwrap().ends_with("&ref=https%3A%2F%2Faccount.battle.net%2Foauth2%2Fauthorization%2Faccount-settings"));
    }
}

//! Lightforge's own Battle.net sign-in.

use lightforge_bnet::launch::{self, Handoff};
use lightforge_bnet::site::GameAccount;
use lightforge_bnet::{connect, keyring, Method, RISK};
use lightforge_core::launch::DirectLaunch;

use crate::*;

pub(crate) async fn sign_in(window: bool, accept_risk: bool) -> Result<()> {
    if !accept_risk {
        anyhow::bail!("{RISK}\n\nThe official Battle.net client keeps working without this. To go ahead anyway, run this again with --accept-risk");
    }
    println!("Sign in on Blizzard's page in the browser. Lightforge does not see your password.");
    let method = match window {
        true => Method::Window,
        false => Method::DefaultBrowser,
    };
    lightforge_bnet::sign_in(method).await.context("signing in to Battle.net")?;
    println!("signed in, and kept in the keyring");
    Ok(())
}

pub(crate) async fn games() -> Result<()> {
    let (server, accounts) = connect().await?;
    server.close().await;
    for account in &accounts {
        println!("{:<8} {:<14} {:<10} {}", account.program, account.label(), account.status, account.game);
    }
    if accounts.is_empty() {
        println!("no games on this account");
    }
    Ok(())
}

pub(crate) fn sign_out() -> Result<()> {
    match keyring::delete()? {
        true => println!("signed out: the sign-in is gone from the keyring"),
        false => println!("not signed in"),
    }
    Ok(())
}

/// Make `launch` start signed in, on the account `wanted` names.
pub(crate) async fn hand_over(
    launch: &mut DirectLaunch,
    layout: &Layout,
    code: &ProductCode,
    wanted: Option<&str>,
) -> Result<Handoff> {
    let helper = launch::helper()?;
    let (mut server, accounts) = connect().await?;
    let account = choose(&accounts, wanted)?;
    let token = server.game_token(&account.program).await?;
    server.close().await;
    println!("signed in       {}", account.label());
    Ok(launch::sign_in(launch, helper, layout, code, account, &token)?)
}

fn choose<'a>(accounts: &'a [GameAccount], wanted: Option<&str>) -> Result<&'a GameAccount> {
    let wow: Vec<&GameAccount> = accounts.iter().filter(|account| account.is_wow()).collect();
    let matching: Vec<&GameAccount> = wow
        .iter()
        .copied()
        .filter(|account| wanted.is_none_or(|name| account.name == name || account.label() == name))
        .collect();
    match matching.as_slice() {
        [account] => Ok(account),
        _ if wow.is_empty() => anyhow::bail!("this Battle.net account has no World of Warcraft account"),
        _ => {
            let labels: Vec<String> = wow.iter().map(|account| account.label()).collect();
            anyhow::bail!("choose a World of Warcraft account with --wow-account: {}", labels.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(name: &str, region: &str) -> GameAccount {
        GameAccount {
            program: "WoW".into(),
            name: name.into(),
            region: region.into(),
            game: String::new(),
            status: String::new(),
        }
    }

    #[test]
    fn a_single_account_needs_no_choice() {
        assert_eq!(choose(&[account("WoW1", "EU")], None).unwrap().name, "WoW1");
        assert!(choose(&[], None).is_err());
    }

    #[test]
    fn several_accounts_are_never_guessed_between() {
        let accounts = [account("WoW1", "EU"), account("WoW2", "EU"), account("WoW1", "US")];
        assert!(choose(&accounts, None).unwrap_err().to_string().contains("WoW1 (EU), WoW2 (EU), WoW1 (US)"));
        assert!(choose(&accounts, Some("WoW1")).is_err());
        assert_eq!(choose(&accounts, Some("WoW2")).unwrap().region, "EU");
        assert_eq!(choose(&accounts, Some("WoW1 (US)")).unwrap().region, "US");
    }
}

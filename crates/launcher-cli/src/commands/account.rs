//! Lightforge's own Battle.net sign-in.

use lightforge_bnet::launch::{self, Handoff};
use lightforge_bnet::site::GameAccount;
use lightforge_bnet::{connect, game_accounts, keyring, wow_token, Method, RISK};
use lightforge_core::launch::DirectLaunch;
use lightforge_core::product::{self, WowAccount};

use crate::*;

pub(crate) async fn sign_in(window: bool, accept_risk: bool) -> Result<()> {
    if !accept_risk {
        anyhow::bail!("Use this at your own risk. {RISK}\n\nTo go ahead, run this again with --accept-risk");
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
    let mut server = connect().await?;
    let accounts = game_accounts(&mut server).await?;
    server.close().await;
    for account in &accounts {
        println!("{:<8} {:<14} {:<10} {}", account.program, account.label(), account.status, account.game);
    }
    if accounts.is_empty() {
        println!("no games on this account");
    }
    Ok(())
}

pub(crate) async fn token(code: &ProductCode) -> Result<()> {
    let program = product::program(code).with_context(|| format!("no program code known for {code}"))?;
    let mut server = connect().await?;
    let token = server.game_token(program).await;
    server.close().await;
    token.with_context(|| format!("asking for a sign-in to {program}"))?;
    println!("{program}: a sign-in was given");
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
    dirs: &AppDirs,
    code: &ProductCode,
    wanted: Option<&str>,
) -> Result<Handoff> {
    let helper = launch::helper(dirs.data_dir())?;
    let mut server = connect().await?;
    let account = choose(&game_accounts(&mut server).await?, wanted)?;
    let token = wow_token(&mut server).await?;
    server.close().await;
    println!("signed in       {account}");
    Ok(launch::sign_in(launch, helper, layout, code, &account, &token)?)
}

/// [`hand_over`] for a game of its own, which has one account per person.
pub(crate) async fn hand_over_other(launch: &mut DirectLaunch, layout: &Layout, config: &Config, dirs: &AppDirs, code: &ProductCode) -> Result<Handoff> {
    let program = product::program(code).with_context(|| format!("no program code known for {code}"))?;
    let helper = launch::helper(dirs.data_dir())?;
    let mut server = connect().await?;
    let account = game_accounts(&mut server)
        .await?
        .into_iter()
        .find(|account| account.program == program)
        .with_context(|| format!("this Battle.net account does not have {code}"))?;
    let token = server.game_token(program).await?;
    server.close().await;
    println!("signed in       {} ({})", account.program, account.label());
    Ok(launch::sign_in_other(launch, helper, layout, code, &account, config.locale_for(code), &token)?)
}

fn choose(accounts: &[GameAccount], wanted: Option<&str>) -> Result<WowAccount> {
    let wow: Vec<WowAccount> = accounts.iter().filter_map(GameAccount::wow_account).collect();
    let matching: Vec<&WowAccount> = wow
        .iter()
        .filter(|account| wanted.is_none_or(|name| account.name == name || account.to_string() == name))
        .collect();
    match matching.as_slice() {
        [account] => Ok((*account).clone()),
        _ if wow.is_empty() => anyhow::bail!("this Battle.net account has no World of Warcraft account"),
        _ => {
            let labels: Vec<String> = wow.iter().map(ToString::to_string).collect();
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

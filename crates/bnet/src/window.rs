//! Signing in through a Chromium window with a throw-away profile, for when
//! the user's own browser does not find its way back. Without the window, for
//! a page that needs nobody.
//!
//! Driven over `--remote-debugging-pipe`: a debugging port would let every
//! local program into a browser that is signed in.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use reqwest::Url;
use serde::Deserialize;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::timeout;

use crate::{site, Error, Result, Token};

const PROGRAMS: [&str; 6] =
    ["google-chrome-stable", "google-chrome", "chromium", "chromium-browser", "brave", "vivaldi-stable"];

const POLL: Duration = Duration::from_millis(300);
const CLOSING: Duration = Duration::from_secs(5);
/// The whole list of open pages, which is all that is ever asked for.
const LIST_PAGES: &[u8] = b"{\"id\":1,\"method\":\"Target.getTargets\"}\0";

/// The browser talks on descriptors 3 and 4; the shell moves our pipes there,
/// which in Rust would take an unsafe hook between fork and exec.
const ON_DEBUG_PIPE: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null 2>&1"#;

/// Long enough for a page that finishes on its own: the official client's
/// takes 2 s (its log, 2026-11-07).
const UNATTENDED: Duration = Duration::from_secs(10);

/// The token `page` ends with when nobody touches it. Shows nothing.
pub(crate) async fn token_unattended(page: Url) -> Result<Token> {
    run(page, "--headless=new", UNATTENDED).await
}

pub(crate) async fn token_from(page: Url) -> Result<Token> {
    run(page, "--new-window", Duration::MAX).await
}

/// `patience` is for the page: the browser gets to close and leave its folder
/// either way.
async fn run(page: Url, shown: &str, patience: Duration) -> Result<Token> {
    let program = find().ok_or(Error::NoChromium)?;
    // Private to the user, and gone with the session it holds.
    let profile = tempfile::Builder::new().prefix("lightforge-sign-in-").tempdir().map_err(Error::Window)?;
    let mut browser = start(&program, profile.path(), &page, shown).map_err(Error::Window)?;
    let token = match (browser.stdin.take(), browser.stdout.take()) {
        (Some(commands), Some(answers)) => {
            let watched = timeout(patience, watch(commands, BufReader::new(answers))).await;
            watched.unwrap_or(Err(Error::SignInTimeout))
        }
        _ => Err(Error::Window(io::ErrorKind::BrokenPipe.into())),
    };
    // The pipe is closed by now, which tells it to go.
    if timeout(CLOSING, browser.wait()).await.is_err() {
        let _ = browser.kill().await;
    }
    token
}

fn find() -> Option<PathBuf> {
    PROGRAMS.iter().find_map(|name| lightforge_core::tweaks::on_path(name))
}

fn start(program: &Path, profile: &Path, page: &Url, shown: &str) -> io::Result<Child> {
    let mut user_data = std::ffi::OsString::from("--user-data-dir=");
    user_data.push(profile);
    Command::new("sh")
        .args(["-c", ON_DEBUG_PIPE])
        .arg(program)
        .arg(user_data)
        .args(["--remote-debugging-pipe", "--no-first-run", "--no-default-browser-check", "--disable-sync"])
        // Or it asks the keyring for a key to a profile that is deleted.
        .args(["--password-store=basic", shown])
        .arg(page.as_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
}

/// Ask where the window's pages are until one holds the token.
async fn watch(mut commands: impl AsyncWrite + Unpin, mut answers: impl AsyncBufRead + Unpin) -> Result<Token> {
    loop {
        commands.write_all(LIST_PAGES).await.map_err(closed)?;
        let mut frame = Vec::new();
        if answers.read_until(0, &mut frame).await.map_err(closed)? == 0 {
            return Err(Error::WindowClosed);
        }
        frame.pop();
        if let Some(token) = token_in(&frame) {
            return Ok(token);
        }
        tokio::time::sleep(POLL).await;
    }
}

fn closed(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset => Error::WindowClosed,
        _ => Error::Window(error),
    }
}

#[derive(Deserialize)]
struct Answer {
    result: Pages,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pages {
    target_infos: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

/// Only an address the sign-in itself ends at counts, not whatever else the
/// user opens in the window.
fn token_in(answer: &[u8]) -> Option<Token> {
    let answer: Answer = serde_json::from_slice(answer).ok()?;
    answer
        .result
        .target_infos
        .iter()
        .filter(|page| page.kind == "page")
        .filter_map(|page| Url::parse(&page.url).ok())
        .filter(|url| site::is_blizzards(url) || url.host_str() == Some("localhost"))
        .find_map(|url| Token::in_address(&url))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "US-0123456789abcdef0123456789abcdef-1";

    fn answer(kind: &str, url: &str) -> String {
        format!(r#"{{"id":1,"result":{{"targetInfos":[{{"targetId":"A","type":"{kind}","url":"{url}"}}]}}}}"#)
    }

    #[test]
    fn a_token_counts_only_on_the_sign_ins_own_last_page() {
        let found = |kind, url: &str| token_in(answer(kind, &format!("{url}?ST={TOKEN}")).as_bytes()).is_some();
        assert!(found("page", "https://account.battle.net/"));
        assert!(found("page", "http://localhost:0/"));
        assert!(!found("page", "https://example.com/"));
        assert!(!found("service_worker", "https://account.battle.net/"));
    }

    #[tokio::test]
    async fn pages_are_asked_for_until_one_has_the_token() {
        let answers = format!(
            "{}\0{}\0",
            answer("page", "https://us.account.battle.net/login/en/"),
            answer("page", &format!("https://account.battle.net/?ST={TOKEN}")),
        );
        let token = watch(tokio::io::sink(), BufReader::new(answers.as_bytes())).await.unwrap();
        assert_eq!(token.secret(), TOKEN);
    }

    #[tokio::test]
    async fn a_closed_window_ends_the_wait() {
        let ended = watch(tokio::io::sink(), BufReader::new(&b""[..])).await;
        assert!(matches!(ended, Err(Error::WindowClosed)));
    }

    /// Blizzard's page ends at an address nothing listens on.
    #[tokio::test]
    #[ignore = "starts an installed Chrome or Chromium"]
    async fn a_page_that_finishes_alone_needs_no_window() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("check.html");
        let script = format!("<script>setTimeout(() => location = 'http://localhost:0/?ST={TOKEN}', 500)</script>");
        std::fs::write(&file, script).unwrap();
        let token = token_unattended(Url::from_file_path(&file).unwrap()).await.unwrap();
        assert_eq!(token.secret(), TOKEN);
    }

    #[tokio::test]
    #[ignore = "starts an installed Chrome or Chromium"]
    async fn a_real_browser_reports_its_page() {
        let program = find().expect("a Chromium on PATH");
        let profile = tempfile::tempdir().unwrap();
        let page = "about:blank".parse().unwrap();
        let mut browser = start(&program, profile.path(), &page, "--new-window").unwrap();
        browser.stdin.as_mut().unwrap().write_all(LIST_PAGES).await.unwrap();
        let mut frame = Vec::new();
        BufReader::new(browser.stdout.as_mut().unwrap()).read_until(0, &mut frame).await.unwrap();
        let answer: Answer = serde_json::from_slice(&frame[..frame.len() - 1]).unwrap();
        assert!(answer.result.target_infos.iter().any(|page| page.kind == "page"));
        browser.kill().await.unwrap();
    }
}

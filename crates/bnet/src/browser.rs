//! Signing in through the user's own browser, which hands the token to a
//! port on localhost.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use reqwest::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::{Error, Result, Token};

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const REQUEST_PATIENCE: Duration = Duration::from_secs(10);
/// How long the browser gets to follow the redirect off the token's address.
const GOODBYE: Duration = Duration::from_secs(3);

const DONE: &str = "You are signed in. You can close this tab and go back to Lightforge.";

pub(crate) async fn token_from(page: Url) -> Result<Token> {
    let callback = Callback::bind().await.map_err(Error::Callback)?;
    let address = callback.sign_in_address(page);
    let token = callback.token();
    tokio::pin!(token);
    // Both at once: outside KDE and GNOME `xdg-open` runs the browser itself,
    // and ends when that does.
    tokio::select! {
        token = &mut token => token,
        opened = open(&address) => {
            opened?;
            token.await
        }
    }
}

async fn open(address: &Url) -> Result<()> {
    let status = Command::new("xdg-open").arg(address.as_str()).status().await.map_err(Error::OpenBrowser)?;
    match status.success() {
        true => Ok(()),
        false => Err(Error::OpenBrowser(io::Error::other(format!("xdg-open ended with {status}")))),
    }
}

struct Callback {
    listeners: Vec<TcpListener>,
    /// Compared with the `Host` header: a web page that points its own name
    /// at 127.0.0.1 still sends that name.
    host: String,
    /// Unguessable, so no other page can hand us its own account's token.
    path: String,
}

impl Callback {
    async fn bind() -> io::Result<Self> {
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = v4.local_addr()?.port();
        let mut listeners = vec![v4];
        // Browsers differ in which `localhost` they try first.
        listeners.extend(TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await.ok());

        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(io::Error::other)?;
        Ok(Self {
            listeners,
            host: format!("localhost:{port}"),
            path: format!("/signed-in/{:032x}", u128::from_be_bytes(nonce)),
        })
    }

    fn address(&self) -> String {
        format!("http://{}{}", self.host, self.path)
    }

    fn sign_in_address(&self, mut page: Url) -> Url {
        page.query_pairs_mut().append_pair("ref", &self.address());
        page
    }

    /// Answer requests until one brings the token.
    async fn token(self) -> Result<Token> {
        let (tokens, mut arrived) = mpsc::channel(1);
        let (farewells, mut left) = mpsc::channel(1);
        let mut servers = JoinSet::new();
        for listener in self.listeners {
            let site = Site { host: self.host.clone(), path: self.path.clone(), tokens: tokens.clone(), farewells: farewells.clone() };
            servers.spawn(async move {
                // Side by side: browsers open spare connections and leave
                // them silent.
                let mut connections = JoinSet::new();
                while let Ok((stream, _)) = listener.accept().await {
                    let site = site.clone();
                    connections.spawn(async move { timeout(REQUEST_PATIENCE, site.serve(stream)).await });
                    while connections.try_join_next().is_some() {}
                }
            });
        }
        drop((tokens, farewells));
        let token = arrived.recv().await.ok_or_else(|| Error::Callback(io::ErrorKind::ConnectionAborted.into()))?;
        let _ = timeout(GOODBYE, left.recv()).await;
        Ok(token)
    }
}

#[derive(Clone)]
struct Site {
    host: String,
    path: String,
    tokens: mpsc::Sender<Token>,
    farewells: mpsc::Sender<()>,
}

#[derive(Debug)]
enum Reply {
    /// The token's address would stay in the browser's history as a page; as
    /// a redirect it does not.
    MoveOn(Token),
    Done,
    NoToken,
    NotFound,
}

impl Site {
    async fn serve(&self, mut stream: TcpStream) -> io::Result<()> {
        let Some(head) = read_head(&mut stream).await? else {
            return Ok(());
        };
        let reply = self.reply(&head);
        stream.write_all(self.response(&reply).as_bytes()).await?;
        stream.shutdown().await?;
        // Full means a second token or farewell, which nobody waits for.
        match reply {
            Reply::MoveOn(token) => drop(self.tokens.try_send(token)),
            Reply::Done => drop(self.farewells.try_send(())),
            Reply::NoToken => tracing::warn!("the browser came back without a sign-in token"),
            Reply::NotFound => {}
        }
        Ok(())
    }

    fn reply(&self, head: &str) -> Reply {
        let mut lines = head.split("\r\n");
        let target = lines.next().and_then(|line| line.strip_prefix("GET ")).and_then(|line| line.split(' ').next());
        let host = lines
            .filter_map(|line| line.split_once(':'))
            .find_map(|(name, value)| name.eq_ignore_ascii_case("host").then_some(value.trim()));
        let address = target.and_then(|target| Url::parse(&format!("http://{}{target}", self.host)).ok());
        let Some(address) = address.filter(|_| host == Some(self.host.as_str())) else {
            return Reply::NotFound;
        };
        match address.path().strip_prefix(&self.path) {
            Some("/done") => Reply::Done,
            Some("") => Token::in_address(&address).map_or(Reply::NoToken, Reply::MoveOn),
            _ => Reply::NotFound,
        }
    }

    fn response(&self, reply: &Reply) -> String {
        let (status, location, text) = match reply {
            Reply::MoveOn(_) => ("303 See Other", format!("Location: {}/done\r\n", self.path), ""),
            Reply::Done => ("200 OK", String::new(), DONE),
            Reply::NoToken => ("400 Bad Request", String::new(), "Battle.net sent no sign-in. Go back to Lightforge and try again."),
            Reply::NotFound => ("404 Not Found", String::new(), "Not found."),
        };
        format!(
            "HTTP/1.1 {status}\r\n{location}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\r\n{text}",
            text.len()
        )
    }
}

/// The request line and headers. `None` if the browser sent nothing usable.
async fn read_head(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut head = Vec::new();
    let mut chunk = [0; 2048];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).await?;
        if read == 0 || head.len() + read > MAX_REQUEST_BYTES {
            return Ok(None);
        }
        head.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8(head).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "US-0123456789abcdef0123456789abcdef-1";

    async fn get(host: &str, target: &str, claimed_host: &str) -> String {
        let port = host.rsplit(':').next().unwrap();
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).await.unwrap();
        stream.write_all(format!("GET {target} HTTP/1.1\r\nHost: {claimed_host}\r\n\r\n").as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }

    #[tokio::test]
    async fn the_browser_brings_the_token_and_is_moved_off_its_address() {
        let callback = Callback::bind().await.unwrap();
        let (host, path) = (callback.host.clone(), callback.path.clone());
        // A browser's spare connection, which must not hold the others up.
        let _silent = TcpStream::connect(callback.listeners[0].local_addr().unwrap()).await.unwrap();
        let waiting = tokio::spawn(callback.token());

        let moved = get(&host, &format!("{path}?ST={TOKEN}"), &host).await;
        assert!(moved.starts_with("HTTP/1.1 303") && !moved.contains(TOKEN), "{moved}");
        assert!(moved.contains(&format!("Location: {path}/done\r\n")), "{moved}");
        assert!(get(&host, &format!("{path}/done"), &host).await.contains(DONE));
        assert_eq!(waiting.await.unwrap().unwrap().secret(), TOKEN);
    }

    #[tokio::test]
    async fn a_token_from_anywhere_else_is_not_taken() {
        let callback = Callback::bind().await.unwrap();
        let (host, path) = (callback.host.clone(), callback.path.clone());
        let waiting = tokio::spawn(callback.token());

        for (target, claimed) in [
            (format!("/?ST={TOKEN}"), host.as_str()),
            (format!("/signed-in/00?ST={TOKEN}"), host.as_str()),
            (format!("{path}?ST={TOKEN}"), "rebound.example"),
        ] {
            assert!(get(&host, &target, claimed).await.starts_with("HTTP/1.1 404"), "{target} as {claimed}");
        }
        assert!(get(&host, &path, &host).await.starts_with("HTTP/1.1 400"));
        assert!(!waiting.is_finished());
        waiting.abort();
    }

    #[tokio::test]
    async fn the_page_is_told_where_to_return_to() {
        let callback = Callback::bind().await.unwrap();
        let page = callback.sign_in_address("https://us.account.battle.net/login/en/?app=app".parse().unwrap());
        let pairs: Vec<(String, String)> = page.query_pairs().into_owned().collect();
        assert_eq!(pairs, [("app".to_owned(), "app".to_owned()), ("ref".to_owned(), callback.address())]);
    }
}

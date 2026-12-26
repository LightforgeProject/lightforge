//! Blizzard's login server: protocol buffers over a WebSocket, the connection
//! the official client keeps open and games sign in through.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{crypto, ClientConfig, RootCertStore};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message as Packet;
use tokio_tungstenite::WebSocketStream;

use crate::wire::{Fields, Message};
use crate::{Error, Result, Token};

const HOST: &str = "us.actual.battle.net";
const PORT: u16 = 1119;
const SUBPROTOCOL: &str = "v1.rpc.battle.net";

/// For connecting, and for each answer.
const PATIENCE: Duration = Duration::from_secs(15);
/// Far more than any answer read here.
const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// The official client's program code. The server has no entry for others;
/// the version beside it says who is really asking.
pub(crate) const CLIENT_PROGRAM: &str = "App";
const PLATFORM: &str = "Wn64";
const VERSION: &str = concat!("lightforge ", env!("CARGO_PKG_VERSION"));

/// In the service field of an answer.
const ANSWER: u64 = 0xfe;

/// One method of a service. On the wire a service is the FNV-1a hash of its
/// name.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Method {
    service: u32,
    id: u32,
}

const fn method(service: &str, id: u32) -> Method {
    let name = service.as_bytes();
    let mut hash: u32 = 0x811c_9dc5;
    let mut i = 0;
    while i < name.len() {
        hash = (hash ^ name[i] as u32).wrapping_mul(0x0100_0193);
        i += 1;
    }
    Method { service: hash, id }
}

const CONNECT: Method = method("bnet.protocol.connection.ConnectionService", 1);
const ECHO: Method = method("bnet.protocol.connection.ConnectionService", 3);
const FORCE_DISCONNECT: Method = method("bnet.protocol.connection.ConnectionService", 4);
const LOGON: Method = method("bnet.protocol.authentication.AuthenticationServer", 1);
const VERIFY_WEB_CREDENTIALS: Method = method("bnet.protocol.authentication.AuthenticationServer", 7);
const GENERATE_WEB_CREDENTIALS: Method = method("bnet.protocol.authentication.AuthenticationServer", 8);
/// The same for newer games: Warcraft II: Remastered is refused by the one
/// above. Number, request and answer from openbnet's `bgs.rs`.
const GENERATE_AUTH_TOKEN: Method = method("bnet.protocol.authentication.v2.client.AuthenticationService", 3);
const LOGON_COMPLETE: Method = method("bnet.protocol.authentication.AuthenticationClient", 5);
const EXTERNAL_CHALLENGE: Method = method("bnet.protocol.challenge.ChallengeNotify", 3);

/// What the server says to a login token.
#[derive(Debug)]
pub(crate) enum Verdict {
    SignedIn,
    /// It wants a new one from the sign-in page.
    Refused,
    /// It wants this page of the sign-in site seen first. The page ends with
    /// a new token.
    Checkpoint(reqwest::Url),
}

struct Incoming {
    kind: Kind,
    token: u64,
    body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Answer { status: u64 },
    Call(Method),
}

/// A connection, signed in once [`LoginServer::sign_in`] says so. The server
/// allows one per account and program: opening it ends the official client's.
pub struct LoginServer<S = TlsStream<TcpStream>> {
    socket: WebSocketStream<S>,
    next_token: u32,
    /// Calls that came while something else was awaited: the challenge may
    /// overtake the answer it follows.
    unread: VecDeque<Incoming>,
    /// Two at once would end each other's connection.
    _turn: Option<MutexGuard<'static, ()>>,
}

impl LoginServer {
    /// Waits for an earlier connection of this program to be done.
    pub(crate) async fn connect() -> Result<Self> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());
        let turn = ONE_AT_A_TIME.lock().await;
        let name = ServerName::try_from(HOST).expect("a constant host name");
        let stream = timeout(PATIENCE, async {
            let tcp = TcpStream::connect((HOST, PORT)).await?;
            tls().connect(name, tcp).await
        })
        .await
        .map_err(|_| Error::ServerSilent)?
        .map_err(Error::Connect)?;
        Ok(Self { _turn: Some(turn), ..Self::greet(stream).await? })
    }
}

fn tls() -> TlsConnector {
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let config = ClientConfig::builder_with_provider(Arc::new(crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

impl<S: AsyncRead + AsyncWrite + Unpin> LoginServer<S> {
    /// Up to the point where the server asks for a login.
    async fn greet(stream: S) -> Result<Self> {
        let mut request = format!("wss://{HOST}:{PORT}/").into_client_request()?;
        request.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(SUBPROTOCOL));
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        let (socket, _) =
            timeout(PATIENCE, tokio_tungstenite::client_async_with_config(request, stream, Some(limits)))
                .await
                .map_err(|_| Error::ServerSilent)??;
        let mut server = Self { socket, next_token: 0, unread: VecDeque::new(), _turn: None };

        // Field 3: calls carry no binding of their own.
        server.call("the connection", CONNECT, Message::new().number(3, 1)).await?;
        let logon = Message::new()
            .bytes(1, CLIENT_PROGRAM.as_bytes())
            .bytes(2, PLATFORM.as_bytes())
            .bytes(3, b"enUS")
            .bytes(5, VERSION.as_bytes())
            .number(6, 1)
            .number(7, 0)
            // The sign-in happens on a web page.
            .number(10, 1)
            .bytes(14, VERSION.as_bytes());
        server.call("the logon", LOGON, logon).await?;
        server.called(&[EXTERNAL_CHALLENGE]).await?;
        Ok(server)
    }

    pub(crate) async fn sign_in(&mut self, login: &Token) -> Result<Verdict> {
        let verify = Message::new().bytes(1, login.secret().as_bytes());
        self.call("the sign-in", VERIFY_WEB_CREDENTIALS, verify).await?;
        let (called, body) = self.called(&[LOGON_COMPLETE, EXTERNAL_CHALLENGE]).await?;
        let fields = Fields::parse(&body).ok_or(Error::Protocol("unreadable sign-in result"))?;
        if called == EXTERNAL_CHALLENGE {
            // The plain sign-in page means "start over"; any other is a step
            // in between, such as new terms to accept.
            let page = fields.text(3).and_then(|page| page.parse().ok()).filter(crate::site::is_blizzards);
            return Ok(match page {
                Some(page) if page.path().contains("/login/challenge/") => Verdict::Checkpoint(page),
                _ => Verdict::Refused,
            });
        }
        match fields.number(1).unwrap_or(0) {
            0 => Ok(Verdict::SignedIn),
            code => Err(Error::Refused { what: "the sign-in", code }),
        }
    }

    /// A token that signs `program` in once.
    pub async fn game_token(&mut self, program: &str) -> Result<Token> {
        const WHAT: &str = "a token for the game";
        let number = program_number(program);
        let answer = match self.call(WHAT, GENERATE_WEB_CREDENTIALS, Message::new().fixed32(1, number)).await {
            Err(Error::Refused { code, .. }) => {
                tracing::info!("no token for {program} the usual way (code {code}), asking as for a newer game");
                self.call(WHAT, GENERATE_AUTH_TOKEN, Message::new().number(1, number.into())).await?
            }
            answer => answer?,
        };
        Fields::parse(&answer)
            .and_then(|fields| fields.text(1).and_then(Token::parse))
            .ok_or(Error::Protocol("no usable token for the game"))
    }

    /// Say goodbye, so the account's session does not linger until it times out.
    pub async fn close(mut self) {
        let _ = timeout(Duration::from_secs(2), self.socket.close(None)).await;
    }

    async fn call(&mut self, what: &'static str, method: Method, body: Message) -> Result<Vec<u8>> {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);
        let header = Message::new().number(1, 0).number(2, method.id.into()).number(3, token.into());
        self.send(header, Some(method.service), &body.finish()).await?;
        let answer = self
            .wait(|message| matches!(message.kind, Kind::Answer { .. }) && message.token == u64::from(token))
            .await?;
        match answer.kind {
            Kind::Answer { status } if status != 0 => Err(Error::Refused { what, code: status }),
            _ => Ok(answer.body),
        }
    }

    /// The server calling one of `wanted`.
    async fn called(&mut self, wanted: &[Method]) -> Result<(Method, Vec<u8>)> {
        let message = self.wait(|message| matches!(message.kind, Kind::Call(m) if wanted.contains(&m))).await?;
        match message.kind {
            Kind::Call(method) => Ok((method, message.body)),
            Kind::Answer { .. } => Err(Error::Protocol("an answer in place of a call")),
        }
    }

    async fn wait(&mut self, wanted: impl Fn(&Incoming) -> bool) -> Result<Incoming> {
        let waiting = self.unread.iter().position(&wanted);
        if let Some(message) = waiting.and_then(|at| self.unread.remove(at)) {
            return Ok(message);
        }
        timeout(PATIENCE, async {
            loop {
                let message = self.read().await?;
                if wanted(&message) {
                    return Ok(message);
                }
                self.unread.push_back(message);
            }
        })
        .await
        .map_err(|_| Error::ServerSilent)?
    }

    /// The next message, after dealing with what every connection has to.
    async fn read(&mut self) -> Result<Incoming> {
        loop {
            let packet = match self.socket.next().await {
                Some(Ok(Packet::Binary(packet))) => packet,
                Some(Ok(Packet::Close(_))) | None => return Err(Error::Disconnected(0)),
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(e.into()),
            };
            let message = unpack(&packet).ok_or(Error::Protocol("unreadable message"))?;
            match message.kind {
                Kind::Call(ECHO) => {
                    let echo = echo(&message.body).ok_or(Error::Protocol("unreadable echo"))?;
                    let header = Message::new().number(1, ANSWER).number(3, message.token);
                    self.send(header, None, &echo.finish()).await?;
                }
                Kind::Call(FORCE_DISCONNECT) => {
                    let code = Fields::parse(&message.body).and_then(|fields| fields.number(1)).unwrap_or(0);
                    return Err(Error::Disconnected(code));
                }
                _ => return Ok(message),
            }
        }
    }

    /// The header's length, the header, the body.
    async fn send(&mut self, header: Message, service: Option<u32>, body: &[u8]) -> Result<()> {
        let header = header.number(5, body.len() as u64);
        let header = match service {
            Some(service) => header.fixed32(11, service),
            None => header,
        }
        .finish();
        let length = u16::try_from(header.len()).map_err(|_| Error::Protocol("oversized header"))?;
        let packet = [&length.to_be_bytes(), header.as_slice(), body].concat();
        timeout(PATIENCE, self.socket.send(Packet::binary(packet))).await.map_err(|_| Error::ServerSilent)??;
        Ok(())
    }
}

fn unpack(packet: &[u8]) -> Option<Incoming> {
    let (length, rest) = packet.split_first_chunk::<2>()?;
    let (header, body) = rest.split_at_checked(u16::from_be_bytes(*length).into())?;
    let header = Fields::parse(header)?;
    let kind = match header.number(1) {
        Some(ANSWER) => Kind::Answer { status: header.number(6).unwrap_or(0) },
        _ => Kind::Call(Method {
            service: u32::try_from(header.number(11)?).ok()?,
            id: u32::try_from(header.number(2)?).ok()?,
        }),
    };
    Some(Incoming { kind, token: header.number(3).unwrap_or(0), body: body.to_vec() })
}

/// The time and payload the server sent, back. Without an answer it hangs up.
fn echo(request: &[u8]) -> Option<Message> {
    let request = Fields::parse(request)?;
    let mut answer = Message::new();
    if let Some(time) = request.number(1) {
        answer = answer.fixed64(1, time);
    }
    if let Some(payload) = request.bytes(3) {
        answer = answer.bytes(2, payload);
    }
    Some(answer)
}

/// `WoW` as the number the protocol writes it as.
fn program_number(program: &str) -> u32 {
    program.bytes().fold(0, |number, byte| number << 8 | u32::from(byte))
}

#[cfg(test)]
mod tests;

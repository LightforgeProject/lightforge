use tokio::io::DuplexStream;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use super::*;

const LOGIN: &str = "US-0123456789abcdef0123456789abcdef-1";
const GAME: &str = "US-fedcba9876543210fedcba9876543210-2";

/// The server's end, driven step by step by each test.
struct Fake(LoginServer<DuplexStream>);

impl Fake {
    async fn accept(stream: DuplexStream) -> Self {
        #[allow(clippy::result_large_err, reason = "tungstenite's own signature")]
        let subprotocol = |_: &Request, mut response: Response| {
            response.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(SUBPROTOCOL));
            Ok(response)
        };
        let socket = accept_hdr_async(stream, subprotocol).await.unwrap();
        Self(LoginServer { socket, next_token: 1000, unread: VecDeque::new(), _turn: None })
    }

    /// The client's next call, which has to be `method`.
    async fn expect(&mut self, method: Method) -> Incoming {
        let message = self.0.read().await.unwrap();
        assert_eq!(message.kind, Kind::Call(method));
        message
    }

    async fn answer(&mut self, to: &Incoming, status: u64, body: &[u8]) {
        let header = Message::new().number(1, ANSWER).number(3, to.token).number(6, status);
        self.0.send(header, None, body).await.unwrap();
    }

    async fn call(&mut self, method: Method, body: Message) {
        let header = Message::new().number(1, 0).number(2, method.id.into()).number(3, 7);
        self.0.send(header, Some(method.service), &body.finish()).await.unwrap();
    }

    async fn greet(&mut self) {
        let connect = self.expect(CONNECT).await;
        self.answer(&connect, 0, &[]).await;
        let logon = self.expect(LOGON).await;
        let fields = Fields::parse(&logon.body).unwrap();
        assert_eq!(fields.text(1), Some("App"));
        assert!(fields.text(5).unwrap().starts_with("lightforge "), "it says who is asking");
        // Ahead of the answer, which the real server is free to do.
        self.call(EXTERNAL_CHALLENGE, Message::new()).await;
        self.answer(&logon, 0, &[]).await;
    }

    async fn take_login(&mut self) {
        let verify = self.expect(VERIFY_WEB_CREDENTIALS).await;
        assert_eq!(Fields::parse(&verify.body).unwrap().text(1), Some(LOGIN));
        self.answer(&verify, 0, &[]).await;
    }
}

fn login() -> Token {
    Token::parse(LOGIN).unwrap()
}

/// A greeted client and its server.
async fn pair() -> (LoginServer<DuplexStream>, Fake) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (client, server) = tokio::join!(LoginServer::greet(ours), async {
        let mut server = Fake::accept(theirs).await;
        server.greet().await;
        server
    });
    (client.unwrap(), server)
}

#[test]
fn services_have_the_numbers_seen_on_the_wire() {
    assert_eq!(CONNECT.service, 0x6544_6991);
    assert_eq!(LOGON.service, 0x0dec_fc01);
    assert_eq!(LOGON_COMPLETE.service, 0x7124_0e35);
    assert_eq!(EXTERNAL_CHALLENGE.service, 0xbbda_171f);
    assert_eq!(GENERATE_AUTH_TOKEN.service, 0xc02f_8216);
    assert_eq!(program_number("WoW"), 5_730_135);
}

#[tokio::test]
async fn a_login_is_traded_for_a_game_token() {
    let (mut client, mut server) = pair().await;
    let (token, ()) = tokio::join!(
        async {
            assert!(matches!(client.sign_in(&login()).await.unwrap(), Verdict::SignedIn));
            client.game_token("WoW").await.unwrap()
        },
        async {
            server.take_login().await;
            server.call(LOGON_COMPLETE, Message::new().number(1, 0)).await;
            let request = server.expect(GENERATE_WEB_CREDENTIALS).await;
            assert_eq!(Fields::parse(&request.body).unwrap().number(1), Some(5_730_135));
            server.answer(&request, 0, &Message::new().bytes(1, GAME.as_bytes()).finish()).await;
        }
    );
    assert_eq!(token.secret(), GAME);
}

async fn verdict_after(challenge: &str) -> Verdict {
    let (mut client, mut server) = pair().await;
    let (verdict, ()) = tokio::join!(
        async { client.sign_in(&login()).await.unwrap() },
        async {
            server.take_login().await;
            server.call(EXTERNAL_CHALLENGE, Message::new().bytes(3, challenge.as_bytes())).await;
        }
    );
    verdict
}

#[tokio::test]
async fn the_sign_in_page_again_means_the_login_is_refused() {
    let verdict = verdict_after("https://us.account.battle.net/login/en/?externalChallenge=login&app=app").await;
    assert!(matches!(verdict, Verdict::Refused));
}

#[tokio::test]
async fn only_blizzards_own_pages_are_shown_as_a_checkpoint() {
    let page = "https://us.account.battle.net/login/challenge/legal?app=app";
    assert!(matches!(verdict_after(page).await, Verdict::Checkpoint(url) if url.as_str() == page));
    let elsewhere = "https://battle.net.example/login/challenge/legal";
    assert!(matches!(verdict_after(elsewhere).await, Verdict::Refused));
}

#[tokio::test]
async fn an_echo_is_answered_while_something_else_is_awaited() {
    let (mut client, mut server) = pair().await;
    let (refused, ()) = tokio::join!(
        async { client.game_token("WoW").await },
        async {
            let request = server.expect(GENERATE_WEB_CREDENTIALS).await;
            server.call(ECHO, Message::new().fixed64(1, 42).bytes(3, b"ping")).await;
            let echo = server.0.read().await.unwrap();
            assert_eq!(echo.kind, Kind::Answer { status: 0 });
            let fields = Fields::parse(&echo.body).unwrap();
            assert_eq!((fields.number(1), fields.bytes(2)), (Some(42), Some(b"ping".as_slice())));
            server.answer(&request, 28, &[]).await;
            let request = server.expect(GENERATE_AUTH_TOKEN).await;
            server.answer(&request, 3, &[]).await;
        }
    );
    assert!(matches!(refused, Err(Error::Refused { code: 3, .. })));
}

#[tokio::test]
async fn a_game_refused_the_usual_way_gets_its_token_the_newer_way() {
    let (mut client, mut server) = pair().await;
    let (token, ()) = tokio::join!(
        async { client.game_token("W1R").await.unwrap() },
        async {
            let request = server.expect(GENERATE_WEB_CREDENTIALS).await;
            server.answer(&request, 3, &[]).await;
            let request = server.expect(GENERATE_AUTH_TOKEN).await;
            assert_eq!(Fields::parse(&request.body).unwrap().number(1), Some(program_number("W1R").into()));
            server.answer(&request, 0, &Message::new().bytes(1, GAME.as_bytes()).finish()).await;
        }
    );
    assert_eq!(token.secret(), GAME);
}

#[tokio::test]
async fn a_disconnect_ends_the_wait_with_its_code() {
    let (mut client, mut server) = pair().await;
    let (ended, ()) = tokio::join!(
        async { client.game_token("WoW").await },
        async {
            server.expect(GENERATE_WEB_CREDENTIALS).await;
            server.call(FORCE_DISCONNECT, Message::new().number(1, 60)).await;
        }
    );
    assert!(matches!(ended, Err(Error::Disconnected(60))));
}

#[tokio::test(start_paused = true)]
async fn a_silent_server_is_given_up_on() {
    let (mut client, mut server) = pair().await;
    let (ended, _request) =
        tokio::join!(client.game_token("WoW"), server.expect(GENERATE_WEB_CREDENTIALS));
    assert!(matches!(ended, Err(Error::ServerSilent)));
}

pub type Result<T> = std::result::Result<T, Error>;

/// Messages reach the log and bug reports: none may hold a token, nor an
/// address with its query string.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not reach Blizzard's login server")]
    Connect(#[source] std::io::Error),
    #[error("the connection to Blizzard's login server failed")]
    Socket(#[source] Box<tokio_tungstenite::tungstenite::Error>),
    #[error("Blizzard's login server did not answer in time")]
    ServerSilent,
    #[error("Blizzard's login server closed the connection (code {0})")]
    Disconnected(u64),
    #[error("Blizzard's login server refused {what} (code {code})")]
    Refused { what: &'static str, code: u64 },
    #[error("unexpected answer from Blizzard's login server: {0}")]
    Protocol(&'static str),
    #[error("Battle.net no longer accepts the saved sign-in: sign in again")]
    SignInExpired,

    #[error("not signed in to Battle.net")]
    NotSignedIn,
    #[error("this Battle.net account does not have the game")]
    NotOwned,

    #[error("could not wait for the browser on localhost")]
    Callback(#[source] std::io::Error),
    #[error("could not open the browser")]
    OpenBrowser(#[source] std::io::Error),
    #[error("no Chrome or Chromium found for the sign-in window")]
    NoChromium,
    #[error("the sign-in window failed")]
    Window(#[source] std::io::Error),
    #[error("the sign-in window was closed before the sign-in finished")]
    WindowClosed,
    #[error("the sign-in was not finished in time")]
    SignInTimeout,

    #[error("no keyring is running: the sign-in is only ever kept in one (GNOME Keyring, KWallet, KeePassXC)")]
    NoKeyring,
    #[error("the keyring is locked")]
    KeyringLocked,
    #[error("the keyring failed")]
    Keyring(#[source] secret_service::Error),
    #[error("the sign-in in the keyring is unreadable: sign out and in again")]
    KeyringEntry,

    #[error("could not read the account's games")]
    Site(#[source] reqwest::Error),
    #[error("could not read the account's games: {0}")]
    SiteAnswer(&'static str),

    #[error("this Lightforge was built without lightforge-gamelogin.exe; INSTALL.md says how to add it")]
    NoHelper,
    #[error("could not write lightforge-gamelogin.exe")]
    Helper(#[source] std::io::Error),
    #[error("XDG_RUNTIME_DIR is not set: the game's token is only handed over in memory-backed storage")]
    NoRuntimeDir,
    #[error("could not write the sign-in request for the game")]
    Request(#[source] std::io::Error),
}

impl From<tokio_tungstenite::tungstenite::Error> for Error {
    fn from(error: tokio_tungstenite::tungstenite::Error) -> Self {
        Self::Socket(Box::new(error))
    }
}

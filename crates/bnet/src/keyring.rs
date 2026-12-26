//! The login token in the desktop's keyring, through the Secret Service.
//! There is no fallback to a file. Everything here blocks, and unlocking may
//! wait for the user.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use secret_service::blocking::SecretService;
use secret_service::{EncryptionType, Error as ServiceError};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::{Error, Result, Token};

const LABEL: &str = "Lightforge: Battle.net sign-in";

/// What is kept: the login the sign-in page gave, which works any number of
/// times until the server wants its page seen again, and one from the login
/// server itself, which works once and is newer.
#[derive(Clone, Debug)]
pub(crate) struct Saved {
    pub login: Token,
    pub spare: Option<Token>,
}

impl Saved {
    fn parse(secret: &str) -> Option<Self> {
        let mut lines = secret.lines();
        let login = Token::parse(lines.next()?)?;
        Some(Self { login, spare: lines.next().and_then(Token::parse) })
    }

    fn secret(&self) -> Zeroizing<String> {
        let spare = self.spare.as_ref().map_or("", Token::secret);
        // In one piece: growing would leave copies behind.
        let mut text = Zeroizing::new(String::with_capacity(self.login.secret().len() + 1 + spare.len()));
        text.push_str(self.login.secret());
        if !spare.is_empty() {
            text.push('\n');
            text.push_str(spare);
        }
        text
    }
}

/// Held while an entry is read and written back, or a sign-out in between
/// would be undone.
fn changing() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the item is found by. Keyrings keep these unencrypted.
fn attributes() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("xdg:schema", "pro.tuxcore.Lightforge.Login"),
        ("application", "lightforge"),
        ("kind", "battle.net-login"),
    ])
}

/// Whether there is a keyring to keep a sign-in in.
///
/// # Errors
/// [`Error::NoKeyring`] when no program provides one.
pub(crate) fn available() -> Result<()> {
    connect().map(|_| ())
}

/// Whether a sign-in is kept. Never asks to unlock the keyring.
pub fn is_saved() -> Result<bool> {
    let service = connect()?;
    let found = service.search_items(attributes()).map_err(failed)?;
    Ok(!found.locked.is_empty() || !found.unlocked.is_empty())
}

/// Unlocks the keyring for it only if `may_ask`: that can show a prompt.
pub(crate) fn load(may_ask: bool) -> Result<Option<Saved>> {
    let service = connect()?;
    let mut found = service.search_items(attributes()).map_err(failed)?;
    let item = match (found.unlocked.pop(), found.locked.pop()) {
        (Some(item), _) => item,
        (None, Some(_)) if !may_ask => return Err(Error::KeyringLocked),
        (None, Some(item)) => {
            item.unlock().map_err(failed)?;
            item
        }
        (None, None) => return Ok(None),
    };
    let secret = Zeroizing::new(item.get_secret().map_err(failed)?);
    let saved = std::str::from_utf8(&secret).ok().and_then(Saved::parse).ok_or(Error::KeyringEntry)?;
    Ok(Some(saved))
}

/// Replaces an earlier one.
fn save(saved: &Saved) -> Result<()> {
    let service = connect()?;
    let collection = match service.get_default_collection() {
        Ok(collection) => collection,
        // A fresh account: the service asks the user to set one up.
        Err(ServiceError::NoResult) => service.create_collection("Login", "default").map_err(failed)?,
        Err(e) => return Err(failed(e)),
    };
    if collection.is_locked().map_err(failed)? {
        collection.unlock().map_err(failed)?;
    }
    collection.create_item(LABEL, attributes(), saved.secret().as_bytes(), true, "text/plain").map_err(failed)?;
    Ok(())
}

/// Put `new` in the place of the entry whose login is `old`. `false` when
/// that one is gone: signed out, or in again, meanwhile.
pub(crate) fn replace(old: &Token, new: &Saved) -> Result<bool> {
    let _turn = changing();
    match load(false)? {
        Some(current) if current.login.secret() == old.secret() => save(new).map(|()| true),
        _ => Ok(false),
    }
}

/// Whether there was one to delete.
pub fn delete() -> Result<bool> {
    let _turn = changing();
    let service = connect()?;
    let found = service.search_items(attributes()).map_err(failed)?;
    for item in &found.locked {
        item.unlock().map_err(failed)?;
    }
    for item in found.locked.iter().chain(&found.unlocked) {
        item.delete().map_err(failed)?;
    }
    Ok(!found.locked.is_empty() || !found.unlocked.is_empty())
}

/// On a thread of its own, not tokio's blocking pool: dropping the runtime
/// waits for that pool, so an open unlock prompt would keep the app from
/// closing.
pub(crate) async fn on_thread<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (answer, answered) = oneshot::channel();
    std::thread::spawn(move || drop(answer.send(work())));
    answered.await.expect("the keyring thread panicked")
}

/// [`save`], undone if the caller stopped waiting: a sign-in cancelled at the
/// unlock prompt must not be kept once that is answered.
pub(crate) async fn save_unless_cancelled(login: Token) -> Result<()> {
    let (answer, answered) = oneshot::channel();
    std::thread::spawn(move || {
        let saved = {
            let _turn = changing();
            save(&Saved { login, spare: None })
        };
        if let Err(Ok(())) = answer.send(saved) {
            if let Err(e) = delete() {
                tracing::warn!("a cancelled sign-in is still in the keyring: {e}");
            }
        }
    });
    answered.await.expect("the keyring thread panicked")
}

fn connect() -> Result<SecretService<'static>> {
    // Encrypted between the two programs as well: anyone in the session can
    // watch the bus.
    SecretService::connect(EncryptionType::Dh).map_err(failed)
}

fn failed(error: ServiceError) -> Error {
    match error {
        ServiceError::Locked | ServiceError::Prompt => Error::KeyringLocked,
        ServiceError::Unavailable => Error::NoKeyring,
        error if nobody_provides(&error.to_string()) => Error::NoKeyring,
        error => Error::Keyring(error),
    }
}

/// The bus daemon's ways of saying that no program owns the name.
fn nobody_provides(message: &str) -> bool {
    ["ServiceUnknown", "NameHasNoOwner", "was not provided by any .service files"].iter().any(|s| message.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes to the keyring of whatever bus it runs on: give it one of its
    /// own with `dbus-run-session`, `gnome-keyring-daemon --unlock` and a
    /// scratch `XDG_DATA_HOME`.
    #[test]
    #[ignore = "replaces the sign-in in the session's keyring"]
    fn a_sign_in_is_kept_replaced_and_deleted() {
        assert!(load(true).unwrap().is_none());
        let [first, second] = ["US-0123456789abcdef-1", "US-0123456789abcdef-2"].map(|text| Token::parse(text).unwrap());
        let entry = |login: &Token, spare: Option<&Token>| Saved { login: login.clone(), spare: spare.cloned() };
        save(&entry(&first, None)).unwrap();
        assert!(is_saved().unwrap());
        assert!(replace(&first, &entry(&first, Some(&second))).unwrap());
        assert_eq!(load(false).unwrap().unwrap().spare.unwrap().secret(), second.secret());
        save(&entry(&second, None)).unwrap();
        assert!(!replace(&first, &entry(&first, None)).unwrap(), "signed in again meanwhile");
        assert_eq!(load(false).unwrap().unwrap().login.secret(), second.secret());

        assert!(delete().unwrap());
        assert!(!is_saved().unwrap());
        assert!(!replace(&second, &entry(&second, None)).unwrap(), "signed out meanwhile");
        assert!(load(true).unwrap().is_none());
        assert!(!delete().unwrap());
    }

    #[test]
    fn an_entry_from_before_there_were_spares_still_reads() {
        let old = Saved::parse("US-0123456789abcdef-1").unwrap();
        assert!(old.spare.is_none());
        let both = Saved { spare: Token::parse("US-0123456789abcdef-2"), ..old };
        let read = Saved::parse(&both.secret()).unwrap();
        assert_eq!(read.login.secret(), "US-0123456789abcdef-1");
        assert_eq!(read.spare.unwrap().secret(), "US-0123456789abcdef-2");
    }
}

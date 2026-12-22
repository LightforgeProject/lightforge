//! The login token in the desktop's keyring, through the Secret Service.
//! There is no fallback to a file. Everything here blocks, and unlocking may
//! wait for the user.

use std::collections::HashMap;

use secret_service::blocking::SecretService;
use secret_service::{EncryptionType, Error as ServiceError};
use zeroize::Zeroizing;

use crate::{Error, Result, Token};

const LABEL: &str = "Lightforge: Battle.net sign-in";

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
pub fn available() -> Result<()> {
    connect().map(|_| ())
}

pub fn load() -> Result<Option<Token>> {
    let service = connect()?;
    let mut found = service.search_items(attributes()).map_err(failed)?;
    let item = match (found.unlocked.pop(), found.locked.pop()) {
        (Some(item), _) => item,
        (None, Some(item)) => {
            item.unlock().map_err(failed)?;
            item
        }
        (None, None) => return Ok(None),
    };
    let secret = Zeroizing::new(item.get_secret().map_err(failed)?);
    let token = std::str::from_utf8(&secret).ok().and_then(Token::parse).ok_or(Error::KeyringEntry)?;
    Ok(Some(token))
}

/// Replaces an earlier one.
pub fn save(login: &Token) -> Result<()> {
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
    collection.create_item(LABEL, attributes(), login.secret().as_bytes(), true, "text/plain").map_err(failed)?;
    Ok(())
}

/// Whether there was one to delete.
pub fn delete() -> Result<bool> {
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
        assert!(load().unwrap().is_none());
        for text in ["US-0123456789abcdef-1", "US-0123456789abcdef-2"] {
            save(&Token::parse(text).unwrap()).unwrap();
            assert_eq!(load().unwrap().unwrap().secret(), text);
        }
        assert!(delete().unwrap());
        assert!(load().unwrap().is_none());
        assert!(!delete().unwrap());
    }
}

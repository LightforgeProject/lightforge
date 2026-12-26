//! What the launcher asks `lightforge-gamelogin.exe` to do, one JSON file.
//!
//! A game reads its sign-in from the registry, encrypted for the Windows user
//! by `CryptProtectData`. Both exist only inside the prefix, so a Windows
//! program has to write it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Far more than a request needs.
pub const MAX_REQUEST_BYTES: u64 = 64 * 1024;

/// No `Debug`: it holds the token.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The code the game looks its launch options up by, `WoW`.
    pub program: String,
    /// Signs the game in once, as whoever it was made for.
    pub token: String,
    /// Plain values beside the token, `REGION` or `GAME_ACCOUNT`.
    pub settings: BTreeMap<String, String>,
    /// The game, as a Windows path.
    pub exe: String,
    pub args: Vec<String>,
    /// `exe` only starts the game and ends, before the game has signed in.
    pub is_starter: bool,
}

impl Request {
    /// The error never quotes the input, which holds the token.
    pub fn parse(text: &str) -> Result<Self, String> {
        let request: Self =
            serde_json::from_str(text).map_err(|e| format!("unreadable request at column {}", e.column()))?;
        // It becomes one registry key's name; a separator would leave it.
        if request.program.is_empty() || !request.program.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("the request names no usable program code".to_owned());
        }
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(program: &str) -> String {
        format!(r#"{{"program":"{program}","token":"SECRET","settings":{{}},"exe":"D:\\Wow.exe","args":[],"is_starter":false}}"#)
    }

    #[test]
    fn a_program_code_cannot_leave_the_launch_options_key() {
        assert!(Request::parse(&json("WoW")).is_ok());
        for bad in ["", "..", r"WoW\\Run", "W W"] {
            assert!(Request::parse(&json(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_parse_error_does_not_quote_the_request() {
        let error = Request::parse(r#"{"program":"WoW","token":"SECRET","SECRET":1}"#).err().unwrap();
        assert!(!error.contains("SECRET"), "{error}");
    }
}

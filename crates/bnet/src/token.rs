use std::fmt;

use zeroize::Zeroizing;

/// Signs in without a password, so it is treated as one: wiped when dropped,
/// and `Debug` does not show it.
#[derive(Clone)]
pub struct Token(Zeroizing<String>);

impl Token {
    /// `None` unless `text` has a token's form, `US-<32 hex>-<number>`.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let plain = text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        (plain && (16..=128).contains(&text.len())).then(|| Self(Zeroizing::new(text.to_owned())))
    }

    /// From an address the sign-in page ends at, `…?ST=<token>`.
    pub(crate) fn in_address(address: &reqwest::Url) -> Option<Self> {
        address.query_pairs().find(|(name, _)| name == "ST").and_then(|(_, value)| Self::parse(&value))
    }

    pub(crate) fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "US-0123456789abcdef0123456789abcdef-123456789";

    fn found(address: &str) -> Option<String> {
        Token::in_address(&address.parse().unwrap()).map(|t| t.secret().to_owned())
    }

    #[test]
    fn found_in_the_address_the_page_ends_at() {
        assert_eq!(found(&format!("http://localhost:1234/x?ST={TOKEN}&flowTrackingId=y")).as_deref(), Some(TOKEN));
        for none in ["?", "?ST=", "?LAST=US-0123456789abcdef0123", "?ST=US-0123%22456789abcdef0123"] {
            assert_eq!(found(&format!("https://account.battle.net/{none}")), None, "{none}");
        }
    }

    #[test]
    fn debug_does_not_show_it() {
        assert_eq!(format!("{:?}", Token::parse(TOKEN).unwrap()), "Token(..)");
    }
}

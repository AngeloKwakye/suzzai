//! Random tokens for sessions, invitations and SDK keys.
//!
//! Tokens carry at least 192 random bits, so a fast hash is enough to store
//! them safely. Passwords need [`crate::password`] instead.

use std::fmt;

use sha2::{Digest, Sha256};

const API_KEY_PREFIX: &str = "szi_";
/// The prefix plus eight characters, enough to recognize a key in a list.
const API_KEY_HINT_LEN: usize = 12;

/// The SHA-256 of a token, which is the only form that gets stored.
pub type TokenHash = [u8; 32];

/// A secret in plain text. It has no `Display`, and `Debug` hides it.
pub struct Token(String);

impl Token {
    pub fn random() -> Self {
        Self(hex(&rand::random::<[u8; 32]>()))
    }

    pub fn api_key() -> Self {
        Self(format!(
            "{API_KEY_PREFIX}{}",
            hex(&rand::random::<[u8; 24]>())
        ))
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> TokenHash {
        hash(&self.0)
    }

    /// The start of an API key, safe to store and show.
    pub fn hint(&self) -> &str {
        &self.0[..API_KEY_HINT_LEN]
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

pub fn hash(token: &str) -> TokenHash {
    Sha256::digest(token.as_bytes()).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_keys_are_unique_and_recognizable() {
        let (a, b) = (Token::api_key(), Token::api_key());
        assert_ne!(a.reveal(), b.reveal());
        assert_eq!(a.reveal().len(), 52);
        assert!(a.hint().starts_with("szi_"));
        assert_eq!(hash(a.reveal()), a.hash());
        assert!(!format!("{a:?}").contains(a.hint()));
    }
}

//! Encrypts credentials that suzzai has to use later, such as AI provider keys.
//! Tokens that only need to be recognized are hashed instead.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use uuid::Uuid;

const KEY_LEN: usize = 32;

/// The key from `SUZZAI_ENCRYPTION_KEY`. It has no `Debug`, so that it can't
/// end up in a log.
#[derive(Clone, Copy)]
pub struct Vault([u8; KEY_LEN]);

impl Vault {
    pub const fn new(key: [u8; KEY_LEN]) -> Self {
        Self(key)
    }

    /// Reads a key of 64 hexadecimal digits.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim().as_bytes();
        if text.len() != KEY_LEN * 2 {
            return None;
        }
        let mut key = [0; KEY_LEN];
        for (byte, pair) in key.iter_mut().zip(text.as_chunks::<2>().0) {
            let digit = |c: u8| char::from(c).to_digit(16);
            *byte = u8::try_from(digit(pair[0])? * 16 + digit(pair[1])?).ok()?;
        }
        Some(Self(key))
    }

    /// Encrypts a secret so that only its owner's row can be decrypted with it.
    /// `None` means that encryption failed.
    pub fn seal(&self, owner: Uuid, secret: &str) -> Option<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = rand::random();
        let mut data = secret.as_bytes().to_vec();
        self.cipher()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(owner.as_bytes()),
                &mut data,
            )
            .ok()?;
        Some([nonce.as_slice(), &data].concat())
    }

    /// `None` means that the data was encrypted with another key, belongs to
    /// another owner or was changed.
    pub fn open(&self, owner: Uuid, sealed: &[u8]) -> Option<String> {
        let (nonce, data) = sealed.split_at_checked(NONCE_LEN)?;
        let mut data = data.to_vec();
        let secret = self
            .cipher()?
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).ok()?,
                Aad::from(owner.as_bytes()),
                &mut data,
            )
            .ok()?;
        String::from_utf8(secret.to_vec()).ok()
    }

    fn cipher(&self) -> Option<LessSafeKey> {
        let key = UnboundKey::new(&CHACHA20_POLY1305, &self.0).ok()?;
        Some(LessSafeKey::new(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_and_owner_can_read_a_secret() {
        let vault = Vault::from_hex(&"0f".repeat(32)).unwrap();
        let owner = Uuid::from_u128(1);
        let sealed = vault.seal(owner, "sk-secret").unwrap();
        assert!(!sealed.windows(9).any(|part| part == b"sk-secret"));
        assert_ne!(vault.seal(owner, "sk-secret").unwrap(), sealed);

        assert_eq!(vault.open(owner, &sealed).as_deref(), Some("sk-secret"));
        assert_eq!(vault.open(Uuid::from_u128(2), &sealed), None);
        assert_eq!(Vault::new([1; 32]).open(owner, &sealed), None);
        let mut changed = sealed.clone();
        changed[NONCE_LEN] ^= 1;
        assert_eq!(vault.open(owner, &changed), None);
        assert_eq!(vault.open(owner, &sealed[..5]), None);
    }

    #[test]
    fn keys_must_be_64_hexadecimal_digits() {
        assert!(Vault::from_hex(&"aB".repeat(32)).is_some());
        for bad in [
            "",
            "abc",
            &"zz".repeat(32),
            &"é".repeat(32),
            &"a".repeat(65),
        ] {
            assert!(Vault::from_hex(bad).is_none(), "{bad}");
        }
    }
}

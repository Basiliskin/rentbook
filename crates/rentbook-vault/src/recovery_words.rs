//! The recovery key written as 24 BIP39 English words (direct entropy encoding, no PBKDF2 seed step).

use std::sync::OnceLock;

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::VaultError;
use crate::keys::{RecoveryKey, KEY_LEN};

pub const WORD_COUNT: usize = 24;
const BITS_PER_WORD: usize = 11;
const ENCODED_LEN: usize = KEY_LEN + 1;

/// The official BIP39 English list (SHA-256 2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda).
const ENGLISH: &str = include_str!("bip39_english.txt");

fn wordlist() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| ENGLISH.lines().collect())
}

fn checksum_byte(entropy: &[u8]) -> u8 {
    Sha256::digest(entropy)[0]
}

fn word_index(encoded: &[u8; ENCODED_LEN], word: usize) -> usize {
    (0..BITS_PER_WORD).fold(0, |index, bit| {
        let pos = word * BITS_PER_WORD + bit;
        let set = (encoded[pos / 8] >> (7 - pos % 8)) & 1;
        (index << 1) | usize::from(set)
    })
}

impl RecoveryKey {
    pub fn to_words(&self) -> Zeroizing<[String; WORD_COUNT]> {
        let mut encoded = Zeroizing::new([0u8; ENCODED_LEN]);
        encoded[..KEY_LEN].copy_from_slice(self.as_bytes());
        encoded[KEY_LEN] = checksum_byte(self.as_bytes());
        let words = wordlist();
        Zeroizing::new(std::array::from_fn(|i| {
            words[word_index(&encoded, i)].to_owned()
        }))
    }

    /// Accepts any letter case and any whitespace between words.
    pub fn from_words(input: &str) -> Result<RecoveryKey, VaultError> {
        let normalized = Zeroizing::new(input.to_lowercase());
        let tokens: Vec<&str> = normalized.split_whitespace().collect();
        if tokens.len() != WORD_COUNT {
            return Err(VaultError::WrongWordCount(tokens.len()));
        }
        let words = wordlist();
        let mut encoded = Zeroizing::new([0u8; ENCODED_LEN]);
        for (i, token) in tokens.iter().enumerate() {
            let index = words
                .binary_search(token)
                .map_err(|_| VaultError::UnknownRecoveryWord { position: i + 1 })?;
            for bit in 0..BITS_PER_WORD {
                if (index >> (BITS_PER_WORD - 1 - bit)) & 1 == 1 {
                    let pos = i * BITS_PER_WORD + bit;
                    encoded[pos / 8] |= 1 << (7 - pos % 8);
                }
            }
        }
        let mut entropy = [0u8; KEY_LEN];
        entropy.copy_from_slice(&encoded[..KEY_LEN]);
        let key = RecoveryKey::from_bytes(entropy);
        if checksum_byte(key.as_bytes()) != encoded[KEY_LEN] {
            return Err(VaultError::BadRecoveryChecksum);
        }
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wordlist_is_the_sorted_2048_word_english_list() {
        let words = wordlist();
        assert_eq!(words.len(), 2048);
        assert!(words.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(words[0], "abandon");
        assert_eq!(words[2047], "zoo");
    }
}

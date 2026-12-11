use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::VaultError;

pub const KEY_LEN: usize = 32;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
pub const WRAPPED_LEN: usize = NONCE_LEN + KEY_LEN + TAG_LEN;

/// HKDF-SHA256 info strings for the subkeys. They are part of the on-disk format and must never change.
const DB_INFO: &[u8] = b"db";
const BLOBS_INFO: &[u8] = b"blobs";
const BACKUP_INFO: &[u8] = b"backup";
const BLOB_AEAD_INFO: &[u8] = b"blob-aead";
const BLOB_HMAC_INFO: &[u8] = b"blob-hmac";

const PASSWORD_KDF: Algorithm = Algorithm::Argon2id;

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

macro_rules! secret_key {
    ($(#[$meta:meta])* $name:ident) => {
        secret_key!(@ pub, $(#[$meta])* $name);
    };
    (@ $vis:vis, $(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Zeroize, ZeroizeOnDrop)]
        $vis struct $name([u8; KEY_LEN]);

        impl $name {
            #[allow(dead_code)]
            pub(crate) fn as_bytes(&self) -> &[u8; KEY_LEN] {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(<redacted>)"))
            }
        }
    };
}

secret_key!(
    /// The random key everything else is encrypted under. Set once at setup, never changed.
    MasterKey
);
secret_key!(
    /// Opens the SQLCipher database.
    DbKey
);
secret_key!(
    /// Encrypts attached documents.
    BlobsKey
);
secret_key!(
    /// Encrypts exported backups.
    BackupKey
);
secret_key!(@ pub(crate),
    /// Seals and opens blob files.
    BlobAeadKey
);
secret_key!(@ pub(crate),
    /// Computes a blob's content address.
    BlobHmacKey
);
secret_key!(
    /// Derived from the user's password; wraps the master key.
    PasswordKek
);
secret_key!(
    /// The 256-bit key shown to the user once as 24 recovery words; wraps the master key.
    RecoveryKey
);

impl MasterKey {
    pub fn generate() -> Self {
        Self(random_bytes())
    }

    /// Deliberately not `Clone`: every copy of the master key should be visible at its call site.
    pub(crate) fn clone_secret(&self) -> Self {
        Self(self.0)
    }

    pub fn db_key(&self) -> DbKey {
        DbKey(self.expand(DB_INFO))
    }

    pub fn blobs_key(&self) -> BlobsKey {
        BlobsKey(self.expand(BLOBS_INFO))
    }

    pub fn backup_key(&self) -> BackupKey {
        BackupKey(self.expand(BACKUP_INFO))
    }

    fn expand(&self, info: &[u8]) -> [u8; KEY_LEN] {
        hkdf_expand(&self.0, info)
    }
}

impl BlobsKey {
    pub(crate) fn aead_key(&self) -> BlobAeadKey {
        BlobAeadKey(hkdf_expand(&self.0, BLOB_AEAD_INFO))
    }

    pub(crate) fn hmac_key(&self) -> BlobHmacKey {
        BlobHmacKey(hkdf_expand(&self.0, BLOB_HMAC_INFO))
    }
}

fn hkdf_expand(ikm: &[u8; KEY_LEN], info: &[u8]) -> [u8; KEY_LEN] {
    let mut okm = [0u8; KEY_LEN];
    Hkdf::<Sha256>::new(None, ikm)
        .expand(info, &mut okm)
        .expect("32 bytes is a valid HKDF-SHA256 output length");
    okm
}

impl RecoveryKey {
    pub fn generate() -> Self {
        Self(random_bytes())
    }

    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }
}

/// Argon2id cost parameters, stored beside the salt so a keyfile always re-derives with the parameters it was made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Argon2Params {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for Argon2Params {
    /// OWASP baseline for Argon2id: 64 MiB, 3 passes, 1 lane.
    fn default() -> Self {
        Self {
            m_cost_kib: 64 * 1024,
            t_cost: 3,
            p_cost: 1,
        }
    }
}

impl Argon2Params {
    /// Minimal cost so tests run fast. Never use for a real keyfile.
    pub const fn insecure_for_tests() -> Self {
        Self {
            m_cost_kib: 8,
            t_cost: 1,
            p_cost: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordSalt([u8; SALT_LEN]);

impl PasswordSalt {
    pub fn generate() -> Self {
        Self(random_bytes())
    }

    pub fn from_bytes(bytes: [u8; SALT_LEN]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; SALT_LEN] {
        &self.0
    }
}

pub fn derive_password_kek(
    password: &str,
    salt: &PasswordSalt,
    params: &Argon2Params,
) -> Result<PasswordKek, VaultError> {
    let params = Params::new(
        params.m_cost_kib,
        params.t_cost,
        params.p_cost,
        Some(KEY_LEN),
    )
    .map_err(|e| VaultError::InvalidKdfParams(e.to_string()))?;
    let mut kek = [0u8; KEY_LEN];
    Argon2::new(PASSWORD_KDF, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt.as_bytes(), &mut kek)
        .map_err(|e| VaultError::InvalidKdfParams(e.to_string()))?;
    Ok(PasswordKek(kek))
}

mod sealed {
    use super::KEY_LEN;
    use crate::error::VaultError;

    pub trait Sealed {
        fn kek_bytes(&self) -> &[u8; KEY_LEN];
        fn wrong_key_error(&self) -> VaultError;
    }
}

/// A key that can wrap the master key: the password KEK or the recovery key.
pub trait KeyEncryptionKey: sealed::Sealed {}

impl sealed::Sealed for PasswordKek {
    fn kek_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
    fn wrong_key_error(&self) -> VaultError {
        VaultError::WrongPassword
    }
}
impl KeyEncryptionKey for PasswordKek {}

impl sealed::Sealed for RecoveryKey {
    fn kek_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
    fn wrong_key_error(&self) -> VaultError {
        VaultError::WrongRecoveryKey
    }
}
impl KeyEncryptionKey for RecoveryKey {}

/// The master key encrypted under a KEK with XChaCha20-Poly1305: nonce, then ciphertext with tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedKey {
    nonce: [u8; NONCE_LEN],
    ciphertext: Vec<u8>,
}

impl WrappedKey {
    pub fn nonce(&self) -> &[u8; NONCE_LEN] {
        &self.nonce
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        [self.nonce.as_slice(), &self.ciphertext].concat()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VaultError> {
        if bytes.len() != WRAPPED_LEN {
            return Err(VaultError::MalformedWrappedKey);
        }
        let (nonce, ciphertext) = bytes.split_at(NONCE_LEN);
        Ok(Self {
            nonce: nonce.try_into().expect("split at NONCE_LEN"),
            ciphertext: ciphertext.to_vec(),
        })
    }
}

pub fn wrap_master_key(master: &MasterKey, kek: &impl KeyEncryptionKey) -> WrappedKey {
    let nonce: [u8; NONCE_LEN] = random_bytes();
    let ciphertext = XChaCha20Poly1305::new(kek.kek_bytes().into())
        .encrypt(XNonce::from_slice(&nonce), master.0.as_slice())
        .expect("encrypting 32 bytes cannot exceed the AEAD length limit");
    WrappedKey { nonce, ciphertext }
}

pub fn unwrap_master_key(
    wrapped: &WrappedKey,
    kek: &impl KeyEncryptionKey,
) -> Result<MasterKey, VaultError> {
    let plaintext = Zeroizing::new(
        XChaCha20Poly1305::new(kek.kek_bytes().into())
            .decrypt(
                XNonce::from_slice(&wrapped.nonce),
                wrapped.ciphertext.as_slice(),
            )
            .map_err(|_| kek.wrong_key_error())?,
    );
    let bytes: [u8; KEY_LEN] = plaintext
        .as_slice()
        .try_into()
        .map_err(|_| VaultError::MalformedWrappedKey)?;
    Ok(MasterKey(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn fixed_master_key() -> MasterKey {
        MasterKey(std::array::from_fn(|i| i as u8))
    }

    #[test]
    fn inv_s1_subkeys_differ_from_each_other_and_from_master_key() {
        let mk = MasterKey::generate();
        let keys = [
            *mk.as_bytes(),
            *mk.db_key().as_bytes(),
            *mk.blobs_key().as_bytes(),
            *mk.backup_key().as_bytes(),
        ];
        for i in 0..keys.len() {
            for j in i + 1..keys.len() {
                assert_ne!(keys[i], keys[j], "keys {i} and {j} collide");
            }
        }
    }

    #[test]
    fn inv_s1_subkeys_are_stable_for_the_same_master_key() {
        let mk = MasterKey::generate();
        assert_eq!(mk.db_key().as_bytes(), mk.db_key().as_bytes());
        assert_eq!(mk.blobs_key().as_bytes(), mk.blobs_key().as_bytes());
        assert_eq!(mk.backup_key().as_bytes(), mk.backup_key().as_bytes());
    }

    #[test]
    fn inv_s1_subkey_labels_match_known_answers() {
        let mk = fixed_master_key();
        assert_eq!(
            hex(mk.db_key().as_bytes()),
            "f7f69dc8b6f244b61820ac99c96e891aaed6340a331a0d82c8a4c61e2cd415c7"
        );
        assert_eq!(
            hex(mk.blobs_key().as_bytes()),
            "484fc2d0c53d56851da660536846969977171f54b5278a0f1964c956d0227e25"
        );
        assert_eq!(
            hex(mk.backup_key().as_bytes()),
            "5b9fd7c8be9adf7ed709843feda39fc27aade978b941307d1ff340b8bb94c195"
        );
    }

    #[test]
    fn inv_s18_blob_subkeys_match_known_answers_and_differ() {
        let blobs = fixed_master_key().blobs_key();
        let aead = blobs.aead_key();
        let hmac = blobs.hmac_key();
        assert_eq!(
            hex(aead.as_bytes()),
            "7b89f9bd1392f3787b4ebdcd15089544d90b443c5f5fe599b717299b8773e141"
        );
        assert_eq!(
            hex(hmac.as_bytes()),
            "2c2b2105195fdd1f848cce6de7d3293403a8432d980c6af02e7164c789a711e2"
        );
        assert_ne!(aead.as_bytes(), hmac.as_bytes());
        assert_ne!(aead.as_bytes(), blobs.as_bytes());
        assert_ne!(hmac.as_bytes(), blobs.as_bytes());
        assert_eq!(format!("{aead:?}"), "BlobAeadKey(<redacted>)");
        assert_eq!(format!("{hmac:?}"), "BlobHmacKey(<redacted>)");
    }

    #[test]
    fn inv_s10_zeroize_clears_every_key_holder() {
        let mut mk = MasterKey::generate();
        let mut db = mk.db_key();
        let mut blobs = mk.blobs_key();
        let mut backup = mk.backup_key();
        let mut recovery = RecoveryKey::generate();
        mk.zeroize();
        db.zeroize();
        blobs.zeroize();
        backup.zeroize();
        recovery.zeroize();
        for bytes in [
            mk.as_bytes(),
            db.as_bytes(),
            blobs.as_bytes(),
            backup.as_bytes(),
            recovery.as_bytes(),
        ] {
            assert_eq!(bytes, &[0u8; KEY_LEN]);
        }
    }

    #[test]
    fn production_argon2_params_are_owasp_argon2id() {
        assert_eq!(PASSWORD_KDF, Algorithm::Argon2id);
        assert_eq!(
            Argon2Params::default(),
            Argon2Params {
                m_cost_kib: 65536,
                t_cost: 3,
                p_cost: 1
            }
        );
        assert_ne!(Argon2Params::insecure_for_tests(), Argon2Params::default());
    }

    #[test]
    fn password_kek_is_deterministic_for_password_salt_and_params() {
        let salt = PasswordSalt::from_bytes([7; SALT_LEN]);
        let params = Argon2Params::insecure_for_tests();
        let a = derive_password_kek("correct horse", &salt, &params).unwrap();
        let b = derive_password_kek("correct horse", &salt, &params).unwrap();
        let c = derive_password_kek("wrong horse", &salt, &params).unwrap();
        assert_eq!(a.as_bytes(), b.as_bytes());
        assert_ne!(a.as_bytes(), c.as_bytes());
    }

    #[test]
    fn debug_output_never_contains_key_bytes() {
        let mk = MasterKey::generate();
        let rk = RecoveryKey::generate();
        let kek = derive_password_kek(
            "invented password",
            &PasswordSalt::generate(),
            &Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        let cases = [
            (format!("{mk:?}"), hex(mk.as_bytes())),
            (format!("{rk:?}"), hex(rk.as_bytes())),
            (format!("{kek:?}"), hex(kek.as_bytes())),
            (format!("{:?}", mk.db_key()), hex(mk.db_key().as_bytes())),
            (
                format!("{:?}", mk.blobs_key()),
                hex(mk.blobs_key().as_bytes()),
            ),
            (
                format!("{:?}", mk.backup_key()),
                hex(mk.backup_key().as_bytes()),
            ),
        ];
        for (debug, key_hex) in cases {
            assert!(debug.ends_with("(<redacted>)"), "{debug}");
            assert!(!debug.contains(&key_hex));
        }
        assert_eq!(format!("{mk:?}"), "MasterKey(<redacted>)");
    }

    proptest! {
        #[test]
        fn wrap_then_unwrap_returns_the_same_master_key(
            mk_bytes in any::<[u8; KEY_LEN]>(),
            kek_bytes in any::<[u8; KEY_LEN]>(),
        ) {
            let mk = MasterKey(mk_bytes);
            let kek = RecoveryKey::from_bytes(kek_bytes);
            let unwrapped = unwrap_master_key(&wrap_master_key(&mk, &kek), &kek).unwrap();
            prop_assert_eq!(unwrapped.as_bytes(), mk.as_bytes());

            let pw_kek = PasswordKek(kek_bytes);
            let unwrapped = unwrap_master_key(&wrap_master_key(&mk, &pw_kek), &pw_kek).unwrap();
            prop_assert_eq!(unwrapped.as_bytes(), mk.as_bytes());
        }
    }
}

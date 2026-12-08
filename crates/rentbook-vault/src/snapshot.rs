//! The export file: a plaintext header that can rebuild the keyfile, then the manifest and a
//! database copy encrypted under the backup subkey.
//!
//! Header, format version 1 (202 bytes, integers little-endian). The whole header is the AEAD
//! additional data, so changing any header byte makes the body fail to decrypt.
//!
//! | offset | length | field                                  |
//! |-------:|-------:|----------------------------------------|
//! |      0 |      4 | magic `RBSN`                           |
//! |      4 |      2 | format version (`u16`, currently 1)    |
//! |      6 |     16 | Argon2id salt for the password KEK     |
//! |     22 |      4 | Argon2 memory cost in KiB (`u32`)      |
//! |     26 |      4 | Argon2 passes (`u32`)                  |
//! |     30 |      4 | Argon2 lanes (`u32`)                   |
//! |     34 |     72 | password wrap of the master key        |
//! |    106 |     72 | recovery wrap of the master key        |
//! |    178 |     24 | XChaCha20 nonce for the body           |
//! |    202 |      … | body: XChaCha20-Poly1305 ciphertext + 16-byte tag |
//!
//! Decrypted body: the manifest, then exactly `db_size` bytes of database copy.
//!
//! | length     | field                                        |
//! |-----------:|----------------------------------------------|
//! |          8 | schema version (`i64`)                       |
//! |   4 + n    | app version (`u32` length, UTF-8)            |
//! |   4 + n    | installation id (`u32` length, UTF-8)        |
//! |          8 | created at, unix seconds (`i64`)             |
//! |         32 | SHA-256 of the database copy                 |
//! |          8 | database copy size in bytes (`u64`)          |
//! |  4 + 32·n  | blob addresses (`u32` count, 32 bytes each)  |

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

use crate::keyfile::Keyfile;
use crate::keys::{BackupKey, NONCE_LEN};

use crate::error::VaultError;
use crate::keys::{Argon2Params, PasswordSalt, WrappedKey, SALT_LEN, WRAPPED_LEN};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 4] = b"RBSN";
const FORMAT_VERSION: u16 = 1;
const NONCE_OFFSET: usize = 178;
pub(crate) const HEADER_LEN: usize = NONCE_OFFSET + NONCE_LEN;
const TAG_LEN: usize = 16;
const BLOB_ADDRESS_LEN: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotManifest {
    pub schema_version: i64,
    pub app_version: String,
    pub installation_id: String,
    pub created_at: i64,
    pub db_sha256: [u8; 32],
    pub db_size: u64,
    pub blob_addresses: Vec<[u8; BLOB_ADDRESS_LEN]>,
}

impl SnapshotManifest {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.schema_version.to_le_bytes());
        put_string(&mut out, &self.app_version);
        put_string(&mut out, &self.installation_id);
        out.extend_from_slice(&self.created_at.to_le_bytes());
        out.extend_from_slice(&self.db_sha256);
        out.extend_from_slice(&self.db_size.to_le_bytes());
        out.extend_from_slice(&length_prefix(self.blob_addresses.len()));
        for address in &self.blob_addresses {
            out.extend_from_slice(address);
        }
        out
    }

    /// Reads the manifest and returns it with the bytes that follow it.
    fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), VaultError> {
        let mut rest = bytes;
        let schema_version = i64::from_le_bytes(*take(&mut rest)?);
        let app_version = take_string(&mut rest)?;
        let installation_id = take_string(&mut rest)?;
        let created_at = i64::from_le_bytes(*take(&mut rest)?);
        let db_sha256 = *take::<32>(&mut rest)?;
        let db_size = u64::from_le_bytes(*take(&mut rest)?);
        let blob_count = u32::from_le_bytes(*take(&mut rest)?) as usize;
        let blob_bytes = blob_count
            .checked_mul(BLOB_ADDRESS_LEN)
            .ok_or(VaultError::MalformedSnapshot)?;
        take_slice(&mut rest, blob_bytes)?;
        // Attached documents do not exist yet, so an export that lists any cannot be restored whole.
        if blob_count != 0 {
            return Err(VaultError::MalformedSnapshot);
        }
        let manifest = Self {
            schema_version,
            app_version,
            installation_id,
            created_at,
            db_sha256,
            db_size,
            blob_addresses: Vec::new(),
        };
        Ok((manifest, rest))
    }
}

pub(crate) fn seal(
    keyfile: &Keyfile,
    manifest: &SnapshotManifest,
    db: &[u8],
    key: &BackupKey,
) -> Vec<u8> {
    let mut plaintext = Zeroizing::new(manifest.encode());
    plaintext.extend_from_slice(db);
    seal_body(keyfile, &plaintext, key)
}

fn seal_body(keyfile: &Keyfile, plaintext: &[u8], key: &BackupKey) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let header = header_bytes(keyfile, &nonce);
    let ciphertext = XChaCha20Poly1305::new(key.as_bytes().into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .expect("an in-memory database copy is far below the XChaCha20-Poly1305 length limit");
    [header, ciphertext].concat()
}

fn header_bytes(keyfile: &Keyfile, nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let params = keyfile.argon2_params();
    [
        MAGIC.as_slice(),
        &FORMAT_VERSION.to_le_bytes(),
        keyfile.salt().as_bytes(),
        &params.m_cost_kib.to_le_bytes(),
        &params.t_cost.to_le_bytes(),
        &params.p_cost.to_le_bytes(),
        &keyfile.password_wrap().to_bytes(),
        &keyfile.recovery_wrap().to_bytes(),
        nonce,
    ]
    .concat()
}

/// Returns the keyfile the header describes and the header length. Checks framing and version only;
/// the header is authenticated when `open_body` decrypts.
pub(crate) fn parse_header(bytes: &[u8]) -> Result<(Keyfile, usize), VaultError> {
    let mut rest = bytes;
    if take::<4>(&mut rest)? != MAGIC {
        return Err(VaultError::MalformedSnapshot);
    }
    let version = u16::from_le_bytes(*take(&mut rest)?);
    if version != FORMAT_VERSION {
        return Err(VaultError::UnsupportedSnapshotVersion(version));
    }
    let salt = PasswordSalt::from_bytes(*take::<SALT_LEN>(&mut rest)?);
    let argon2_params = Argon2Params {
        m_cost_kib: u32::from_le_bytes(*take(&mut rest)?),
        t_cost: u32::from_le_bytes(*take(&mut rest)?),
        p_cost: u32::from_le_bytes(*take(&mut rest)?),
    };
    let password_wrap = take_wrap(&mut rest)?;
    let recovery_wrap = take_wrap(&mut rest)?;
    take::<NONCE_LEN>(&mut rest)?;
    let keyfile = Keyfile::from_parts(salt, argon2_params, password_wrap, recovery_wrap)
        .map_err(|_| VaultError::MalformedSnapshot)?;
    Ok((keyfile, HEADER_LEN))
}

pub(crate) fn open_body(
    bytes: &[u8],
    key: &BackupKey,
) -> Result<(SnapshotManifest, Zeroizing<Vec<u8>>), VaultError> {
    let (_, header_len) = parse_header(bytes)?;
    let (header, body) = bytes.split_at(header_len);
    if body.len() < TAG_LEN {
        return Err(VaultError::MalformedSnapshot);
    }
    let plaintext = Zeroizing::new(
        XChaCha20Poly1305::new(key.as_bytes().into())
            .decrypt(
                XNonce::from_slice(&header[NONCE_OFFSET..]),
                Payload {
                    msg: body,
                    aad: header,
                },
            )
            .map_err(|_| VaultError::SnapshotTampered)?,
    );
    let (manifest, db) = SnapshotManifest::decode(&plaintext)?;
    if db.len() as u64 != manifest.db_size || Sha256::digest(db).as_slice() != manifest.db_sha256 {
        return Err(VaultError::SnapshotDigestMismatch);
    }
    Ok((manifest, Zeroizing::new(db.to_vec())))
}

fn put_string(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&length_prefix(value.len()));
    out.extend_from_slice(value.as_bytes());
}

fn length_prefix(len: usize) -> [u8; 4] {
    u32::try_from(len)
        .expect("manifest strings and lists are far shorter than 4 GiB")
        .to_le_bytes()
}

fn take<'a, const N: usize>(rest: &mut &'a [u8]) -> Result<&'a [u8; N], VaultError> {
    let (field, tail) = rest
        .split_first_chunk::<N>()
        .ok_or(VaultError::MalformedSnapshot)?;
    *rest = tail;
    Ok(field)
}

fn take_slice<'a>(rest: &mut &'a [u8], len: usize) -> Result<&'a [u8], VaultError> {
    let (field, tail) = rest
        .split_at_checked(len)
        .ok_or(VaultError::MalformedSnapshot)?;
    *rest = tail;
    Ok(field)
}

fn take_string(rest: &mut &[u8]) -> Result<String, VaultError> {
    let len = u32::from_le_bytes(*take(rest)?) as usize;
    let bytes = take_slice(rest, len)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| VaultError::MalformedSnapshot)
}

fn take_wrap(rest: &mut &[u8]) -> Result<WrappedKey, VaultError> {
    WrappedKey::from_bytes(take::<WRAPPED_LEN>(rest)?).map_err(|_| VaultError::MalformedSnapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{MasterKey, RecoveryKey};
    use proptest::prelude::*;

    const DB: &[u8] = b"invented database copy bytes for snapshot tests";

    struct Fixture {
        keyfile: Keyfile,
        key: BackupKey,
    }

    fn fixture() -> Fixture {
        let master = MasterKey::generate();
        let keyfile = Keyfile::seal(
            &master,
            "invented-password-for-tests",
            &RecoveryKey::generate(),
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        Fixture {
            keyfile,
            key: master.backup_key(),
        }
    }

    fn manifest_for(db: &[u8]) -> SnapshotManifest {
        SnapshotManifest {
            schema_version: 2,
            app_version: "0.1.0".to_owned(),
            installation_id: "0123456789abcdef0123456789abcdef".to_owned(),
            created_at: 1_765_000_000,
            db_sha256: Sha256::digest(db).into(),
            db_size: db.len() as u64,
            blob_addresses: Vec::new(),
        }
    }

    fn open(
        bytes: &[u8],
        key: &BackupKey,
    ) -> Result<(SnapshotManifest, Zeroizing<Vec<u8>>), VaultError> {
        parse_header(bytes)?;
        open_body(bytes, key)
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn inv_s12_seal_open_round_trip() {
        let f = fixture();
        let manifest = manifest_for(DB);
        let sealed = seal(&f.keyfile, &manifest, DB, &f.key);

        let (keyfile, header_len) = parse_header(&sealed).unwrap();
        assert_eq!(keyfile, f.keyfile);
        assert_eq!(header_len, 202);
        let (opened, db) = open_body(&sealed, &f.key).unwrap();
        assert_eq!(opened, manifest);
        assert_eq!(db.as_slice(), DB);
    }

    #[test]
    fn inv_s12_round_trip_keeps_edge_case_manifest_fields() {
        let f = fixture();
        for created_at in [i64::MIN, i64::MAX] {
            let manifest = SnapshotManifest {
                app_version: String::new(),
                installation_id: "Ünïcødé-instâllation-ид".to_owned(),
                created_at,
                ..manifest_for(b"")
            };
            let sealed = seal(&f.keyfile, &manifest, b"", &f.key);
            let (opened, db) = open(&sealed, &f.key).unwrap();
            assert_eq!(opened, manifest);
            assert!(db.is_empty());
        }
    }

    #[test]
    fn inv_s12_header_is_exactly_the_spec_fields() {
        let f = fixture();
        let sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        let params = f.keyfile.argon2_params();

        assert_eq!(&sealed[0..4], b"RBSN");
        assert_eq!(&sealed[4..6], &1u16.to_le_bytes());
        assert_eq!(&sealed[6..22], f.keyfile.salt().as_bytes());
        assert_eq!(&sealed[22..26], &params.m_cost_kib.to_le_bytes());
        assert_eq!(&sealed[26..30], &params.t_cost.to_le_bytes());
        assert_eq!(&sealed[30..34], &params.p_cost.to_le_bytes());
        assert_eq!(
            &sealed[34..106],
            f.keyfile.password_wrap().to_bytes().as_slice()
        );
        assert_eq!(
            &sealed[106..178],
            f.keyfile.recovery_wrap().to_bytes().as_slice()
        );
        assert!(!contains(&sealed[0..202], b"RBKF"));

        let nonce = XNonce::from_slice(&sealed[178..202]);
        let cipher = XChaCha20Poly1305::new(f.key.as_bytes().into());
        let body = Payload {
            msg: &sealed[202..],
            aad: &sealed[0..202],
        };
        assert!(
            cipher.decrypt(nonce, body).is_ok(),
            "bytes 178..202 are the body nonce and 0..202 the AAD"
        );
    }

    #[test]
    fn inv_s12_each_seal_uses_a_fresh_nonce() {
        let f = fixture();
        let manifest = manifest_for(DB);
        let first = seal(&f.keyfile, &manifest, DB, &f.key);
        let second = seal(&f.keyfile, &manifest, DB, &f.key);
        assert_ne!(&first[178..202], &second[178..202]);
    }

    #[test]
    fn inv_s12_bad_magic_is_malformed_snapshot() {
        let f = fixture();
        let mut sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed[0..4].copy_from_slice(b"RBKF");
        assert!(matches!(
            parse_header(&sealed),
            Err(VaultError::MalformedSnapshot)
        ));
        assert!(matches!(
            open_body(&sealed, &f.key),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    #[test]
    fn inv_s12_unknown_format_version_rejected() {
        let f = fixture();
        let mut sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed[4..6].copy_from_slice(&2u16.to_le_bytes());
        assert!(matches!(
            parse_header(&sealed),
            Err(VaultError::UnsupportedSnapshotVersion(2))
        ));
        assert!(matches!(
            open_body(&sealed, &f.key),
            Err(VaultError::UnsupportedSnapshotVersion(2))
        ));
    }

    #[test]
    fn inv_s12_flipped_header_byte_rejected() {
        let f = fixture();
        let sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        for index in 0..HEADER_LEN {
            let mut changed = sealed.clone();
            changed[index] ^= 0x01;
            assert!(
                open(&changed, &f.key).is_err(),
                "header byte {index} flipped was accepted"
            );
        }
    }

    #[test]
    fn inv_s12_flipped_body_byte_is_tampered() {
        let f = fixture();
        let sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        for index in [HEADER_LEN, HEADER_LEN + 9, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[index] ^= 0x80;
            assert!(matches!(
                open(&changed, &f.key),
                Err(VaultError::SnapshotTampered)
            ));
        }
    }

    #[test]
    fn inv_s12_wrong_backup_key_is_tampered() {
        let f = fixture();
        let sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        let other_key = MasterKey::generate().backup_key();
        assert!(matches!(
            open(&sealed, &other_key),
            Err(VaultError::SnapshotTampered)
        ));
    }

    #[test]
    fn inv_s12_digest_or_size_mismatch_rejected() {
        let f = fixture();
        let wrong_digest = SnapshotManifest {
            db_sha256: [0xAB; 32],
            ..manifest_for(DB)
        };
        let longer_than_recorded = SnapshotManifest {
            db_size: DB.len() as u64 - 1,
            ..manifest_for(DB)
        };
        let shorter_than_recorded = SnapshotManifest {
            db_size: DB.len() as u64 + 1,
            ..manifest_for(DB)
        };
        for manifest in [wrong_digest, longer_than_recorded, shorter_than_recorded] {
            let sealed = seal(&f.keyfile, &manifest, DB, &f.key);
            assert!(matches!(
                open(&sealed, &f.key),
                Err(VaultError::SnapshotDigestMismatch)
            ));
        }
    }

    #[test]
    fn inv_s12_every_truncation_up_to_the_header_is_malformed() {
        let f = fixture();
        let sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        for len in 0..=HEADER_LEN + TAG_LEN - 1 {
            assert!(
                matches!(
                    open(&sealed[..len], &f.key),
                    Err(VaultError::MalformedSnapshot)
                ),
                "a file cut to {len} bytes was not MalformedSnapshot"
            );
        }
    }

    #[test]
    fn inv_s12_appended_byte_rejected() {
        let f = fixture();
        let mut sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed.push(0);
        assert!(matches!(
            open(&sealed, &f.key),
            Err(VaultError::SnapshotTampered)
        ));
    }

    #[test]
    fn inv_s12_hostile_string_length_is_malformed() {
        let f = fixture();
        let mut body = 2i64.to_le_bytes().to_vec();
        body.extend_from_slice(&u32::MAX.to_le_bytes());
        body.extend_from_slice(b"short");
        let sealed = seal_body(&f.keyfile, &body, &f.key);
        assert!(matches!(
            open(&sealed, &f.key),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    #[test]
    fn inv_s12_hostile_blob_count_is_malformed() {
        let f = fixture();
        let mut body = manifest_for(b"").encode();
        let count_at = body.len() - 4;
        body[count_at..].copy_from_slice(&u32::MAX.to_le_bytes());
        let sealed = seal_body(&f.keyfile, &body, &f.key);
        assert!(matches!(
            open(&sealed, &f.key),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    #[test]
    fn inv_s12_listed_blob_is_rejected() {
        let f = fixture();
        let manifest = SnapshotManifest {
            blob_addresses: vec![[7; BLOB_ADDRESS_LEN]],
            ..manifest_for(DB)
        };
        let sealed = seal(&f.keyfile, &manifest, DB, &f.key);
        assert!(matches!(
            open(&sealed, &f.key),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    #[test]
    fn inv_s12_header_with_invalid_argon2_params_is_malformed() {
        let f = fixture();
        let mut sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed[22..26].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            parse_header(&sealed),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn inv_s12_any_single_byte_change_is_a_typed_error(
            index in any::<prop::sample::Index>(),
            mask in 1u8..=255,
        ) {
            let f = fixture();
            let mut sealed = seal(&f.keyfile, &manifest_for(DB), DB, &f.key);
            let at = index.index(sealed.len());
            sealed[at] ^= mask;
            prop_assert!(open(&sealed, &f.key).is_err(), "byte {} changed was accepted", at);
        }
    }
}

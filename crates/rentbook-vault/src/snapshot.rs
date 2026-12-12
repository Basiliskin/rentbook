//! The export file: a plaintext header that can rebuild the keyfile, then the manifest and a
//! database copy encrypted under the backup subkey, then (from version 2) the document files.
//!
//! Header (202 bytes, integers little-endian), the same in every version. The whole header is the
//! AEAD additional data, so changing any header byte makes the body fail to decrypt.
//!
//! | offset | length | field                                  |
//! |-------:|-------:|----------------------------------------|
//! |      0 |      4 | magic `RBSN`                           |
//! |      4 |      2 | format version (`u16`, 1 or 2)         |
//! |      6 |     16 | Argon2id salt for the password KEK     |
//! |     22 |      4 | Argon2 memory cost in KiB (`u32`)      |
//! |     26 |      4 | Argon2 passes (`u32`)                  |
//! |     30 |      4 | Argon2 lanes (`u32`)                   |
//! |     34 |     72 | password wrap of the master key        |
//! |    106 |     72 | recovery wrap of the master key        |
//! |    178 |     24 | XChaCha20 nonce for the body           |
//!
//! Version 1, after the header: the body, to the end of the file. It lists no blobs.
//!
//! Version 2, after the header:
//!
//! | length  | field                                                                 |
//! |--------:|-----------------------------------------------------------------------|
//! |       8 | body length (`u64`)                                                   |
//! |       n | body                                                                  |
//! |   4 + n | per blob address, in manifest order: `u32` length, then the stored blob file unchanged |
//!
//! The lengths are not authenticated themselves, but a changed one shifts what is decrypted next,
//! and nothing may follow the last blob.
//!
//! Body: XChaCha20-Poly1305 ciphertext + 16-byte tag. Decrypted, it is the manifest, then exactly
//! `db_size` bytes of database copy.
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

use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom, Write};

use chacha20poly1305::aead::{Aead, AeadInPlace, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};
use rentbook_core::documents::domain::BlobAddress;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::blob_store::{address_from_bytes, Blobs, SealedBlob, MAX_SEALED_BYTES};
use crate::error::VaultError;
use crate::keyfile::Keyfile;
use crate::keys::{
    Argon2Params, BackupKey, PasswordSalt, WrappedKey, NONCE_LEN, SALT_LEN, WRAPPED_LEN,
};

const MAGIC: &[u8; 4] = b"RBSN";
const NONCE_OFFSET: usize = 178;
pub(crate) const HEADER_LEN: usize = NONCE_OFFSET + NONCE_LEN;
const TAG_LEN: usize = 16;
const BODY_LENGTH_LEN: usize = 8;
const BLOB_LENGTH_LEN: usize = 4;
const BLOB_ADDRESS_LEN: usize = 32;

/// An export comes from outside, so it may not ask for unlimited work before its key is checked.
const MAX_IMPORT_M_COST_KIB: u32 = 1024 * 1024;
const MAX_IMPORT_T_COST: u32 = 16;
const MAX_IMPORT_P_COST: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormatVersion {
    DatabaseOnly,
    WithDocuments,
}

impl FormatVersion {
    fn number(self) -> u16 {
        match self {
            Self::DatabaseOnly => 1,
            Self::WithDocuments => 2,
        }
    }

    fn from_number(number: u16) -> Result<Self, VaultError> {
        match number {
            1 => Ok(Self::DatabaseOnly),
            2 => Ok(Self::WithDocuments),
            other => Err(VaultError::UnsupportedSnapshotVersion(other)),
        }
    }

    fn body_offset(self) -> usize {
        match self {
            Self::DatabaseOnly => HEADER_LEN,
            Self::WithDocuments => HEADER_LEN + BODY_LENGTH_LEN,
        }
    }
}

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
    fn decode(bytes: &[u8], version: FormatVersion) -> Result<(Self, &[u8]), VaultError> {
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
        let blob_addresses = take_slice(&mut rest, blob_bytes)?
            .as_chunks::<BLOB_ADDRESS_LEN>()
            .0
            .to_vec();
        if version == FormatVersion::DatabaseOnly && blob_count != 0 {
            return Err(VaultError::MalformedSnapshot);
        }
        let distinct: HashSet<_> = blob_addresses.iter().collect();
        if distinct.len() != blob_count {
            return Err(VaultError::SnapshotTampered);
        }
        let manifest = Self {
            schema_version,
            app_version,
            installation_id,
            created_at,
            db_sha256,
            db_size,
            blob_addresses,
        };
        Ok((manifest, rest))
    }
}

/// Writes a version 2 export. `documents` yields the stored files in the order of the manifest's
/// addresses; each one is written and dropped before the next is asked for.
pub(crate) fn write(
    out: &mut impl Write,
    keyfile: &Keyfile,
    manifest: &SnapshotManifest,
    db: &[u8],
    key: &BackupKey,
    documents: impl Iterator<Item = Result<SealedBlob, VaultError>>,
) -> Result<(), VaultError> {
    out.write_all(&seal(
        FormatVersion::WithDocuments,
        keyfile,
        manifest,
        db,
        key,
    ))?;
    for document in documents {
        let document = document?;
        out.write_all(&length_prefix(document.as_bytes().len()))?;
        out.write_all(document.as_bytes())?;
    }
    Ok(())
}

fn seal(
    version: FormatVersion,
    keyfile: &Keyfile,
    manifest: &SnapshotManifest,
    db: &[u8],
    key: &BackupKey,
) -> Vec<u8> {
    let mut plaintext = Zeroizing::new(manifest.encode());
    plaintext.extend_from_slice(db);
    seal_body(version, keyfile, &plaintext, key)
}

fn seal_body(
    version: FormatVersion,
    keyfile: &Keyfile,
    plaintext: &[u8],
    key: &BackupKey,
) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let mut out = header_bytes(version, keyfile, &nonce);
    let ciphertext = XChaCha20Poly1305::new(key.as_bytes().into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &out,
            },
        )
        .expect("an in-memory database copy is far below the XChaCha20-Poly1305 length limit");
    if version == FormatVersion::WithDocuments {
        out.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
    }
    out.extend_from_slice(&ciphertext);
    out
}

fn header_bytes(version: FormatVersion, keyfile: &Keyfile, nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let params = keyfile.argon2_params();
    [
        MAGIC.as_slice(),
        &version.number().to_le_bytes(),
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

/// Returns the keyfile the header describes and the format version. Checks framing, version and the
/// Argon2 limits only; the header is authenticated when the body is decrypted.
pub(crate) fn parse_header(bytes: &[u8]) -> Result<(Keyfile, FormatVersion), VaultError> {
    let mut rest = bytes;
    if take::<4>(&mut rest)? != MAGIC {
        return Err(VaultError::MalformedSnapshot);
    }
    let version = FormatVersion::from_number(u16::from_le_bytes(*take(&mut rest)?))?;
    let salt = PasswordSalt::from_bytes(*take::<SALT_LEN>(&mut rest)?);
    let argon2_params = Argon2Params {
        m_cost_kib: u32::from_le_bytes(*take(&mut rest)?),
        t_cost: u32::from_le_bytes(*take(&mut rest)?),
        p_cost: u32::from_le_bytes(*take(&mut rest)?),
    };
    if argon2_params.m_cost_kib > MAX_IMPORT_M_COST_KIB
        || argon2_params.t_cost > MAX_IMPORT_T_COST
        || argon2_params.p_cost > MAX_IMPORT_P_COST
    {
        return Err(VaultError::MalformedSnapshot);
    }
    let password_wrap = take_wrap(&mut rest)?;
    let recovery_wrap = take_wrap(&mut rest)?;
    take::<NONCE_LEN>(&mut rest)?;
    let keyfile = Keyfile::from_parts(salt, argon2_params, password_wrap, recovery_wrap)
        .map_err(|_| VaultError::MalformedSnapshot)?;
    Ok((keyfile, version))
}

/// Reads the header of an export and checks that the file is long enough to hold a body.
pub(crate) fn read_header<R: Read + Seek>(
    mut source: R,
) -> Result<(Keyfile, SealedSnapshot<R>), VaultError> {
    let file_len = source.seek(SeekFrom::End(0))?;
    source.rewind()?;
    let mut header = Vec::with_capacity(HEADER_LEN);
    source
        .by_ref()
        .take(HEADER_LEN as u64)
        .read_to_end(&mut header)?;
    let (keyfile, version) = parse_header(&header)?;
    if file_len < (version.body_offset() + TAG_LEN) as u64 {
        return Err(VaultError::MalformedSnapshot);
    }
    let sealed = SealedSnapshot {
        source,
        file_len,
        header,
        version,
    };
    Ok((keyfile, sealed))
}

/// An export whose header has been read and whose body is still encrypted.
pub(crate) struct SealedSnapshot<R> {
    source: R,
    file_len: u64,
    header: Vec<u8>,
    version: FormatVersion,
}

pub(crate) struct OpenedSnapshot<R> {
    pub manifest: SnapshotManifest,
    pub db: Zeroizing<Vec<u8>>,
    pub documents: SnapshotDocuments<R>,
}

impl<R: Read + Seek> SealedSnapshot<R> {
    /// Decrypts the body and checks the database copy. The document files are not read yet.
    pub(crate) fn open(mut self, key: &BackupKey) -> Result<OpenedSnapshot<R>, VaultError> {
        let body_at = self.version.body_offset() as u64;
        let available = self.file_len - body_at;
        self.source.seek(SeekFrom::Start(HEADER_LEN as u64))?;
        let body_len = match self.version {
            FormatVersion::DatabaseOnly => available,
            FormatVersion::WithDocuments => u64::from_le_bytes(read_array(&mut self.source)?),
        };
        if body_len > available {
            return Err(VaultError::SnapshotTampered);
        }
        let body_size = usize::try_from(body_len).map_err(|_| VaultError::SnapshotTampered)?;
        let mut body = Zeroizing::new(vec![0; body_size]);
        self.source.read_exact(&mut body).map_err(cut_short)?;
        XChaCha20Poly1305::new(key.as_bytes().into())
            .decrypt_in_place(
                XNonce::from_slice(&self.header[NONCE_OFFSET..]),
                &self.header,
                &mut *body,
            )
            .map_err(|_| VaultError::SnapshotTampered)?;
        let (manifest, db) = SnapshotManifest::decode(&body, self.version)?;
        if db.len() as u64 != manifest.db_size
            || Sha256::digest(db).as_slice() != manifest.db_sha256
        {
            return Err(VaultError::SnapshotDigestMismatch);
        }
        let manifest_len = body.len() - db.len();
        body.drain(..manifest_len);
        let addresses = manifest
            .blob_addresses
            .iter()
            .map(address_from_bytes)
            .collect::<Result<_, _>>()?;
        Ok(OpenedSnapshot {
            manifest,
            db: body,
            documents: SnapshotDocuments {
                source: self.source,
                offset: body_at + body_len,
                file_len: self.file_len,
                addresses,
            },
        })
    }
}

/// The encrypted document files at the end of an export.
pub(crate) struct SnapshotDocuments<R> {
    source: R,
    offset: u64,
    file_len: u64,
    addresses: Vec<BlobAddress>,
}

impl<R: Read + Seek> SnapshotDocuments<R> {
    pub(crate) fn addresses(&self) -> &[BlobAddress] {
        &self.addresses
    }

    /// Reads every document from the start, one at a time, and hands it to `visit` only once it
    /// has decrypted under its address. Fails if anything is missing, changed or left over.
    pub(crate) fn for_each(
        &mut self,
        blobs: &Blobs<'_>,
        mut visit: impl FnMut(&BlobAddress, &SealedBlob) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        self.source.seek(SeekFrom::Start(self.offset))?;
        let mut left = self.file_len - self.offset;
        for address in &self.addresses {
            left = left
                .checked_sub(BLOB_LENGTH_LEN as u64)
                .ok_or(VaultError::SnapshotTampered)?;
            let len = u32::from_le_bytes(read_array(&mut self.source)?);
            if u64::from(len) > left.min(MAX_SEALED_BYTES) {
                return Err(VaultError::SnapshotTampered);
            }
            left -= u64::from(len);
            let sealed =
                SealedBlob::read_from(&mut self.source, len as usize).map_err(cut_short)?;
            if !blobs.opens(address, &sealed) {
                return Err(VaultError::SnapshotTampered);
            }
            visit(address, &sealed)?;
        }
        if left != 0 {
            return Err(VaultError::SnapshotTampered);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn open_body(
    bytes: &[u8],
    key: &BackupKey,
) -> Result<(SnapshotManifest, Zeroizing<Vec<u8>>), VaultError> {
    let (_, sealed) = read_header(io::Cursor::new(bytes))?;
    let opened = sealed.open(key)?;
    Ok((opened.manifest, opened.db))
}

fn read_array<const N: usize>(source: &mut impl Read) -> Result<[u8; N], VaultError> {
    let mut bytes = [0; N];
    source.read_exact(&mut bytes).map_err(cut_short)?;
    Ok(bytes)
}

fn cut_short(error: io::Error) -> VaultError {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => VaultError::SnapshotTampered,
        _ => error.into(),
    }
}

fn put_string(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&length_prefix(value.len()));
    out.extend_from_slice(value.as_bytes());
}

fn length_prefix(len: usize) -> [u8; 4] {
    u32::try_from(len)
        .expect("manifest strings and lists, and stored documents, are far shorter than 4 GiB")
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

    const V1: FormatVersion = FormatVersion::DatabaseOnly;
    const V2: FormatVersion = FormatVersion::WithDocuments;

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
        let sealed = seal(V1, &f.keyfile, &manifest, DB, &f.key);

        let (keyfile, version) = parse_header(&sealed).unwrap();
        assert_eq!(keyfile, f.keyfile);
        assert_eq!(version, V1);
        assert_eq!(HEADER_LEN, 202);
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
            let sealed = seal(V1, &f.keyfile, &manifest, b"", &f.key);
            let (opened, db) = open(&sealed, &f.key).unwrap();
            assert_eq!(opened, manifest);
            assert!(db.is_empty());
        }
    }

    #[test]
    fn inv_s12_header_is_exactly_the_spec_fields() {
        let f = fixture();
        let sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let first = seal(V1, &f.keyfile, &manifest, DB, &f.key);
        let second = seal(V1, &f.keyfile, &manifest, DB, &f.key);
        assert_ne!(&first[178..202], &second[178..202]);
    }

    #[test]
    fn inv_s12_bad_magic_is_malformed_snapshot() {
        let f = fixture();
        let mut sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let mut sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed[4..6].copy_from_slice(&3u16.to_le_bytes());
        assert!(matches!(
            parse_header(&sealed),
            Err(VaultError::UnsupportedSnapshotVersion(3))
        ));
        assert!(matches!(
            open_body(&sealed, &f.key),
            Err(VaultError::UnsupportedSnapshotVersion(3))
        ));
    }

    #[test]
    fn inv_s12_flipped_header_byte_rejected() {
        let f = fixture();
        let sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
            let sealed = seal(V1, &f.keyfile, &manifest, DB, &f.key);
            assert!(matches!(
                open(&sealed, &f.key),
                Err(VaultError::SnapshotDigestMismatch)
            ));
        }
    }

    #[test]
    fn inv_s12_every_truncation_up_to_the_header_is_malformed() {
        let f = fixture();
        let sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let mut sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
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
        let sealed = seal_body(V1, &f.keyfile, &body, &f.key);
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
        let sealed = seal_body(V1, &f.keyfile, &body, &f.key);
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
        let sealed = seal(V1, &f.keyfile, &manifest, DB, &f.key);
        assert!(matches!(
            open(&sealed, &f.key),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    #[test]
    fn inv_s12_header_with_invalid_argon2_params_is_malformed() {
        let f = fixture();
        let mut sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
        sealed[22..26].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            parse_header(&sealed),
            Err(VaultError::MalformedSnapshot)
        ));
    }

    fn v2_fixture() -> (Fixture, Vec<u8>) {
        let f = fixture();
        let sealed = seal(V2, &f.keyfile, &manifest_for(DB), DB, &f.key);
        (f, sealed)
    }

    #[test]
    fn inv_s12_version_2_puts_the_body_length_between_header_and_body() {
        let (f, sealed) = v2_fixture();
        let body_len = u64::from_le_bytes(sealed[202..210].try_into().unwrap());

        assert_eq!(&sealed[4..6], &2u16.to_le_bytes());
        assert_eq!(parse_header(&sealed).unwrap(), (f.keyfile.clone(), V2));
        assert_eq!(body_len as usize, sealed.len() - 210);
        let (manifest, db) = open(&sealed, &f.key).unwrap();
        assert_eq!(manifest, manifest_for(DB));
        assert_eq!(db.as_slice(), DB);
    }

    #[test]
    fn inv_s12_version_2_manifest_returns_the_listed_addresses() {
        let f = fixture();
        let manifest = SnapshotManifest {
            blob_addresses: vec![[7; BLOB_ADDRESS_LEN], [3; BLOB_ADDRESS_LEN]],
            ..manifest_for(DB)
        };
        let sealed = seal(V2, &f.keyfile, &manifest, DB, &f.key);
        assert_eq!(open(&sealed, &f.key).unwrap().0, manifest);
    }

    #[test]
    fn inv_s12_changing_only_the_version_number_is_tampered() {
        let f = fixture();
        for (from, to) in [(V1, V2), (V2, V1)] {
            let mut sealed = seal(from, &f.keyfile, &manifest_for(DB), DB, &f.key);
            sealed[4..6].copy_from_slice(&to.number().to_le_bytes());
            assert!(matches!(
                open(&sealed, &f.key),
                Err(VaultError::SnapshotTampered)
            ));
        }
    }

    #[test]
    fn inv_s12_version_2_cut_before_one_whole_tag_is_malformed_and_later_is_tampered() {
        let (f, sealed) = v2_fixture();
        let first_whole_tag = HEADER_LEN + BODY_LENGTH_LEN + TAG_LEN;
        for len in 0..sealed.len() {
            let result = open(&sealed[..len], &f.key);
            if len < first_whole_tag {
                assert!(
                    matches!(result, Err(VaultError::MalformedSnapshot)),
                    "{len} bytes"
                );
            } else {
                assert!(
                    matches!(result, Err(VaultError::SnapshotTampered)),
                    "{len} bytes"
                );
            }
        }
    }

    fn with_argon2(sealed: &[u8], offset: usize, value: u32) -> Vec<u8> {
        let mut changed = sealed.to_vec();
        changed[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        changed
    }

    #[test]
    fn inv_s25_excessive_argon2_memory_is_refused() {
        assert_argon2_limit(22, 1024 * 1024);
    }

    #[test]
    fn inv_s25_excessive_argon2_passes_are_refused() {
        assert_argon2_limit(26, 16);
    }

    #[test]
    fn inv_s25_excessive_argon2_lanes_are_refused() {
        let f = fixture();
        for version in [V1, V2] {
            let sealed = seal(version, &f.keyfile, &manifest_for(DB), DB, &f.key);
            let enough_memory = with_argon2(&sealed, 22, 1024);
            assert_limit_in(&enough_memory, 30, 16);
        }
    }

    fn assert_argon2_limit(offset: usize, limit: u32) {
        let f = fixture();
        for version in [V1, V2] {
            let sealed = seal(version, &f.keyfile, &manifest_for(DB), DB, &f.key);
            assert_limit_in(&sealed, offset, limit);
        }
    }

    fn assert_limit_in(sealed: &[u8], offset: usize, limit: u32) {
        assert!(parse_header(&with_argon2(sealed, offset, limit)).is_ok());
        for excessive in [limit + 1, u32::MAX] {
            assert!(matches!(
                parse_header(&with_argon2(sealed, offset, excessive)),
                Err(VaultError::MalformedSnapshot)
            ));
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn inv_s12_any_single_byte_change_is_a_typed_error(
            index in any::<prop::sample::Index>(),
            mask in 1u8..=255,
        ) {
            let f = fixture();
            let mut sealed = seal(V1, &f.keyfile, &manifest_for(DB), DB, &f.key);
            let at = index.index(sealed.len());
            sealed[at] ^= mask;
            prop_assert!(open(&sealed, &f.key).is_err(), "byte {} changed was accepted", at);
        }
    }
}

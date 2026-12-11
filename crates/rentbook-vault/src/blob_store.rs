//! Encrypted, content-addressed document files under `<profile>/blobs/`.
//!
//! A blob's address is the HMAC-SHA256 of its plaintext, so identical files are stored once. Its
//! file is `[version][24-byte nonce][XChaCha20-Poly1305 ciphertext + tag]`, sealed with the version
//! and the address as associated data, so a file copied over another address fails to open.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use rentbook_core::documents::domain::BlobAddress;
use sha2::Sha256;

use crate::error::VaultError;
use crate::keyfile::replace_file_atomically;
use crate::keys::{BlobAeadKey, BlobHmacKey, MasterKey, NONCE_LEN};

const BLOBS_DIR: &str = "blobs";
const FORMAT_VERSION: u8 = 1;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 1 + NONCE_LEN;

/// Blob access for one unlocked vault. Keys are derived on each call and dropped after it.
pub struct Blobs<'a> {
    profile_dir: &'a Path,
    master: &'a MasterKey,
}

impl<'a> Blobs<'a> {
    pub(crate) fn new(profile_dir: &'a Path, master: &'a MasterKey) -> Self {
        Self {
            profile_dir,
            master,
        }
    }

    /// Encrypts and stores `plaintext`, unless a blob with the same content is already stored.
    pub fn put(&self, plaintext: &[u8]) -> Result<BlobAddress, VaultError> {
        let blobs_key = self.master.blobs_key();
        let address = address_of(&blobs_key.hmac_key(), plaintext)?;
        let path = self.path_of(&address);
        if path.try_exists()? {
            return Ok(address);
        }
        fs::create_dir_all(self.dir())?;
        let sealed = seal(&blobs_key.aead_key(), &address, plaintext);
        replace_file_atomically(&path, &sealed, |_| Ok(()))?;
        Ok(address)
    }

    /// Decrypts a stored blob in memory.
    pub fn read(&self, address: &BlobAddress) -> Result<Vec<u8>, VaultError> {
        let sealed = match fs::read(self.path_of(address)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(VaultError::BlobMissing)
            }
            other => other?,
        };
        open(&self.master.blobs_key().aead_key(), address, &sealed)
    }

    /// Deletes a stored blob; a blob that is already gone counts as deleted.
    pub fn remove(&self, address: &BlobAddress) -> Result<(), VaultError> {
        match fs::remove_file(self.path_of(address)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => Ok(other?),
        }
    }

    fn dir(&self) -> PathBuf {
        self.profile_dir.join(BLOBS_DIR)
    }

    fn path_of(&self, address: &BlobAddress) -> PathBuf {
        self.dir().join(address.as_str())
    }
}

fn address_of(key: &BlobHmacKey, plaintext: &[u8]) -> Result<BlobAddress, VaultError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes())
        .expect("HMAC-SHA256 accepts a 32-byte key");
    mac.update(plaintext);
    let digest: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    BlobAddress::parse(&digest).map_err(|_| VaultError::InvalidBlobAddress)
}

fn associated_data(address: &BlobAddress) -> Vec<u8> {
    [&[FORMAT_VERSION], address.as_str().as_bytes()].concat()
}

fn seal(key: &BlobAeadKey, address: &BlobAddress, plaintext: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = XChaCha20Poly1305::new(key.as_bytes().into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &associated_data(address),
            },
        )
        .expect(
            "a document within the size limit is far below the XChaCha20-Poly1305 length limit",
        );
    [&[FORMAT_VERSION], nonce.as_slice(), &ciphertext].concat()
}

fn open(key: &BlobAeadKey, address: &BlobAddress, sealed: &[u8]) -> Result<Vec<u8>, VaultError> {
    if sealed.len() < HEADER_LEN + TAG_LEN || sealed[0] != FORMAT_VERSION {
        return Err(VaultError::BlobTampered);
    }
    let (nonce, ciphertext) = sealed[1..].split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.as_bytes().into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: &associated_data(address),
            },
        )
        .map_err(|_| VaultError::BlobTampered)
}

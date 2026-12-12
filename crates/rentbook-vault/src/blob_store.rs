//! Encrypted, content-addressed document files under `<profile>/blobs/`.
//!
//! A blob's address is the HMAC-SHA256 of its plaintext, so identical files are stored once. Its
//! file is `[version][24-byte nonce][XChaCha20-Poly1305 ciphertext + tag]`, sealed with the version
//! and the address as associated data, so a file copied over another address fails to open.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use rentbook_core::documents::domain::{BlobAddress, MAX_DOCUMENT_BYTES};
use sha2::Sha256;

use crate::error::VaultError;
use crate::keyfile::replace_file_atomically;
use crate::keys::{BlobAeadKey, BlobHmacKey, MasterKey, NONCE_LEN};

const BLOBS_DIR: &str = "blobs";
const FORMAT_VERSION: u8 = 1;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 1 + NONCE_LEN;

/// The largest file a document within the size limit can have once encrypted.
pub(crate) const MAX_SEALED_BYTES: u64 = MAX_DOCUMENT_BYTES + (HEADER_LEN + TAG_LEN) as u64;

/// The encrypted bytes of one document, exactly as stored.
pub(crate) struct SealedBlob {
    bytes: Vec<u8>,
    #[cfg(test)]
    _held: in_flight::Held,
}

impl SealedBlob {
    /// Allocates `len` bytes at once, so the caller checks `len` first.
    pub(crate) fn read_from(source: &mut impl Read, len: usize) -> io::Result<Self> {
        let mut bytes = vec![0; len];
        source.read_exact(&mut bytes)?;
        Ok(Self {
            bytes,
            #[cfg(test)]
            _held: in_flight::Held::new(len),
        })
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoredBlob {
    Missing,
    Intact,
    Damaged,
}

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

    /// Whether `sealed` decrypts under `address` with this vault's key.
    pub(crate) fn opens(&self, address: &BlobAddress, sealed: &SealedBlob) -> bool {
        open(
            &self.master.blobs_key().aead_key(),
            address,
            sealed.as_bytes(),
        )
        .is_ok()
    }

    /// Reads a stored file as it is, once it has decrypted under its address.
    pub(crate) fn read_sealed(&self, address: &BlobAddress) -> Result<SealedBlob, VaultError> {
        match read_capped(&self.path_of(address)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(VaultError::BlobMissing),
            Err(error) => Err(error.into()),
            Ok(Some(sealed)) if self.opens(address, &sealed) => Ok(sealed),
            Ok(_) => Err(VaultError::BlobTampered),
        }
    }

    /// Looks at the file stored under `address`; one that cannot be read counts as damaged.
    pub(crate) fn inspect(&self, address: &BlobAddress) -> StoredBlob {
        match self.read_sealed(address) {
            Ok(_) => StoredBlob::Intact,
            Err(VaultError::BlobMissing) => StoredBlob::Missing,
            Err(_) => StoredBlob::Damaged,
        }
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.profile_dir.join(BLOBS_DIR)
    }

    pub(crate) fn path_of(&self, address: &BlobAddress) -> PathBuf {
        self.dir().join(address.as_str())
    }
}

fn address_of(key: &BlobHmacKey, plaintext: &[u8]) -> Result<BlobAddress, VaultError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes())
        .expect("HMAC-SHA256 accepts a 32-byte key");
    mac.update(plaintext);
    address_from_bytes(&mac.finalize().into_bytes().into())
}

pub(crate) fn address_from_bytes(digest: &[u8; 32]) -> Result<BlobAddress, VaultError> {
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    BlobAddress::parse(&hex).map_err(|_| VaultError::InvalidBlobAddress)
}

pub(crate) fn address_to_bytes(address: &BlobAddress) -> [u8; 32] {
    let hex = address.as_str();
    std::array::from_fn(|i| {
        u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
            .expect("a blob address is always 64 hex digits")
    })
}

/// `None` when the file is larger than any stored document can be.
fn read_capped(path: &Path) -> io::Result<Option<SealedBlob>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len > MAX_SEALED_BYTES {
        return Ok(None);
    }
    SealedBlob::read_from(&mut file, len as usize).map(Some)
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

/// Counts the encrypted document bytes held at once on the current thread.
#[cfg(test)]
pub(crate) mod in_flight {
    use std::cell::Cell;

    thread_local! {
        static NOW: Cell<usize> = const { Cell::new(0) };
        static PEAK: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) struct Held(usize);

    impl Held {
        pub(super) fn new(len: usize) -> Self {
            NOW.set(NOW.get() + len);
            PEAK.set(PEAK.get().max(NOW.get()));
            Self(len)
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            NOW.set(NOW.get() - self.0);
        }
    }

    pub(crate) fn peak() -> usize {
        PEAK.get()
    }

    pub(crate) fn reset_peak() {
        PEAK.set(NOW.get());
    }
}

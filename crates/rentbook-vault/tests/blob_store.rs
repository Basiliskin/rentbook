use std::fs;
use std::path::{Path, PathBuf};

use rentbook_core::documents::domain::BlobAddress;
use rentbook_core::shared::Currency;
use rentbook_vault::{begin_setup, confirm_setup, Argon2Params, UnlockedVault, VaultError};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const ORIGINAL_NAME: &str = "invented-lease-17-maple-court.pdf";
const LEASE_PDF: &[u8] =
    b"%PDF-1.7 invented lease between Example Owner and Example Tenant, 17 Maple Court";
const RECEIPT_PNG: &[u8] = b"\x89PNG\r\n\x1a\n invented receipt for October rent";

fn set_up() -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup(&pending, &words).unwrap();
    (dir, vault)
}

fn put(vault: &mut UnlockedVault, plaintext: &[u8]) -> BlobAddress {
    vault.store_parts().1.put(plaintext).unwrap()
}

fn read(vault: &mut UnlockedVault, address: &BlobAddress) -> Result<Vec<u8>, VaultError> {
    vault.store_parts().1.read(address)
}

fn blob_path(profile: &Path, address: &BlobAddress) -> PathBuf {
    profile.join("blobs").join(address.as_str())
}

fn blob_file_names(profile: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(profile.join("blobs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files_under(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn put_then_read_returns_the_same_bytes() {
    let (_dir, mut vault) = set_up();
    let address = put(&mut vault, LEASE_PDF);
    assert_eq!(read(&mut vault, &address).unwrap(), LEASE_PDF);
}

#[test]
fn inv_s19_same_bytes_twice_store_one_blob() {
    let (dir, mut vault) = set_up();
    let first = put(&mut vault, LEASE_PDF);
    let sealed_before = fs::read(blob_path(dir.path(), &first)).unwrap();
    let second = put(&mut vault, LEASE_PDF);

    assert_eq!(first, second);
    assert_eq!(blob_file_names(dir.path()), vec![first.as_str().to_owned()]);
    assert_eq!(
        fs::read(blob_path(dir.path(), &first)).unwrap(),
        sealed_before
    );
}

#[test]
fn inv_s20_tampered_swapped_or_wrong_key_blob_is_rejected() {
    let (dir, mut vault) = set_up();
    let lease = put(&mut vault, LEASE_PDF);
    let receipt = put(&mut vault, RECEIPT_PNG);

    let receipt_file = blob_path(dir.path(), &receipt);
    let original_receipt = fs::read(&receipt_file).unwrap();
    let mut flipped = original_receipt.clone();
    *flipped.last_mut().unwrap() ^= 0x01;
    fs::write(&receipt_file, &flipped).unwrap();
    assert!(matches!(
        read(&mut vault, &receipt),
        Err(VaultError::BlobTampered)
    ));

    fs::copy(blob_path(dir.path(), &lease), &receipt_file).unwrap();
    assert!(matches!(
        read(&mut vault, &receipt),
        Err(VaultError::BlobTampered)
    ));

    let (other_dir, mut other_vault) = set_up();
    fs::create_dir_all(other_dir.path().join("blobs")).unwrap();
    fs::copy(
        blob_path(dir.path(), &lease),
        blob_path(other_dir.path(), &lease),
    )
    .unwrap();
    assert!(matches!(
        read(&mut other_vault, &lease),
        Err(VaultError::BlobTampered)
    ));
}

#[test]
fn inv_s20_each_blob_gets_its_own_random_nonce() {
    let (dir, mut vault) = set_up();
    let lease = fs::read(blob_path(dir.path(), &put(&mut vault, LEASE_PDF))).unwrap();
    let receipt = fs::read(blob_path(dir.path(), &put(&mut vault, RECEIPT_PNG))).unwrap();
    assert_eq!(lease[0], 1);
    assert_ne!(lease[1..25], receipt[1..25]);
}

#[test]
fn inv_s20_short_or_unknown_version_blob_is_tampered_not_a_panic() {
    let (dir, mut vault) = set_up();
    let address = put(&mut vault, LEASE_PDF);
    let file = blob_path(dir.path(), &address);
    let sealed = fs::read(&file).unwrap();

    for truncated in [0, 1, 25, 1 + 24 + 15] {
        fs::write(&file, &sealed[..truncated]).unwrap();
        assert!(matches!(
            read(&mut vault, &address),
            Err(VaultError::BlobTampered)
        ));
    }

    let mut wrong_version = sealed;
    wrong_version[0] = 2;
    fs::write(&file, &wrong_version).unwrap();
    assert!(matches!(
        read(&mut vault, &address),
        Err(VaultError::BlobTampered)
    ));
}

#[test]
fn inv_s21_no_plaintext_on_disk() {
    let (dir, mut vault) = set_up();
    let document = [LEASE_PDF, ORIGINAL_NAME.as_bytes()].concat();
    let address = put(&mut vault, &document);
    drop(vault);

    for path in files_under(dir.path()) {
        let bytes = fs::read(&path).unwrap();
        assert!(!contains(&bytes, LEASE_PDF), "{path:?} holds the plaintext");
        assert!(
            !contains(&bytes, ORIGINAL_NAME.as_bytes()),
            "{path:?} holds the file name"
        );
    }
    assert_eq!(
        blob_file_names(dir.path()),
        vec![address.as_str().to_owned()]
    );
}

#[test]
fn remove_is_idempotent_and_a_removed_blob_reads_as_missing() {
    let (dir, mut vault) = set_up();
    let address = put(&mut vault, LEASE_PDF);
    let blobs = vault.store_parts().1;

    blobs.remove(&address).unwrap();
    blobs.remove(&address).unwrap();

    assert!(!blob_path(dir.path(), &address).exists());
    assert!(matches!(blobs.read(&address), Err(VaultError::BlobMissing)));
}

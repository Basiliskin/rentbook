use std::fs;
use std::path::{Path, PathBuf};

use rentbook_core::documents::domain::{BlobAddress, MAX_DOCUMENT_BYTES};
use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup, import_with_password, Argon2Params, UnlockedVault, VaultError,
};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;

fn set_up() -> (TempDir, UnlockedVault) {
    let profile = tempfile::tempdir().unwrap();
    let pending = begin_setup(
        profile.path(),
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup(&pending, &words).unwrap();
    (profile, vault)
}

fn entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn inv_s13_export_leaves_no_temp_files() {
    let (profile, vault) = set_up();
    let out = tempfile::tempdir().unwrap();

    let outcome = vault
        .export_to(&out.path().join("rentbook.export"), CREATED_AT, &[])
        .unwrap();

    assert!(outcome.left_out.is_empty());
    assert_eq!(
        entry_names(profile.path()),
        ["rentbook.db", "rentbook.keyfile"]
    );
    assert_eq!(entry_names(out.path()), ["rentbook.export"]);
}

#[test]
fn inv_s13_failed_export_leaves_no_temp_files() {
    let (profile, vault) = set_up();
    let out = tempfile::tempdir().unwrap();
    let target = out.path().join("missing-folder").join("rentbook.export");

    let result = vault.export_to(&target, CREATED_AT, &[]);

    assert!(matches!(result, Err(VaultError::Io(_))));
    assert_eq!(
        entry_names(profile.path()),
        ["rentbook.db", "rentbook.keyfile"]
    );
    assert!(entry_names(out.path()).is_empty());
}

const LEASE: &[u8] = b"%PDF-1.7 invented lease for 17 Maple Court";
const RECEIPT: &[u8] = b"\x89PNG\r\n\x1a\n invented receipt for October rent";
const NOTE: &[u8] = b"invented note";

fn store(vault: &mut UnlockedVault, contents: &[&[u8]]) -> Vec<BlobAddress> {
    let (_, blobs) = vault.store_parts();
    contents.iter().map(|c| blobs.put(c).unwrap()).collect()
}

fn stored_file(profile: &Path, address: &BlobAddress) -> PathBuf {
    profile.join("blobs").join(address.as_str())
}

/// Every file in the blobs folder of a fresh profile after importing `file`.
fn imported_blobs(file: &Path) -> Vec<(String, Vec<u8>)> {
    let target = tempfile::tempdir().unwrap();
    import_with_password(target.path(), file, PASSWORD).unwrap();
    let dir = target.path().join("blobs");
    if !dir.exists() {
        return Vec::new();
    }
    entry_names(&dir)
        .into_iter()
        .map(|name| {
            let bytes = fs::read(dir.join(&name)).unwrap();
            (name, bytes)
        })
        .collect()
}

fn stored_blobs(profile: &Path, addresses: &[&BlobAddress]) -> Vec<(String, Vec<u8>)> {
    let mut blobs: Vec<_> = addresses
        .iter()
        .map(|address| {
            let bytes = fs::read(stored_file(profile, address)).unwrap();
            (address.as_str().to_owned(), bytes)
        })
        .collect();
    blobs.sort();
    blobs
}

#[test]
fn inv_s22_listed_documents_are_carried_byte_for_byte_and_stray_files_are_not() {
    let (profile, mut vault) = set_up();
    let addresses = store(&mut vault, &[LEASE, RECEIPT, NOTE]);
    let stray = store(&mut vault, &[b"invented file no record points to"]);
    fs::write(profile.path().join("blobs").join("notes.txt"), b"stray").unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("rentbook.export");

    let outcome = vault.export_to(&file, CREATED_AT, &addresses).unwrap();

    assert!(outcome.left_out.is_empty());
    assert_eq!(
        imported_blobs(&file),
        stored_blobs(profile.path(), &addresses.iter().collect::<Vec<_>>())
    );
    let exported = fs::read(&file).unwrap();
    let stray_bytes = fs::read(stored_file(profile.path(), &stray[0])).unwrap();
    assert!(!exported
        .windows(stray_bytes.len())
        .any(|window| window == stray_bytes));
}

#[test]
fn inv_s22_a_repeated_address_is_written_once() {
    let (profile, mut vault) = set_up();
    let addresses = store(&mut vault, &[LEASE, RECEIPT]);
    let [lease, receipt] = addresses.as_slice() else {
        unreachable!()
    };
    let gone = BlobAddress::parse(&"9".repeat(64)).unwrap();
    let out = tempfile::tempdir().unwrap();
    let once = out.path().join("once.export");
    let repeated = out.path().join("repeated.export");

    let first = vault.export_to(&once, CREATED_AT, &addresses).unwrap();
    let second = vault
        .export_to(
            &repeated,
            CREATED_AT,
            &[lease, &gone, receipt, lease, &gone, receipt].map(Clone::clone),
        )
        .unwrap();

    assert!(first.left_out.is_empty());
    assert_eq!(second.left_out, [gone]);
    assert_eq!(
        fs::metadata(&once).unwrap().len(),
        fs::metadata(&repeated).unwrap().len()
    );
    assert_eq!(
        imported_blobs(&repeated),
        stored_blobs(profile.path(), &[lease, receipt])
    );
}

fn assert_left_out(spoil: impl Fn(&Path)) {
    let (profile, mut vault) = set_up();
    let addresses = store(&mut vault, &[LEASE, RECEIPT, NOTE]);
    spoil(&stored_file(profile.path(), &addresses[1]));
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("rentbook.export");

    let outcome = vault.export_to(&file, CREATED_AT, &addresses).unwrap();

    assert_eq!(outcome.left_out, [addresses[1].clone()]);
    assert_eq!(
        imported_blobs(&file),
        stored_blobs(profile.path(), &[&addresses[0], &addresses[2]])
    );
}

#[test]
fn inv_s22_a_missing_file_is_left_out() {
    assert_left_out(|path| fs::remove_file(path).unwrap());
}

#[test]
fn inv_s22_a_damaged_file_is_left_out() {
    assert_left_out(|path| {
        let mut bytes = fs::read(path).unwrap();
        bytes[30] ^= 0x01;
        fs::write(path, bytes).unwrap();
    });
    assert_left_out(|path| fs::write(path, b"").unwrap());
}

#[test]
fn inv_s22_an_oversized_file_is_left_out() {
    assert_left_out(|path| fs::write(path, vec![0; MAX_DOCUMENT_BYTES as usize + 42]).unwrap());
}

#[test]
fn inv_s22_an_unreadable_file_is_left_out() {
    assert_left_out(|path| {
        fs::remove_file(path).unwrap();
        fs::create_dir(path).unwrap();
    });
    #[cfg(unix)]
    assert_left_out(|path| {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    });
}

#[test]
fn inv_s22_an_export_with_every_document_left_out_still_imports() {
    let (profile, mut vault) = set_up();
    let addresses = store(&mut vault, &[LEASE, RECEIPT]);
    fs::remove_dir_all(profile.path().join("blobs")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("rentbook.export");

    let outcome = vault.export_to(&file, CREATED_AT, &addresses).unwrap();

    assert_eq!(outcome.left_out, addresses);
    assert!(imported_blobs(&file).is_empty());
}

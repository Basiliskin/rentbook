use std::fs;

use proptest::prelude::*;
use rentbook_vault::{Argon2Params, Keyfile, MasterKey, RecoveryKey, VaultError};

const PASSWORD: &str = "invented-password-for-tests";
const VERSION_OFFSET: usize = 4;
const T_COST_OFFSET: usize = 26;
const PASSWORD_CIPHERTEXT_OFFSET: usize = 58;

fn sealed() -> (Keyfile, RecoveryKey) {
    let rk = RecoveryKey::generate();
    let keyfile = Keyfile::seal(
        &MasterKey::generate(),
        PASSWORD,
        &rk,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    (keyfile, rk)
}

#[test]
fn inv_s3_empty_input_is_malformed() {
    assert!(matches!(
        Keyfile::parse(&[]),
        Err(VaultError::MalformedKeyfile)
    ));
}

#[test]
fn inv_s3_keyfile_truncated_by_one_byte_is_malformed() {
    let bytes = sealed().0.to_bytes();
    assert!(matches!(
        Keyfile::parse(&bytes[..bytes.len() - 1]),
        Err(VaultError::MalformedKeyfile)
    ));
}

#[test]
fn inv_s3_trailing_bytes_are_malformed() {
    let bytes = [sealed().0.to_bytes().as_slice(), &[0]].concat();
    assert!(matches!(
        Keyfile::parse(&bytes),
        Err(VaultError::MalformedKeyfile)
    ));
}

#[test]
fn inv_s3_wrong_magic_is_malformed() {
    let mut bytes = sealed().0.to_bytes();
    bytes[0] = b'X';
    assert!(matches!(
        Keyfile::parse(&bytes),
        Err(VaultError::MalformedKeyfile)
    ));
}

#[test]
fn inv_s3_unknown_version_is_unsupported() {
    let mut bytes = sealed().0.to_bytes();
    bytes[VERSION_OFFSET..VERSION_OFFSET + 2].copy_from_slice(&2u16.to_le_bytes());
    assert!(matches!(
        Keyfile::parse(&bytes),
        Err(VaultError::UnsupportedKeyfileVersion(2))
    ));
}

#[test]
fn inv_s3_impossible_argon2_params_are_malformed_not_a_wrong_password() {
    let mut bytes = sealed().0.to_bytes();
    bytes[T_COST_OFFSET..T_COST_OFFSET + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        Keyfile::parse(&bytes),
        Err(VaultError::MalformedKeyfile)
    ));
}

#[test]
fn inv_s7_wrong_password_and_wrong_recovery_key_are_reported_as_such() {
    let (keyfile, _) = sealed();
    assert!(matches!(
        keyfile.open_with_password("invented-wrong-password"),
        Err(VaultError::WrongPassword)
    ));
    assert!(matches!(
        keyfile.open_with_recovery_key(&RecoveryKey::generate()),
        Err(VaultError::WrongRecoveryKey)
    ));
}

#[test]
fn damaged_password_wrap_still_opens_with_the_recovery_key() {
    let (keyfile, rk) = sealed();
    let mut bytes = keyfile.to_bytes();
    bytes[PASSWORD_CIPHERTEXT_OFFSET] ^= 0x01;
    let damaged = Keyfile::parse(&bytes).unwrap();
    assert!(matches!(
        damaged.open_with_password(PASSWORD),
        Err(VaultError::WrongPassword)
    ));
    assert!(damaged.open_with_recovery_key(&rk).is_ok());
}

#[test]
fn inv_s3_successful_write_replaces_the_keyfile_and_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rentbook.keyfile");
    let (first, _) = sealed();
    let (second, _) = sealed();

    first.write_atomic(&path).unwrap();
    second.write_atomic(&path).unwrap();

    assert_eq!(Keyfile::parse(&fs::read(&path).unwrap()).unwrap(), second);
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["rentbook.keyfile"]);
}

#[test]
fn inv_s9_changed_password_opens_and_old_password_is_rejected() {
    let (keyfile, rk) = sealed();
    let mk = keyfile.open_with_password(PASSWORD).unwrap();
    let changed = keyfile
        .with_new_password(
            &mk,
            "invented-new-password",
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
    assert!(changed.open_with_password("invented-new-password").is_ok());
    assert!(matches!(
        changed.open_with_password(PASSWORD),
        Err(VaultError::WrongPassword)
    ));
    assert!(changed.open_with_recovery_key(&rk).is_ok());
}

#[test]
fn inv_s3_every_truncation_length_is_malformed() {
    let bytes = sealed().0.to_bytes();
    for cut in 0..bytes.len() {
        assert!(
            matches!(
                Keyfile::parse(&bytes[..cut]),
                Err(VaultError::MalformedKeyfile)
            ),
            "cut at {cut}"
        );
    }
}

proptest! {
    #[test]
    fn inv_s3_any_strict_prefix_is_malformed_and_never_a_panic(cut in 0usize..178) {
        let bytes = sealed().0.to_bytes();
        prop_assert!(matches!(Keyfile::parse(&bytes[..cut]), Err(VaultError::MalformedKeyfile)));
    }

    #[test]
    fn parse_never_panics_on_arbitrary_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        let _ = Keyfile::parse(&bytes);
    }
}

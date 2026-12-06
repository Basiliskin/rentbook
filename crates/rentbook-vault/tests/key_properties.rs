use proptest::prelude::*;
use rentbook_vault::{
    derive_password_kek, unwrap_master_key, wrap_master_key, Argon2Params, MasterKey, PasswordSalt,
    RecoveryKey, VaultError, WrappedKey,
};

fn from_hex(hex: &str) -> [u8; 32] {
    std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
}

fn phrase(key: &RecoveryKey) -> String {
    key.to_words().join(" ")
}

const BIP39_256_BIT_VECTORS: &[(&str, &str)] = &[
    (
        "0000000000000000000000000000000000000000000000000000000000000000",
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art",
    ),
    (
        "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
        "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title",
    ),
    (
        "8080808080808080808080808080808080808080808080808080808080808080",
        "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless",
    ),
    (
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote",
    ),
    (
        "68a79eaca2324873eacc50cb9c6eca8cc68ea5d936f98787c60c7ebc74e6ce7c",
        "hamster diagram private dutch cause delay private meat slide toddler razor book happy fancy gospel tennis maple dilemma loan word shrug inflict delay length",
    ),
];

#[test]
fn inv_s2_recovery_words_match_official_bip39_vectors() {
    for (entropy, words) in BIP39_256_BIT_VECTORS {
        let key = RecoveryKey::from_bytes(from_hex(entropy));
        assert_eq!(phrase(&key), *words);
        assert_eq!(phrase(&RecoveryKey::from_words(words).unwrap()), *words);
    }
}

#[test]
fn inv_s2_all_zero_entropy_is_abandon_times_23_then_art() {
    let words = RecoveryKey::from_bytes([0; 32]).to_words();
    assert!(words[..23].iter().all(|w| w == "abandon"));
    assert_eq!(words[23], "art");
}

#[test]
fn inv_s2_from_words_ignores_case_and_extra_whitespace() {
    let messy = format!("  ABANDON\t{} \n Art  ", "abandon  ".repeat(22));
    let key = RecoveryKey::from_words(&messy).unwrap();
    assert_eq!(phrase(&key), BIP39_256_BIT_VECTORS[0].1);
}

#[test]
fn inv_s2_wrong_word_count_is_reported() {
    let words: Vec<&str> = BIP39_256_BIT_VECTORS[0].1.split(' ').collect();
    assert!(matches!(
        RecoveryKey::from_words(&words[..23].join(" ")),
        Err(VaultError::WrongWordCount(23))
    ));
    let twenty_five = format!("{} abandon", words.join(" "));
    assert!(matches!(
        RecoveryKey::from_words(&twenty_five),
        Err(VaultError::WrongWordCount(25))
    ));
}

#[test]
fn inv_s2_unknown_word_is_reported_with_its_position() {
    let mut words: Vec<&str> = BIP39_256_BIT_VECTORS[0].1.split(' ').collect();
    words[4] = "landlord";
    assert!(matches!(
        RecoveryKey::from_words(&words.join(" ")),
        Err(VaultError::UnknownRecoveryWord { position: 5 })
    ));
}

#[test]
fn inv_s2_valid_words_with_wrong_checksum_are_rejected() {
    let mut words: Vec<&str> = BIP39_256_BIT_VECTORS[0].1.split(' ').collect();
    words[23] = "zoo";
    assert!(matches!(
        RecoveryKey::from_words(&words.join(" ")),
        Err(VaultError::BadRecoveryChecksum)
    ));
}

fn password_kek(password: &str) -> rentbook_vault::PasswordKek {
    derive_password_kek(
        password,
        &PasswordSalt::from_bytes([3; 16]),
        &Argon2Params::insecure_for_tests(),
    )
    .unwrap()
}

#[test]
fn unwrap_with_another_password_is_wrong_password() {
    let wrapped = wrap_master_key(&MasterKey::generate(), &password_kek("invented-one"));
    assert!(matches!(
        unwrap_master_key(&wrapped, &password_kek("invented-two")),
        Err(VaultError::WrongPassword)
    ));
}

#[test]
fn unwrap_with_another_recovery_key_is_wrong_recovery_key() {
    let wrapped = wrap_master_key(&MasterKey::generate(), &RecoveryKey::generate());
    assert!(matches!(
        unwrap_master_key(&wrapped, &RecoveryKey::generate()),
        Err(VaultError::WrongRecoveryKey)
    ));
}

#[test]
fn tampered_wrapped_key_is_rejected() {
    let kek = RecoveryKey::generate();
    let mut bytes = wrap_master_key(&MasterKey::generate(), &kek).to_bytes();
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
    let tampered = WrappedKey::from_bytes(&bytes).unwrap();
    assert!(matches!(
        unwrap_master_key(&tampered, &kek),
        Err(VaultError::WrongRecoveryKey)
    ));
}

#[test]
fn truncated_or_padded_wrapped_key_is_malformed() {
    let bytes = wrap_master_key(&MasterKey::generate(), &RecoveryKey::generate()).to_bytes();
    assert!(matches!(
        WrappedKey::from_bytes(&bytes[..bytes.len() - 1]),
        Err(VaultError::MalformedWrappedKey)
    ));
    assert!(matches!(
        WrappedKey::from_bytes(&[bytes.as_slice(), &[0]].concat()),
        Err(VaultError::MalformedWrappedKey)
    ));
    assert!(matches!(
        WrappedKey::from_bytes(&[]),
        Err(VaultError::MalformedWrappedKey)
    ));
}

#[test]
fn each_wrap_uses_a_fresh_nonce() {
    let mk = MasterKey::generate();
    let kek = RecoveryKey::generate();
    let first = wrap_master_key(&mk, &kek);
    let second = wrap_master_key(&mk, &kek);
    assert_ne!(first.nonce(), second.nonce());
    assert_ne!(first.to_bytes(), second.to_bytes());
}

#[test]
fn wrapped_key_survives_a_byte_round_trip() {
    let kek = RecoveryKey::generate();
    let wrapped = wrap_master_key(&MasterKey::generate(), &kek);
    let restored = WrappedKey::from_bytes(&wrapped.to_bytes()).unwrap();
    assert_eq!(restored, wrapped);
    assert!(unwrap_master_key(&restored, &kek).is_ok());
}

proptest! {
    #[test]
    fn recovery_words_round_trip_any_entropy(entropy in any::<[u8; 32]>()) {
        let words = phrase(&RecoveryKey::from_bytes(entropy));
        let decoded = RecoveryKey::from_words(&words).unwrap();
        prop_assert_eq!(phrase(&decoded), words);
    }

}

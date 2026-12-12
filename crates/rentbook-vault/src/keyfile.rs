//! The keyfile: the only place the master key survives between runs, wrapped twice.
//!
//! Binary layout, format version 1 (178 bytes, integers little-endian):
//!
//! | offset | length | field                                  |
//! |-------:|-------:|----------------------------------------|
//! |      0 |      4 | magic `RBKF`                           |
//! |      4 |      2 | format version (`u16`, currently 1)    |
//! |      6 |     16 | Argon2id salt for the password KEK     |
//! |     22 |      4 | Argon2 memory cost in KiB (`u32`)      |
//! |     26 |      4 | Argon2 passes (`u32`)                  |
//! |     30 |      4 | Argon2 lanes (`u32`)                   |
//! |     34 |     24 | password wrap: XChaCha20 nonce         |
//! |     58 |     48 | password wrap: ciphertext + tag        |
//! |    106 |     24 | recovery wrap: XChaCha20 nonce         |
//! |    130 |     48 | recovery wrap: ciphertext + tag        |
//!
//! Nothing else is stored: no password verifier, no plaintext key, no settings.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use rand_core::{OsRng, RngCore};

use crate::error::VaultError;
use crate::keys::{
    derive_password_kek, unwrap_master_key, wrap_master_key, Argon2Params, MasterKey, PasswordSalt,
    RecoveryKey, WrappedKey, KEY_LEN, SALT_LEN, WRAPPED_LEN,
};

const MAGIC: &[u8; 4] = b"RBKF";
const FORMAT_VERSION: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyfile {
    salt: PasswordSalt,
    argon2_params: Argon2Params,
    password_wrap: WrappedKey,
    recovery_wrap: WrappedKey,
}

impl Keyfile {
    pub fn seal(
        master: &MasterKey,
        password: &str,
        recovery_key: &RecoveryKey,
        params: Argon2Params,
    ) -> Result<Self, VaultError> {
        let (salt, password_wrap) = wrap_for_password(master, password, params)?;
        Ok(Self {
            salt,
            argon2_params: params,
            password_wrap,
            recovery_wrap: wrap_master_key(master, recovery_key),
        })
    }

    /// A copy with a fresh salt and password wrap; the recovery wrap is kept byte-for-byte.
    pub fn with_new_password(
        &self,
        master: &MasterKey,
        new_password: &str,
        params: Argon2Params,
    ) -> Result<Self, VaultError> {
        let (salt, password_wrap) = wrap_for_password(master, new_password, params)?;
        Ok(Self {
            salt,
            argon2_params: params,
            password_wrap,
            recovery_wrap: self.recovery_wrap.clone(),
        })
    }

    pub fn open_with_password(&self, password: &str) -> Result<MasterKey, VaultError> {
        let kek = derive_password_kek(password, &self.salt, &self.argon2_params)?;
        unwrap_master_key(&self.password_wrap, &kek)
    }

    pub fn open_with_recovery_key(
        &self,
        recovery_key: &RecoveryKey,
    ) -> Result<MasterKey, VaultError> {
        unwrap_master_key(&self.recovery_wrap, recovery_key)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let params = &self.argon2_params;
        [
            MAGIC.as_slice(),
            &FORMAT_VERSION.to_le_bytes(),
            self.salt.as_bytes(),
            &params.m_cost_kib.to_le_bytes(),
            &params.t_cost.to_le_bytes(),
            &params.p_cost.to_le_bytes(),
            &self.password_wrap.to_bytes(),
            &self.recovery_wrap.to_bytes(),
        ]
        .concat()
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, VaultError> {
        let mut rest = bytes;
        if take::<4>(&mut rest)? != MAGIC {
            return Err(VaultError::MalformedKeyfile);
        }
        let version = u16::from_le_bytes(*take(&mut rest)?);
        if version != FORMAT_VERSION {
            return Err(VaultError::UnsupportedKeyfileVersion(version));
        }
        let salt = PasswordSalt::from_bytes(*take::<SALT_LEN>(&mut rest)?);
        let argon2_params = Argon2Params {
            m_cost_kib: u32::from_le_bytes(*take(&mut rest)?),
            t_cost: u32::from_le_bytes(*take(&mut rest)?),
            p_cost: u32::from_le_bytes(*take(&mut rest)?),
        };
        let password_wrap = WrappedKey::from_bytes(take::<WRAPPED_LEN>(&mut rest)?)?;
        let recovery_wrap = WrappedKey::from_bytes(take::<WRAPPED_LEN>(&mut rest)?)?;
        if !rest.is_empty() {
            return Err(VaultError::MalformedKeyfile);
        }
        Self::from_parts(salt, argon2_params, password_wrap, recovery_wrap)
    }

    /// Rejects the same Argon2 parameters `parse` rejects, with `MalformedKeyfile`.
    pub(crate) fn from_parts(
        salt: PasswordSalt,
        argon2_params: Argon2Params,
        password_wrap: WrappedKey,
        recovery_wrap: WrappedKey,
    ) -> Result<Self, VaultError> {
        // argon2 0.5.3 computes `p_cost * 8` before its own range check and overflows on
        // large values, so out-of-range parallelism is refused here first.
        if argon2_params.p_cost > argon2::Params::MAX_P_COST {
            return Err(VaultError::MalformedKeyfile);
        }
        argon2::Params::new(
            argon2_params.m_cost_kib,
            argon2_params.t_cost,
            argon2_params.p_cost,
            Some(KEY_LEN),
        )
        .map_err(|_| VaultError::MalformedKeyfile)?;
        Ok(Self {
            salt,
            argon2_params,
            password_wrap,
            recovery_wrap,
        })
    }

    /// Replaces the file at `path` so that it always holds either the complete old keyfile or the complete new one.
    pub fn write_atomic(&self, path: &Path) -> Result<(), VaultError> {
        replace_file_atomically(path, &self.to_bytes(), |_| Ok(()))
    }
}

impl Keyfile {
    pub(crate) fn salt(&self) -> &PasswordSalt {
        &self.salt
    }

    pub(crate) fn argon2_params(&self) -> Argon2Params {
        self.argon2_params
    }

    pub(crate) fn password_wrap(&self) -> &WrappedKey {
        &self.password_wrap
    }

    pub(crate) fn recovery_wrap(&self) -> &WrappedKey {
        &self.recovery_wrap
    }
}

fn wrap_for_password(
    master: &MasterKey,
    password: &str,
    params: Argon2Params,
) -> Result<(PasswordSalt, WrappedKey), VaultError> {
    let salt = PasswordSalt::generate();
    let kek = derive_password_kek(password, &salt, &params)?;
    Ok((salt, wrap_master_key(master, &kek)))
}

fn take<'a, const N: usize>(rest: &mut &'a [u8]) -> Result<&'a [u8; N], VaultError> {
    let (field, tail) = rest
        .split_first_chunk::<N>()
        .ok_or(VaultError::MalformedKeyfile)?;
    *rest = tail;
    Ok(field)
}

pub(crate) fn replace_file_atomically(
    path: &Path,
    bytes: &[u8],
    before_rename: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), VaultError> {
    replace_file_with_writer(path, |file| Ok(file.write_all(bytes)?), before_rename)?;
    Ok(sync_parent_dir(path)?)
}

/// [`replace_file_atomically`] for content that `write` produces piece by piece.
///
/// On an error the file at `path` is unchanged. On success it is complete, but the rename is not
/// yet protected from a power failure: the caller runs [`sync_parent_dir`] and decides what its
/// failure means.
pub(crate) fn replace_file_with_writer(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), VaultError>,
    before_rename: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), VaultError> {
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "keyfile path has no file name")
    })?;
    let temp = parent_dir(path).join(temp_file_name(file_name));
    let written = write_synced_with(&temp, write)
        .and_then(|()| Ok(before_rename(&temp)?))
        .and_then(|()| Ok(fs::rename(&temp, path)?));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn temp_file_name(target: &OsStr) -> String {
    let mut suffix = [0u8; 8];
    OsRng.fill_bytes(&mut suffix);
    let suffix: String = suffix.iter().map(|b| format!("{b:02x}")).collect();
    format!(".{}.tmp-{suffix}", target.to_string_lossy())
}

pub(crate) fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    write_synced_with(path, |file| Ok(file.write_all(bytes)?))
}

fn write_synced_with(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), VaultError>,
) -> Result<(), VaultError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    write(&mut file)?;
    Ok(file.sync_all()?)
}

pub(crate) fn sync_parent_dir(path: &Path) -> io::Result<()> {
    sync_dir(parent_dir(path))
}

/// Without this the rename itself can be lost on power failure, leaving the old keyfile in place.
#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const PASSWORD: &str = "invented-password-for-tests";

    fn sealed(master: &MasterKey, recovery_key: &RecoveryKey) -> Keyfile {
        Keyfile::seal(
            master,
            PASSWORD,
            recovery_key,
            Argon2Params::insecure_for_tests(),
        )
        .unwrap()
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn inv_s3_serialised_keyfile_contains_no_plaintext_secret() {
        let mk = MasterKey::generate();
        let rk = RecoveryKey::generate();
        let keyfile = sealed(&mk, &rk);
        let bytes = keyfile.to_bytes();
        let password_kek =
            derive_password_kek(PASSWORD, &keyfile.salt, &keyfile.argon2_params).unwrap();
        let (db, blobs, backup) = (mk.db_key(), mk.blobs_key(), mk.backup_key());

        let secrets: [(&str, &[u8]); 7] = [
            ("master key", mk.as_bytes()),
            ("password KEK", password_kek.as_bytes()),
            ("recovery key", rk.as_bytes()),
            ("db subkey", db.as_bytes()),
            ("blobs subkey", blobs.as_bytes()),
            ("backup subkey", backup.as_bytes()),
            ("password", PASSWORD.as_bytes()),
        ];
        for (name, secret) in secrets {
            assert!(!contains(&bytes, secret), "keyfile contains the {name}");
        }
    }

    #[test]
    fn inv_s3_keyfile_is_exactly_the_documented_fields() {
        let keyfile = sealed(&MasterKey::generate(), &RecoveryKey::generate());
        let bytes = keyfile.to_bytes();
        assert_eq!(bytes.len(), 178);
        assert_eq!(&bytes[0..4], b"RBKF");
        assert_eq!(&bytes[4..6], &1u16.to_le_bytes());
        assert_eq!(&bytes[6..22], keyfile.salt.as_bytes());
        assert_eq!(&bytes[22..26], &8u32.to_le_bytes());
        assert_eq!(&bytes[26..30], &1u32.to_le_bytes());
        assert_eq!(&bytes[30..34], &1u32.to_le_bytes());
        assert_eq!(&bytes[34..106], keyfile.password_wrap.to_bytes().as_slice());
        assert_eq!(
            &bytes[106..178],
            keyfile.recovery_wrap.to_bytes().as_slice()
        );
    }

    #[test]
    fn inv_s3_write_failing_before_rename_keeps_the_previous_keyfile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rentbook.keyfile");
        let old = sealed(&MasterKey::generate(), &RecoveryKey::generate());
        old.write_atomic(&path).unwrap();
        let new = sealed(&MasterKey::generate(), &RecoveryKey::generate());

        let result = replace_file_atomically(&path, &new.to_bytes(), |_| {
            Err(io::Error::other("simulated crash before rename"))
        });

        assert!(matches!(result, Err(VaultError::Io(_))));
        let on_disk = fs::read(&path).unwrap();
        assert_eq!(on_disk, old.to_bytes());
        assert_eq!(Keyfile::parse(&on_disk).unwrap(), old);
        let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(entries.len(), 1, "the failed temp file was left behind");
    }

    #[test]
    fn inv_s3_temp_file_is_created_beside_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rentbook.keyfile");
        let mut temp_dir = None;
        replace_file_atomically(&path, b"bytes", |temp| {
            temp_dir = temp.parent().map(Path::to_path_buf);
            Ok(())
        })
        .unwrap();
        assert_eq!(temp_dir.as_deref(), Some(dir.path()));
    }

    #[test]
    fn inv_s13_a_write_failing_partway_keeps_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rentbook.export");
        fs::write(&path, b"old export").unwrap();

        let result = replace_file_with_writer(
            &path,
            |file| {
                file.write_all(b"first half")?;
                Err(io::Error::other("simulated full disk").into())
            },
            |_| Ok(()),
        );

        assert!(matches!(result, Err(VaultError::Io(_))));
        assert_eq!(fs::read(&path).unwrap(), b"old export");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn inv_s9_new_password_keeps_the_recovery_wrap_and_replaces_the_salt() {
        let mk = MasterKey::generate();
        let rk = RecoveryKey::generate();
        let original = sealed(&mk, &rk);
        let changed = original
            .with_new_password(
                &mk,
                "invented-new-password",
                Argon2Params::insecure_for_tests(),
            )
            .unwrap();

        assert_eq!(
            changed.recovery_wrap.to_bytes(),
            original.recovery_wrap.to_bytes()
        );
        assert_ne!(changed.salt, original.salt);
        assert_ne!(changed.password_wrap, original.password_wrap);

        let opened = changed.open_with_password("invented-new-password").unwrap();
        assert_eq!(opened.as_bytes(), mk.as_bytes());
        assert!(matches!(
            changed.open_with_password(PASSWORD),
            Err(VaultError::WrongPassword)
        ));
        let recovered = changed.open_with_recovery_key(&rk).unwrap();
        assert_eq!(recovered.as_bytes(), mk.as_bytes());
    }

    #[test]
    fn from_parts_rejects_the_argon2_params_parse_rejects() {
        let keyfile = sealed(&MasterKey::generate(), &RecoveryKey::generate());
        let zero_memory = Argon2Params {
            m_cost_kib: 0,
            ..keyfile.argon2_params
        };
        let result = Keyfile::from_parts(
            keyfile.salt,
            zero_memory,
            keyfile.password_wrap.clone(),
            keyfile.recovery_wrap.clone(),
        );
        assert!(matches!(result, Err(VaultError::MalformedKeyfile)));
    }

    #[test]
    fn inv_s12_from_parts_rejects_parallelism_large_enough_to_overflow_argon2() {
        let keyfile = sealed(&MasterKey::generate(), &RecoveryKey::generate());
        for p_cost in [argon2::Params::MAX_P_COST + 1, 1 << 29, u32::MAX] {
            let result = Keyfile::from_parts(
                keyfile.salt,
                Argon2Params {
                    p_cost,
                    ..keyfile.argon2_params
                },
                keyfile.password_wrap.clone(),
                keyfile.recovery_wrap.clone(),
            );
            assert!(matches!(result, Err(VaultError::MalformedKeyfile)));
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn seal_serialise_parse_open_returns_the_same_master_key(
            rk_bytes in any::<[u8; KEY_LEN]>(),
            password in "[ -~]{1,40}",
        ) {
            let mk = MasterKey::generate();
            let rk = RecoveryKey::from_bytes(rk_bytes);
            let keyfile = Keyfile::seal(&mk, &password, &rk, Argon2Params::insecure_for_tests()).unwrap();
            let parsed = Keyfile::parse(&keyfile.to_bytes()).unwrap();
            prop_assert_eq!(&parsed, &keyfile);
            let by_password = parsed.open_with_password(&password).unwrap();
            prop_assert_eq!(by_password.as_bytes(), mk.as_bytes());
            let by_recovery_key = parsed.open_with_recovery_key(&rk).unwrap();
            prop_assert_eq!(by_recovery_key.as_bytes(), mk.as_bytes());
        }
    }
}

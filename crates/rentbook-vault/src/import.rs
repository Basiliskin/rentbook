//! Restoring an export into an empty profile folder.
//!
//! The whole file is checked before anything is written. Then the documents, the database and the
//! keyfile are put in place in that order, and a failure at any point takes back what was added.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::blob_store::{Blobs, StoredBlob};
use crate::error::VaultError;
use crate::keyfile::{sync_dir, write_synced, Keyfile};
use crate::keys::MasterKey;
use crate::migrations::{supported_version, validate_extra, Migration};
use crate::snapshot::{self, SnapshotDocuments};
use crate::vault::{ensure_empty_profile, temp_name, DATABASE_NAME, KEYFILE_NAME};

const TEMP_PURPOSE: &str = "import";
const DOCUMENT_TEMP_STEM: &str = "rentbook.document";

/// A point in the write pass that has just been completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    DocumentStaged,
    DatabaseStaged,
    DocumentsPlaced,
    DatabasePlaced,
    KeyfilePlaced,
}

pub(crate) fn import(
    dir: &Path,
    file: &Path,
    extra: &[Migration],
    open: impl FnOnce(&Keyfile) -> Result<MasterKey, VaultError>,
) -> Result<(), VaultError> {
    import_observed(dir, file, extra, open, |_| Ok(()))
}

/// [`import`], calling `after` at each completed step; an error from it fails the import there.
fn import_observed(
    dir: &Path,
    file: &Path,
    extra: &[Migration],
    open: impl FnOnce(&Keyfile) -> Result<MasterKey, VaultError>,
    after: impl FnMut(Step) -> io::Result<()>,
) -> Result<(), VaultError> {
    validate_extra(extra)?;
    ensure_empty_profile(dir)?;
    let (keyfile, sealed) = snapshot::read_header(File::open(file)?)?;
    let master = open(&keyfile)?;
    let mut opened = sealed.open(&master.backup_key())?;
    let supported = supported_version(extra);
    if opened.manifest.schema_version > supported {
        return Err(VaultError::SchemaTooNew {
            found: opened.manifest.schema_version,
            supported,
        });
    }
    let blobs = Blobs::new(dir, &master);
    opened.documents.for_each(&blobs, |_, _| Ok(()))?;

    remove_interrupted_import(dir);
    write_profile(
        dir,
        &blobs,
        &mut opened.documents,
        &opened.db,
        &keyfile,
        after,
    )
}

fn write_profile(
    dir: &Path,
    blobs: &Blobs<'_>,
    documents: &mut SnapshotDocuments<File>,
    db: &[u8],
    keyfile: &Keyfile,
    mut after: impl FnMut(Step) -> io::Result<()>,
) -> Result<(), VaultError> {
    let found: Vec<StoredBlob> = documents
        .addresses()
        .iter()
        .map(|address| blobs.inspect(address))
        .collect();
    let mut added = AddedFiles::default();
    added.create_dir(dir)?;

    let mut staged = Vec::new();
    let mut found = found.into_iter();
    documents.for_each(blobs, |address, sealed| {
        let found = found.next().unwrap_or(StoredBlob::Missing);
        if found == StoredBlob::Intact {
            return Ok(());
        }
        let temp = added.temp_path(dir, DOCUMENT_TEMP_STEM);
        write_synced(&temp, sealed.as_bytes())?;
        staged.push((temp, blobs.path_of(address), found));
        Ok(after(Step::DocumentStaged)?)
    })?;
    let staged_db = added.temp_path(dir, DATABASE_NAME);
    write_synced(&staged_db, db)?;
    after(Step::DatabaseStaged)?;

    ensure_empty_profile(dir)?;
    if !staged.is_empty() {
        added.create_dir(&blobs.dir())?;
        for (temp, target, found) in staged {
            fs::rename(&temp, &target)?;
            if found == StoredBlob::Missing {
                added.files.push(target);
            }
        }
        sync_dir(&blobs.dir())?;
    }
    after(Step::DocumentsPlaced)?;

    let db_path = dir.join(DATABASE_NAME);
    fs::rename(&staged_db, &db_path)?;
    added.files.push(db_path);
    after(Step::DatabasePlaced)?;

    let keyfile_path = dir.join(KEYFILE_NAME);
    added.keyfile = Some(keyfile_path.clone());
    keyfile.write_atomic(&keyfile_path)?;
    after(Step::KeyfilePlaced)?;
    added.keep();
    Ok(())
}

/// What an import has put in the profile so far. Dropping it before [`AddedFiles::keep`] removes
/// all of it, the keyfile first: a keyfile without a database could never be unlocked.
#[derive(Default)]
struct AddedFiles {
    dirs: Vec<PathBuf>,
    temps: Vec<PathBuf>,
    files: Vec<PathBuf>,
    keyfile: Option<PathBuf>,
}

impl AddedFiles {
    fn create_dir(&mut self, dir: &Path) -> io::Result<()> {
        if !dir.try_exists()? {
            fs::create_dir_all(dir)?;
            self.dirs.push(dir.to_owned());
        }
        Ok(())
    }

    fn temp_path(&mut self, dir: &Path, stem: &str) -> PathBuf {
        let path = dir.join(temp_name(stem, TEMP_PURPOSE));
        self.temps.push(path.clone());
        path
    }

    fn keep(mut self) {
        self.dirs.clear();
        self.files.clear();
        self.keyfile = None;
    }
}

impl Drop for AddedFiles {
    fn drop(&mut self) {
        for temp in &self.temps {
            let _ = fs::remove_file(temp);
        }
        if let Some(keyfile) = &self.keyfile {
            let _ = fs::remove_file(keyfile);
            if keyfile.is_file() {
                return;
            }
        }
        for file in self.files.iter().rev() {
            let _ = fs::remove_file(file);
        }
        // Refused by the file system when something else is inside, which is then kept.
        for dir in self.dirs.iter().rev() {
            let _ = fs::remove_dir(dir);
        }
    }
}

/// Deletes temporary files an import left in `dir` when the app was stopped halfway. One that
/// cannot be deleted only wastes space, so it does not stop the new import.
fn remove_interrupted_import(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        if is_file && entry.file_name().to_str().is_some_and(is_import_temp) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn is_import_temp(name: &str) -> bool {
    [DOCUMENT_TEMP_STEM, DATABASE_NAME].iter().any(|stem| {
        name.strip_prefix(&format!(".{stem}.{TEMP_PURPOSE}-tmp-"))
            .is_some_and(|suffix| {
                suffix.len() == 16
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use rentbook_core::documents::domain::{BlobAddress, MAX_DOCUMENT_BYTES};
    use rentbook_core::shared::Currency;
    use tempfile::TempDir;

    use super::*;
    use crate::blob_store::{in_flight, SealedBlob};
    use crate::keys::Argon2Params;
    use crate::snapshot::{open_body, parse_header, SnapshotManifest, HEADER_LEN};
    use crate::vault::{
        begin_setup, confirm_setup, import_with_password, import_with_recovery_words,
        unlock_with_password, unlock_with_recovery_words, UnlockedVault,
    };

    const PASSWORD: &str = "invented-password-for-tests";
    const LEASE: &[u8] = b"%PDF-1.7 invented lease for 17 Maple Court";
    const RECEIPT: &[u8] = b"\x89PNG\r\n\x1a\n invented receipt for October rent, paid in full";
    const NOTE: &[u8] = b"invented note";
    const SETUP_LEFTOVER: &str = ".rentbook.db.setup-tmp-0000000000000000";

    struct Export {
        file: PathBuf,
        words: String,
        master: MasterKey,
        keyfile: Keyfile,
        manifest: SnapshotManifest,
        db: Vec<u8>,
        addresses: Vec<BlobAddress>,
        blobs: Vec<Vec<u8>>,
        out: TempDir,
    }

    impl Export {
        fn of(contents: &[&[u8]]) -> Self {
            let profile = tempfile::tempdir().unwrap();
            let out = tempfile::tempdir().unwrap();
            let pending = begin_setup(
                profile.path(),
                Currency::new("ILS").unwrap(),
                PASSWORD,
                Argon2Params::insecure_for_tests(),
            )
            .unwrap();
            let words = pending.recovery_words().join(" ");
            let mut vault = confirm_setup(&pending, &words).unwrap();
            let addresses: Vec<BlobAddress> = contents
                .iter()
                .map(|content| vault.store_parts().1.put(content).unwrap())
                .collect();
            let blobs = addresses
                .iter()
                .map(|a| fs::read(profile.path().join("blobs").join(a.as_str())).unwrap())
                .collect();

            let file = out.path().join("rentbook.export");
            let outcome = vault.export_to(&file, 1_765_000_000, &addresses).unwrap();
            assert!(outcome.left_out.is_empty());
            let bytes = fs::read(&file).unwrap();
            let (keyfile, _) = parse_header(&bytes).unwrap();
            let master = keyfile.open_with_password(PASSWORD).unwrap();
            let (manifest, db) = open_body(&bytes, &master.backup_key()).unwrap();
            Self {
                file,
                words,
                master,
                keyfile,
                manifest,
                db: db.to_vec(),
                addresses,
                blobs,
                out,
            }
        }

        /// The same export with other documents after the body, whatever the manifest lists.
        fn sealed_with(&self, blobs: &[Vec<u8>]) -> Vec<u8> {
            let mut out = Vec::new();
            snapshot::write(
                &mut out,
                &self.keyfile,
                &self.manifest,
                &self.db,
                &self.master.backup_key(),
                blobs
                    .iter()
                    .map(|blob| Ok(SealedBlob::read_from(&mut blob.as_slice(), blob.len())?)),
            )
            .unwrap();
            out
        }

        fn bytes(&self) -> Vec<u8> {
            fs::read(&self.file).unwrap()
        }

        fn documents_offset(&self) -> usize {
            let bytes = self.bytes();
            let body_len = u64::from_le_bytes(bytes[HEADER_LEN..][..8].try_into().unwrap());
            HEADER_LEN + 8 + body_len as usize
        }

        fn rewrite(&self, bytes: &[u8]) -> PathBuf {
            let file = self.out.path().join("changed.export");
            fs::write(&file, bytes).unwrap();
            file
        }

        fn import_failing_at(
            &self,
            dir: &Path,
            failing: Step,
            occurrence: usize,
        ) -> Result<(), VaultError> {
            let mut seen = 0;
            import_observed(
                dir,
                &self.file,
                &[],
                |keyfile| keyfile.open_with_password(PASSWORD),
                |step| {
                    seen += usize::from(step == failing);
                    if step == failing && seen == occurrence {
                        return Err(io::Error::other("invented failure"));
                    }
                    Ok(())
                },
            )
        }

        fn assert_restored(&self, mut vault: UnlockedVault, contents: &[&[u8]]) {
            for (address, content) in self.addresses.iter().zip(contents) {
                assert_eq!(vault.store_parts().1.read(address).unwrap(), *content);
            }
        }
    }

    fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut found = BTreeMap::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
        found
    }

    /// Refused as tampered, with an existing folder unchanged and a missing one not created.
    fn assert_tampered(export: &Export, name: &str, bytes: &[u8]) {
        let file = export.rewrite(bytes);
        let existing = tempfile::tempdir().unwrap();
        let leftover = format!(".{DATABASE_NAME}.import-tmp-0123456789abcdef");
        fs::write(existing.path().join(leftover), b"half-written").unwrap();
        let before = files(existing.path());
        let missing = export.out.path().join("missing");

        for target in [existing.path(), &missing] {
            let result = import_with_password(target, &file, PASSWORD);
            assert!(
                matches!(result, Err(VaultError::SnapshotTampered)),
                "{name}: got {result:?}"
            );
        }
        assert_eq!(files(existing.path()), before, "{name}");
        assert!(!missing.exists(), "{name}");
    }

    #[test]
    fn inv_s14_documents_are_restored_by_password_and_by_recovery_words() {
        let contents = [LEASE, RECEIPT, NOTE];
        let export = Export::of(&contents);
        let by_password = export.out.path().join("by-password");
        let by_words = export.out.path().join("by-words");

        import_with_password(&by_password, &export.file, PASSWORD).unwrap();
        import_with_recovery_words(&by_words, &export.file, &export.words).unwrap();

        for target in [&by_password, &by_words] {
            let restored = files(target);
            assert_eq!(restored.len(), 2 + contents.len());
            assert_eq!(restored[&target.join(DATABASE_NAME)], export.db);
            for (address, blob) in export.addresses.iter().zip(&export.blobs) {
                assert_eq!(
                    &restored[&target.join("blobs").join(address.as_str())],
                    blob
                );
            }
        }
        export.assert_restored(
            unlock_with_password(&by_password, PASSWORD).unwrap(),
            &contents,
        );
        export.assert_restored(
            unlock_with_recovery_words(&by_words, &export.words).unwrap(),
            &contents,
        );
    }

    #[test]
    fn inv_s14_a_version_2_export_without_documents_is_restored() {
        let export = Export::of(&[]);
        let target = tempfile::tempdir().unwrap();

        import_with_password(target.path(), &export.file, PASSWORD).unwrap();

        assert_eq!(files(target.path()).len(), 2);
        unlock_with_password(target.path(), PASSWORD).unwrap();
    }

    #[test]
    fn inv_s12_changed_document_byte_is_tampered() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let bytes = export.bytes();
        let first = export.documents_offset() + 4;
        for at in [first, first + 1, first + 30, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[at] ^= 0x01;
            assert_tampered(&export, &format!("byte {at}"), &changed);
        }
    }

    #[test]
    fn inv_s12_swapped_documents_are_tampered() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let swapped = [export.blobs[1].clone(), export.blobs[0].clone()];
        assert_tampered(&export, "swapped", &export.sealed_with(&swapped));
    }

    #[test]
    fn inv_s12_missing_last_document_is_tampered() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let without_last = export.sealed_with(&export.blobs[..1]);
        assert_tampered(&export, "missing last document", &without_last);
    }

    #[test]
    fn inv_s12_file_cut_inside_the_documents_is_tampered() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let bytes = export.bytes();
        let documents = export.documents_offset();
        for len in [documents, documents + 2, documents + 4, bytes.len() - 1] {
            assert_tampered(&export, &format!("cut to {len}"), &bytes[..len]);
        }
    }

    #[test]
    fn inv_s12_repeated_address_is_tampered() {
        let mut export = Export::of(&[LEASE]);
        export
            .manifest
            .blob_addresses
            .push(export.manifest.blob_addresses[0]);
        let blob = export.blobs[0].clone();
        let repeated = export.sealed_with(&[blob.clone(), blob]);
        assert_tampered(&export, "repeated address", &repeated);
    }

    #[test]
    fn inv_s12_extra_byte_at_the_end_is_tampered() {
        for contents in [&[LEASE, RECEIPT][..], &[]] {
            let export = Export::of(contents);
            let mut bytes = export.bytes();
            bytes.push(0);
            assert_tampered(&export, "extra byte", &bytes);
        }
    }

    #[test]
    fn inv_s12_changed_body_length_is_tampered() {
        let export = Export::of(&[LEASE]);
        let bytes = export.bytes();
        let real = (export.documents_offset() - HEADER_LEN - 8) as u64;
        for len in [0, 15, real - 1, real + 1, bytes.len() as u64, u64::MAX] {
            let mut changed = bytes.clone();
            changed[HEADER_LEN..][..8].copy_from_slice(&len.to_le_bytes());
            assert_tampered(&export, &format!("body length {len}"), &changed);
        }
    }

    #[test]
    fn inv_s12_changed_document_length_is_tampered() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let bytes = export.bytes();
        let at = export.documents_offset();
        let real = export.blobs[0].len() as u32;
        for len in [0, real - 1, real + 1, bytes.len() as u32, u32::MAX] {
            let mut changed = bytes.clone();
            changed[at..][..4].copy_from_slice(&len.to_le_bytes());
            assert_tampered(&export, &format!("document length {len}"), &changed);
        }
    }

    #[test]
    fn inv_s12_document_length_above_the_limit_is_refused_before_it_is_read() {
        let export = Export::of(&[LEASE]);
        let too_long = MAX_DOCUMENT_BYTES as usize + 42;
        let mut blob = export.blobs[0].clone();
        blob.resize(too_long, 0);
        let file = export.rewrite(&export.sealed_with(&[blob]));
        let target = export.out.path().join("missing");
        in_flight::reset_peak();

        let result = import_with_password(&target, &file, PASSWORD);

        assert!(matches!(result, Err(VaultError::SnapshotTampered)));
        assert_eq!(in_flight::peak(), 0);
    }

    #[test]
    fn inv_s15_a_profile_created_during_the_import_is_left_alone() {
        let export = Export::of(&[LEASE]);
        let target = tempfile::tempdir().unwrap();
        let keyfile = target.path().join(KEYFILE_NAME);

        let result = import_observed(
            target.path(),
            &export.file,
            &[],
            |keyfile| keyfile.open_with_password(PASSWORD),
            |step| match step {
                Step::DatabaseStaged => fs::write(&keyfile, b"invented"),
                _ => Ok(()),
            },
        );

        assert!(matches!(result, Err(VaultError::AlreadySetUp)));
        assert_eq!(
            files(target.path()),
            BTreeMap::from([(keyfile, b"invented".to_vec())])
        );
    }

    #[test]
    fn inv_s15_documents_then_database_then_keyfile_are_put_in_place() {
        let export = Export::of(&[LEASE, RECEIPT]);
        let target = tempfile::tempdir().unwrap();
        let dir = target.path();
        let mut seen = Vec::new();

        import_observed(
            dir,
            &export.file,
            &[],
            |keyfile| keyfile.open_with_password(PASSWORD),
            |step| {
                let documents = fs::read_dir(dir.join("blobs")).map_or(0, Iterator::count);
                seen.push((
                    step,
                    documents,
                    dir.join(DATABASE_NAME).exists(),
                    dir.join(KEYFILE_NAME).exists(),
                ));
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(
            seen,
            [
                (Step::DocumentStaged, 0, false, false),
                (Step::DocumentStaged, 0, false, false),
                (Step::DatabaseStaged, 0, false, false),
                (Step::DocumentsPlaced, 2, false, false),
                (Step::DatabasePlaced, 2, true, false),
                (Step::KeyfilePlaced, 2, true, true),
            ]
        );
    }

    #[test]
    fn inv_s23_import_holds_one_document_at_a_time() {
        let large = vec![7u8; 40_000];
        let contents = [LEASE, &large, RECEIPT, NOTE];
        let export = Export::of(&contents);
        let largest = export.blobs.iter().map(Vec::len).max().unwrap();
        let target = tempfile::tempdir().unwrap();
        fs::create_dir(target.path().join("blobs")).unwrap();
        let stored = target
            .path()
            .join("blobs")
            .join(export.addresses[1].as_str());
        fs::write(stored, &export.blobs[1]).unwrap();
        in_flight::reset_peak();

        import_with_password(target.path(), &export.file, PASSWORD).unwrap();

        assert_eq!(in_flight::peak(), largest);
    }

    #[test]
    fn inv_s24_a_failure_at_any_step_leaves_the_profile_as_it_was() {
        let contents = [LEASE, RECEIPT, NOTE];
        let export = Export::of(&contents);
        for (step, occurrence) in [
            (Step::DocumentStaged, 1),
            (Step::DocumentStaged, 2),
            (Step::DatabaseStaged, 1),
            (Step::DocumentsPlaced, 1),
            (Step::DatabasePlaced, 1),
            (Step::KeyfilePlaced, 1),
        ] {
            let existing = tempfile::tempdir().unwrap();
            let kept = existing
                .path()
                .join("blobs")
                .join(export.addresses[0].as_str());
            fs::create_dir(existing.path().join("blobs")).unwrap();
            fs::write(&kept, &export.blobs[0]).unwrap();
            fs::write(existing.path().join(SETUP_LEFTOVER), b"half-built").unwrap();
            let before = files(existing.path());
            let missing = export
                .out
                .path()
                .join(format!("missing-{step:?}-{occurrence}"));

            for target in [existing.path(), &missing] {
                let result = export.import_failing_at(target, step, occurrence);
                assert!(matches!(result, Err(VaultError::Io(_))), "{step:?}");
            }

            assert_eq!(files(existing.path()), before, "{step:?}");
            assert!(!missing.exists(), "{step:?}");
            for target in [existing.path(), &missing] {
                import_with_password(target, &export.file, PASSWORD).unwrap();
                export.assert_restored(unlock_with_password(target, PASSWORD).unwrap(), &contents);
            }
        }
    }

    #[test]
    fn inv_s24_a_keyfile_that_cannot_be_written_takes_the_rest_back() {
        let export = Export::of(&[LEASE]);
        let target = tempfile::tempdir().unwrap();
        let in_the_way = target.path().join(KEYFILE_NAME);

        let result = import_observed(
            target.path(),
            &export.file,
            &[],
            |keyfile| keyfile.open_with_password(PASSWORD),
            |step| match step {
                Step::DatabasePlaced => fs::create_dir(&in_the_way),
                _ => Ok(()),
            },
        );

        assert!(matches!(result, Err(VaultError::Io(_))));
        fs::remove_dir(&in_the_way).unwrap();
        assert!(files(target.path()).is_empty());
        import_with_password(target.path(), &export.file, PASSWORD).unwrap();
    }

    #[test]
    fn inv_s24_a_damaged_stored_document_is_replaced() {
        let contents = [LEASE, RECEIPT];
        let export = Export::of(&contents);
        let target = tempfile::tempdir().unwrap();
        fs::create_dir(target.path().join("blobs")).unwrap();
        let damaged = target
            .path()
            .join("blobs")
            .join(export.addresses[0].as_str());
        let oversized = target
            .path()
            .join("blobs")
            .join(export.addresses[1].as_str());
        fs::write(&damaged, b"invented damage").unwrap();
        fs::write(&oversized, vec![0; MAX_DOCUMENT_BYTES as usize + 42]).unwrap();

        import_with_password(target.path(), &export.file, PASSWORD).unwrap();

        assert_eq!(fs::read(&damaged).unwrap(), export.blobs[0]);
        assert_eq!(fs::read(&oversized).unwrap(), export.blobs[1]);
        export.assert_restored(
            unlock_with_password(target.path(), PASSWORD).unwrap(),
            &contents,
        );
    }

    #[test]
    fn inv_s24_only_leftovers_of_an_import_are_removed() {
        let export = Export::of(&[LEASE]);
        let target = tempfile::tempdir().unwrap();
        let removed = [
            ".rentbook.db.import-tmp-0123456789abcdef",
            ".rentbook.document.import-tmp-fedcba9876543210",
        ];
        let kept = [
            SETUP_LEFTOVER,
            ".rentbook.db.export-tmp-0123456789abcdef",
            ".rentbook.db.import-tmp-0123456789abcde",
            ".rentbook.db.import-tmp-0123456789abcdef0",
            ".rentbook.db.import-tmp-ABCDEF0123456789",
            "rentbook.db.import-tmp-0123456789abcdef",
            ".invented.import-tmp-0123456789abcdef",
            ".DS_Store",
            "invented-notes.txt",
        ];
        for name in removed.iter().chain(&kept) {
            fs::write(target.path().join(name), name).unwrap();
        }
        let same_name_folder = target
            .path()
            .join(".rentbook.db.import-tmp-00000000000000aa");
        fs::create_dir(&same_name_folder).unwrap();

        import_with_password(target.path(), &export.file, PASSWORD).unwrap();

        for name in removed {
            assert!(!target.path().join(name).exists(), "{name} was kept");
        }
        for name in kept {
            assert_eq!(
                fs::read(target.path().join(name)).unwrap(),
                name.as_bytes(),
                "{name} was touched"
            );
        }
        assert!(same_name_folder.is_dir());
    }

    #[test]
    fn inv_s15_a_newer_schema_is_refused_with_documents_too() {
        let mut export = Export::of(&[LEASE]);
        export.manifest.schema_version = 99;
        let file = export.rewrite(&export.sealed_with(&export.blobs));
        let target = export.out.path().join("missing");

        let result = import_with_password(&target, &file, PASSWORD);

        assert!(matches!(
            result,
            Err(VaultError::SchemaTooNew { found: 99, .. })
        ));
        assert!(!target.exists());
    }
}

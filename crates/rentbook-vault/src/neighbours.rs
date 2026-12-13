//! The fixed places beside a data folder that a restore uses, and the lock that guards them.
//!
//! For a data folder `<parent>/<name>` they are `<name>.staging`, `<name>.safety-copy` and the
//! lock file `<name>.lock`, all in `<parent>`, so a folder exchange never crosses a disk.

use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::VaultError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Neighbours {
    pub(crate) parent: PathBuf,
    pub(crate) staging: PathBuf,
    pub(crate) safety_copy: PathBuf,
    pub(crate) lock: PathBuf,
}

impl Neighbours {
    pub(crate) fn of(dir: &Path) -> io::Result<Self> {
        let name = dir.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "data folder path has no name")
        })?;
        let parent = match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let beside = |suffix: &str| {
            let mut neighbour = OsString::from(name);
            neighbour.push(suffix);
            parent.join(neighbour)
        };
        Ok(Self {
            parent: parent.to_owned(),
            staging: beside(".staging"),
            safety_copy: beside(".safety-copy"),
            lock: beside(".lock"),
        })
    }
}

/// The staging folder, the safety copy and the lock file beside `dir`: the places a restore owns,
/// which nothing else may write to or replace.
pub fn places_beside(dir: &Path) -> io::Result<[PathBuf; 3]> {
    let places = Neighbours::of(dir)?;
    Ok([places.staging, places.safety_copy, places.lock])
}

/// Proof that this process alone works on one data folder and its neighbours.
///
/// The lock is held while the value lives and released when it is dropped. The lock file itself is
/// never deleted, so a second process cannot lock a new file of the same name while the first
/// still holds the old one.
#[derive(Debug)]
pub struct ProfileLock {
    dir: PathBuf,
    _file: File,
}

impl ProfileLock {
    /// Fails with [`VaultError::ProfileInUse`] while another holder has the lock for `dir`.
    pub fn acquire(dir: &Path) -> Result<Self, VaultError> {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(Neighbours::of(dir)?.lock)?;
        match file.try_lock() {
            Ok(()) => Ok(Self {
                dir: dir.to_owned(),
                _file: file,
            }),
            Err(TryLockError::WouldBlock) => Err(VaultError::ProfileInUse),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub(crate) fn ensure_for(&self, dir: &Path) -> Result<(), VaultError> {
        if self.dir == dir {
            Ok(())
        } else {
            Err(VaultError::WrongProfileLock)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_sit_beside_the_data_folder() {
        let places = Neighbours::of(Path::new("/invented/app.rentbook.desktop")).unwrap();

        assert_eq!(places.parent, Path::new("/invented"));
        assert_eq!(
            places.staging,
            Path::new("/invented/app.rentbook.desktop.staging")
        );
        assert_eq!(
            places.safety_copy,
            Path::new("/invented/app.rentbook.desktop.safety-copy")
        );
        assert_eq!(
            places.lock,
            Path::new("/invented/app.rentbook.desktop.lock")
        );
    }

    #[test]
    fn a_relative_data_folder_has_its_neighbours_in_the_current_folder() {
        let places = Neighbours::of(Path::new("profile")).unwrap();

        assert_eq!(places.parent, Path::new("."));
        assert_eq!(places.staging, Path::new("./profile.staging"));
    }

    #[test]
    fn a_path_without_a_name_has_no_neighbours() {
        assert!(Neighbours::of(Path::new("/")).is_err());
    }
}

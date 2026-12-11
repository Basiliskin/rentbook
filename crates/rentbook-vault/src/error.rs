use thiserror::Error;

/// Every vault failure. No variant carries key bytes, passwords or recovery words.
#[derive(Debug, Error)]
pub enum VaultError {
    #[error("wrong password")]
    WrongPassword,
    #[error("wrong recovery key")]
    WrongRecoveryKey,
    #[error("expected 24 recovery words, got {0}")]
    WrongWordCount(usize),
    #[error("recovery word {position} is not in the word list")]
    UnknownRecoveryWord { position: usize },
    #[error("recovery words do not pass their checksum")]
    BadRecoveryChecksum,
    #[error("wrapped key has the wrong length")]
    MalformedWrappedKey,
    #[error("the keyfile is damaged or is not a Rentbook keyfile")]
    MalformedKeyfile,
    #[error("keyfile format version {0} is not supported by this version of Rentbook")]
    UnsupportedKeyfileVersion(u16),
    #[error("invalid key derivation parameters: {0}")]
    InvalidKdfParams(String),
    #[error("the database key is wrong or the file is not a Rentbook database")]
    WrongDatabaseKey,
    #[error("database schema version {found} is newer than this version of Rentbook supports ({supported})")]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("migration version {version} must be above every earlier version, with no repeats")]
    InvalidMigrationList { version: i64 },
    #[error("the password must not be empty")]
    EmptyPassword,
    #[error("a vault is already set up in this folder")]
    AlreadySetUp,
    #[error("no vault is set up in this folder yet")]
    NotSetUp,
    #[error("the retyped recovery words do not match the ones shown; nothing was saved")]
    NotConfirmed,
    #[error("this folder holds a database from an unfinished setup; it was left untouched")]
    LeftoverDatabase,
    #[error("the keyfile exists but the database file is missing")]
    MissingDatabase,
    #[error("the stored settings are damaged")]
    CorruptSettings,
    #[error("the file is damaged or is not a Rentbook export")]
    MalformedSnapshot,
    #[error("export format version {0} is not supported by this version of Rentbook")]
    UnsupportedSnapshotVersion(u16),
    #[error("the export was changed after it was written, or does not belong to this key")]
    SnapshotTampered,
    #[error("the database inside the export does not match its recorded size or checksum")]
    SnapshotDigestMismatch,
    #[error("a document's encrypted file is missing")]
    BlobMissing,
    #[error("a document's encrypted file was changed, or does not belong to this vault")]
    BlobTampered,
    #[error("a document's content address is not valid")]
    InvalidBlobAddress,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

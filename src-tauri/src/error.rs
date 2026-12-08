use rentbook_vault::VaultError;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ErrorKind {
    WrongPassword,
    WrongRecoveryKey,
    WrongWordCount,
    UnknownRecoveryWord,
    BadRecoveryChecksum,
    EmptyPassword,
    AlreadySetUp,
    NotSetUp,
    NotConfirmed,
    LeftoverDatabase,
    MissingDatabase,
    DamagedVault,
    SchemaTooNew,
    Storage,
    Locked,
    WrongState,
    InvalidCurrency,
    Internal,
}

/// What the webview sees of a failure: a stable kind to branch on and text to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn locked() -> Self {
        Self::new(ErrorKind::Locked, "the vault is locked")
    }

    pub fn wrong_state(message: &str) -> Self {
        Self::new(ErrorKind::WrongState, message)
    }

    pub fn invalid_currency() -> Self {
        Self::new(
            ErrorKind::InvalidCurrency,
            "choose one of the supported currencies",
        )
    }

    pub fn internal() -> Self {
        Self::new(ErrorKind::Internal, "the request could not be completed")
    }
}

impl From<VaultError> for CommandError {
    fn from(error: VaultError) -> Self {
        let kind = match &error {
            VaultError::WrongPassword => ErrorKind::WrongPassword,
            VaultError::WrongRecoveryKey => ErrorKind::WrongRecoveryKey,
            VaultError::WrongWordCount(_) => ErrorKind::WrongWordCount,
            VaultError::UnknownRecoveryWord { .. } => ErrorKind::UnknownRecoveryWord,
            VaultError::BadRecoveryChecksum => ErrorKind::BadRecoveryChecksum,
            VaultError::EmptyPassword => ErrorKind::EmptyPassword,
            VaultError::AlreadySetUp => ErrorKind::AlreadySetUp,
            VaultError::NotSetUp => ErrorKind::NotSetUp,
            VaultError::NotConfirmed => ErrorKind::NotConfirmed,
            VaultError::LeftoverDatabase => ErrorKind::LeftoverDatabase,
            VaultError::MissingDatabase => ErrorKind::MissingDatabase,
            VaultError::SchemaTooNew { .. } => ErrorKind::SchemaTooNew,
            VaultError::MalformedWrappedKey
            | VaultError::MalformedKeyfile
            | VaultError::UnsupportedKeyfileVersion(_)
            | VaultError::InvalidKdfParams(_)
            | VaultError::WrongDatabaseKey
            | VaultError::InvalidMigrationList { .. }
            | VaultError::CorruptSettings
            | VaultError::MalformedSnapshot
            | VaultError::UnsupportedSnapshotVersion(_)
            | VaultError::SnapshotTampered
            | VaultError::SnapshotDigestMismatch => ErrorKind::DamagedVault,
            VaultError::Io(_) | VaultError::Sqlite(_) => ErrorKind::Storage,
        };
        // I/O and SQLite errors can name file paths, which stay out of the webview.
        let message = match kind {
            ErrorKind::Storage => "the vault files could not be read or written".to_owned(),
            _ => error.to_string(),
        };
        Self::new(kind, message)
    }
}

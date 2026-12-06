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
    #[error("invalid key derivation parameters: {0}")]
    InvalidKdfParams(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

//! The errors the core reports. The messages are shown to the person, so they are written for them
//! (and are the ones MimiDesktop shows).

use thiserror::Error;

/// What can go wrong.
#[derive(Debug, Error)]
pub enum Error {
    /// The master password is wrong, or the file was changed.
    #[error("Invalid Password")]
    InvalidPassword,
    /// The file is not a vault this program can read.
    #[error("Invalid vault format")]
    InvalidFormat,
    /// The file was written by a later version of the program.
    #[error(
        "This vault was created by a newer version of the application. Please upgrade to open it."
    )]
    NewerVersion,
    /// A new master password is too short.
    #[error("Master password must be at least {0} characters")]
    PasswordTooShort(usize),
    /// A new master password is one of the first an attacker would try.
    #[error("That password is too easy to guess: {0}. Choose something less predictable.")]
    Guessable(&'static str),
    /// The vault file was changed by something else after it was opened.
    #[error(
        "The vault file was changed by another program since it was opened, so your last change was not saved. Lock Mimi and unlock it again to load the file as it is now."
    )]
    ChangedOnDisk,
    /// The vault is locked.
    #[error("Vault is locked")]
    Locked,
    /// No secret has this id.
    #[error("Secret not found")]
    NotFound,
    /// The current password given to change the password is wrong.
    #[error("Wrong current password")]
    WrongCurrentPassword,
    /// Anything else, with the words to show.
    #[error("{0}")]
    Message(String),
    /// A file could not be read or written.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// The core's result.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// An error with only a message.
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

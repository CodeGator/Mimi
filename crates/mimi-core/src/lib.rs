//! Mimi's core: everything about the vault that has no window.
//!
//! The vault file, exports and backups are byte-for-byte compatible with MimiDesktop (the Electron
//! version), so the same files open in both. What each module does:
//!
//! - [`crypto`]: key derivation (scrypt, and PBKDF2 for old files) and AES-256-GCM.
//! - [`vault`]: the encrypted vault file: unlock, secrets, change of master password.
//! - [`secret`]: the three kinds of secret (login, note, API key) and their fields.
//! - [`exchange`]: export and import files (logins, notes, API keys), with optional passwords.
//! - [`lastpass`]: reading a LastPass CSV export.
//! - [`merge`]: how imported entries find and merge into existing ones.
//! - [`backup`]: the backup zip.
//! - [`atomic`]: writing a file so that a crash cannot leave half of it.
//! - [`config`]: `config.json` and where the data lives.
//! - [`query`]: search, sort, paging and API key expiry.
//! - [`pairing`]: which browsers may ask for logins.
//! - [`password`]: password strength and the password generator.
//! - [`health`]: the password health report (reused, weak, old, expiring).
//! - [`autofill`]: the messages between the browser extension, its helper and Mimi.
//! - [`lockout`]: the limit on wrong master passwords.

pub mod atomic;
pub mod autofill;
pub mod backup;
pub mod config;
pub mod crypto;
pub mod error;
pub mod exchange;
pub mod health;
pub mod lastpass;
pub mod lockout;
pub mod merge;
pub mod pairing;
pub mod password;
pub mod query;
pub mod secret;
pub mod vault;

pub use error::{Error, Result};

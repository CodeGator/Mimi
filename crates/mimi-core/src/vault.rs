//! The vault: one encrypted file holding every secret.
//!
//! The file is JSON, `{ version, kdf, salt, data }`, with `salt` and `data` in base64.
//!
//! - **Version 2** (written now): the key comes from scrypt. The header's `version`, `kdf` and
//!   `salt` are the additional authenticated data of the encryption, so changing any of them
//!   makes decryption fail.
//! - **Version 1** (old): PBKDF2, no header authentication. It still opens; it is copied to
//!   `<vault>.v1.bak` once and rewritten as version 2.
//!
//! The decrypted text is `{ serializationVersion, secrets: [...] }`.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use crate::atomic;
use crate::crypto::{self, Kdf, Key};
use crate::error::{Error, Result};
#[cfg(test)]
use crate::secret::keys;
use crate::secret::{self, Fields, Kind, SERIALIZATION_VERSION, Secret};
use zeroize::Zeroizing;

/// The version of the file header that is written.
pub const VAULT_VERSION: i64 = 2;
/// The old version, still readable.
pub const LEGACY_VAULT_VERSION: i64 = 1;
/// The fewest characters in a new master password. Not applied when opening an existing vault.
pub const MIN_MASTER_PASSWORD_LENGTH: usize = 12;

/// The header fields bound to the ciphertext.
fn header_aad(version: i64, kdf: Kdf, salt: &[u8]) -> Vec<u8> {
    let Kdf::Scrypt { n, r, p } = kdf else {
        // Only version 2 has this data, and it is always scrypt.
        return Vec::new();
    };
    format!(
        "mimi-vault|{version}|scrypt|{n}|{r}|{p}|{}",
        B64.encode(salt)
    )
    .into_bytes()
}

/// What a vault file's header says, once checked.
struct Header {
    version: i64,
    salt: Vec<u8>,
    data: Vec<u8>,
    kdf: Kdf,
}

/// Reads and checks a vault file's header, without the password: that it is JSON of a version this
/// program reads, with a salt and data that decode and are long enough, and a key derivation within
/// the bounds.
fn parse_header(raw: &[u8]) -> Result<Header> {
    let header: Value = serde_json::from_slice(raw).map_err(|_| Error::InvalidFormat)?;
    let version = header
        .get("version")
        .and_then(Value::as_f64)
        .map_or(1, |f| f as i64);
    if version > VAULT_VERSION {
        return Err(Error::NewerVersion);
    }
    if version != VAULT_VERSION && version != LEGACY_VAULT_VERSION {
        return Err(Error::InvalidFormat);
    }
    let b64 = |k: &str| {
        header
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|s| B64.decode(s).ok())
            .ok_or(Error::InvalidFormat)
    };
    let salt = b64("salt")?;
    let data = b64("data")?;
    if salt.len() != crypto::SALT_LENGTH || data.len() < crypto::IV_LENGTH + crypto::TAG_LENGTH {
        return Err(Error::InvalidFormat);
    }
    let kdf = if version == LEGACY_VAULT_VERSION {
        Kdf::Pbkdf2
    } else {
        let k = header.get("kdf").ok_or(Error::InvalidFormat)?;
        if k.get("name").and_then(Value::as_str) != Some("scrypt") {
            return Err(Error::InvalidFormat);
        }
        let num = |f: &str| k.get(f).and_then(Value::as_u64).ok_or(Error::InvalidFormat);
        Kdf::from_header(num("N")?, num("r")?, num("p")?)?
    };
    Ok(Header {
        version,
        salt,
        data,
        kdf,
    })
}

/// What an unlock did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unlocked {
    /// True if there was no vault and a new one was made.
    pub created: bool,
}

/// What a change of the master password did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordChanged {
    /// A copy of the vault that still opens with the OLD password, and could not be removed. The
    /// person has to delete it. `None`: there is none.
    pub old_copy: Option<PathBuf>,
}

/// What is known of a vault file without its password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    /// The `version` at the top of the file.
    pub version: i64,
}

/// A vault file and, while it is unlocked, its key and secrets.
pub struct Vault {
    path: PathBuf,
    open: Option<Open>,
}

/// What an unlocked vault holds.
struct Open {
    key: Key,
    salt: [u8; crypto::SALT_LENGTH],
    kdf: Kdf,
    secrets: Vec<Secret>,
    /// `serializationVersion` of the payload as last read or written.
    data_version: i64,
    /// A fingerprint of the file as this program last read or wrote it (`None`: there was none).
    /// Before saving, the file must still be that: if another program, a sync tool or another copy
    /// of Mimi changed it, saving would silently throw its changes away, or an older copy back.
    file_seal: Option<[u8; 32]>,
}

impl Vault {
    /// A vault at a path. Nothing is read until [`Vault::unlock`].
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            open: None,
        }
    }

    /// The vault file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the file exists.
    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    /// Whether the vault is unlocked.
    pub fn is_unlocked(&self) -> bool {
        self.open.is_some()
    }

    /// The `version` at the top of the file, readable without the password. `None` if there is no
    /// file or it is not JSON.
    pub fn file_info(&self) -> Option<FileInfo> {
        let text = fs::read_to_string(&self.path).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        let obj = v.as_object()?;
        let version = obj
            .get("version")
            .and_then(Value::as_f64)
            .map_or(1, |f| f as i64);
        Some(FileInfo { version })
    }

    /// Checks that bytes look like a vault file of this program's formats, without the password: a
    /// restore uses it so that a damaged or foreign file cannot replace a working vault. It cannot
    /// tell whether the password opens it.
    ///
    /// # Errors
    /// [`Error::InvalidFormat`] if it is not a vault file, [`Error::NewerVersion`] if a later
    /// version of the program wrote it.
    pub fn check_file_bytes(raw: &[u8]) -> Result<FileInfo> {
        parse_header(raw).map(|h| FileInfo { version: h.version })
    }

    /// The payload's serialization version, known only while unlocked.
    pub fn data_version(&self) -> Option<i64> {
        self.open.as_ref().map(|o| o.data_version)
    }

    /// Unlocks the vault with the master password, or makes a new one if there is no file. This
    /// derives a key, which takes a moment: call it away from the window's thread.
    ///
    /// # Errors
    /// [`Error::InvalidPassword`] for a wrong password, [`Error::InvalidFormat`] or
    /// [`Error::NewerVersion`] for a file this program cannot read, [`Error::PasswordTooShort`]
    /// for a new vault's password, or [`Error::Io`].
    ///
    /// When this fails the vault is locked, whatever stage it failed at: a key and secrets are never
    /// kept for an unlock that was reported as failed (the upgrade of an old file, or the first save
    /// of a new one, can fail after the password has been accepted).
    pub fn unlock(&mut self, password: &str) -> Result<Unlocked> {
        let result = self.unlock_inner(password);
        if result.is_err() {
            self.open = None;
        }
        result
    }

    fn unlock_inner(&mut self, password: &str) -> Result<Unlocked> {
        if password.is_empty() {
            return Err(Error::message("Master password is required"));
        }
        let raw = match fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return self.create(password),
            Err(e) => return Err(e.into()),
        };
        self.open = None;
        let Header {
            version,
            salt,
            data,
            kdf,
        } = parse_header(&raw)?;
        let legacy = version == LEGACY_VAULT_VERSION;
        let aad = (!legacy).then(|| header_aad(version, kdf, &salt));
        let key = crypto::derive_key(password, &salt, kdf)?;
        let plaintext = crypto::decrypt(&key, &data, aad.as_deref())?;
        let mut payload: Value =
            serde_json::from_str(&plaintext).map_err(|_| Error::InvalidFormat)?;
        let data_version = payload
            .get("serializationVersion")
            .and_then(Value::as_i64)
            .unwrap_or(1);
        let secrets: Vec<Secret> = if data_version > SERIALIZATION_VERSION {
            Vec::new()
        } else {
            payload
                .get("secrets")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(Secret::from_json).collect())
                .unwrap_or_default()
        };
        // The secrets have their own copies now.
        secret::wipe_json(&mut payload);
        if data_version > SERIALIZATION_VERSION {
            return Err(Error::NewerVersion);
        }
        let mut salt_array = [0u8; crypto::SALT_LENGTH];
        salt_array.copy_from_slice(&salt);
        self.open = Some(Open {
            key,
            salt: salt_array,
            kdf,
            secrets,
            data_version,
            file_seal: Some(seal(&raw)),
        });
        let needs_rewrite = legacy || data_version < SERIALIZATION_VERSION;
        if legacy {
            // The old file stays: earlier versions cannot open format 2, so this is the way back.
            self.backup_legacy_file()?;
            self.rekey(password)?;
        }
        if needs_rewrite {
            self.persist()?;
        }
        Ok(Unlocked { created: false })
    }

    /// Makes a new, empty vault.
    fn create(&mut self, password: &str) -> Result<Unlocked> {
        require_strong_enough(password)?;
        let salt = crypto::generate_salt();
        let key = crypto::derive_key(password, &salt, Kdf::CURRENT)?;
        self.open = Some(Open {
            key,
            salt,
            kdf: Kdf::CURRENT,
            secrets: Vec::new(),
            data_version: SERIALIZATION_VERSION,
            file_seal: None,
        });
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        self.persist()?;
        Ok(Unlocked { created: true })
    }

    /// Copies a format 1 vault to `<vault>.v1.bak`, once.
    fn backup_legacy_file(&self) -> Result<()> {
        let mut name = self.path.as_os_str().to_owned();
        name.push(".v1.bak");
        let target = PathBuf::from(name);
        if target.exists() {
            return Ok(());
        }
        fs::copy(&self.path, target)?;
        Ok(())
    }

    /// A new salt and key for the current KDF.
    fn rekey(&mut self, password: &str) -> Result<()> {
        let open = self.open.as_mut().ok_or(Error::Locked)?;
        let salt = crypto::generate_salt();
        let key = crypto::derive_key(password, &salt, Kdf::CURRENT)?;
        open.salt = salt;
        open.kdf = Kdf::CURRENT;
        open.key = key;
        Ok(())
    }

    /// Forgets the key and the secrets. The file is not touched.
    pub fn lock(&mut self) {
        self.open = None;
    }

    fn open(&self) -> Result<&Open> {
        self.open.as_ref().ok_or(Error::Locked)
    }

    /// Writes the vault to a temporary file and renames it, so that a crash cannot leave half a
    /// vault.
    fn persist(&mut self) -> Result<()> {
        let open = self.open.as_mut().ok_or(Error::Locked)?;
        let on_disk = match fs::read(&self.path) {
            Ok(bytes) => Some(seal(&bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if on_disk != open.file_seal {
            return Err(Error::ChangedOnDisk);
        }
        let mut tree = json!({
            "serializationVersion": SERIALIZATION_VERSION,
            "secrets": open.secrets.iter().map(Secret::to_json).collect::<Vec<_>>(),
        });
        // The whole vault in plain text, for as short a time as possible, and wiped.
        let payload = Zeroizing::new(tree.to_string());
        secret::wipe_json(&mut tree);
        let aad = header_aad(VAULT_VERSION, open.kdf, &open.salt);
        let data = crypto::encrypt(&open.key, &payload, Some(&aad))?;
        let Kdf::Scrypt { n, r, p } = open.kdf else {
            return Err(Error::InvalidFormat);
        };
        let header = json!({
            "version": VAULT_VERSION,
            "kdf": { "name": "scrypt", "N": n, "r": r, "p": p },
            "salt": B64.encode(open.salt),
            "data": B64.encode(data),
        });
        let text = header.to_string();
        // Flushed before it takes the vault's name: a power cut must not leave an empty vault.
        atomic::write(&self.path, text.as_bytes())?;
        open.file_seal = Some(seal(text.as_bytes()));
        open.data_version = SERIALIZATION_VERSION;
        Ok(())
    }

    /// Every secret.
    ///
    /// # Errors
    /// [`Error::Locked`].
    pub fn secrets(&self) -> Result<&[Secret]> {
        Ok(&self.open()?.secrets)
    }

    /// Adds a secret and saves.
    ///
    /// # Errors
    /// [`Error::Locked`] or [`Error::Io`].
    pub fn create_secret(&mut self, kind: Kind, name: &str, fields: &Fields) -> Result<Secret> {
        let secret = Secret::new(kind, name, fields);
        self.open
            .as_mut()
            .ok_or(Error::Locked)?
            .secrets
            .push(secret.clone());
        if let Err(e) = self.persist() {
            // Not saved, so not there: what is shown must be what the file holds.
            if let Some(open) = self.open.as_mut() {
                open.secrets.pop();
            }
            return Err(e);
        }
        Ok(secret)
    }

    /// Changes a secret's name and fields, and saves.
    ///
    /// # Errors
    /// [`Error::Locked`], [`Error::NotFound`] or [`Error::Io`].
    pub fn update_secret(&mut self, id: &str, name: &str, fields: &Fields) -> Result<Secret> {
        let open = self.open.as_mut().ok_or(Error::Locked)?;
        let secret = open
            .secrets
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let before = secret.clone();
        secret.update(name, fields);
        let updated = secret.clone();
        if let Err(e) = self.persist() {
            if let Some(open) = self.open.as_mut()
                && let Some(shown) = open.secrets.iter_mut().find(|s| s.id == id)
            {
                *shown = before;
            }
            return Err(e);
        }
        Ok(updated)
    }

    /// Removes a secret and saves.
    ///
    /// # Errors
    /// [`Error::Locked`], [`Error::NotFound`] or [`Error::Io`].
    pub fn delete_secret(&mut self, id: &str) -> Result<()> {
        let open = self.open.as_mut().ok_or(Error::Locked)?;
        let at = open
            .secrets
            .iter()
            .position(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        let removed = open.secrets.remove(at);
        if let Err(e) = self.persist() {
            if let Some(open) = self.open.as_mut() {
                let back = at.min(open.secrets.len());
                open.secrets.insert(back, removed);
            }
            return Err(e);
        }
        Ok(())
    }

    /// Removes several secrets with one save. Ids that are not there are skipped.
    ///
    /// # Errors
    /// [`Error::Locked`] or [`Error::Io`].
    pub fn delete_secrets(&mut self, ids: &[String]) -> Result<()> {
        let open = self.open.as_mut().ok_or(Error::Locked)?;
        let before = open.secrets.clone();
        open.secrets.retain(|s| !ids.contains(&s.id));
        if let Err(e) = self.persist() {
            if let Some(open) = self.open.as_mut() {
                open.secrets = before;
            }
            return Err(e);
        }
        Ok(())
    }

    /// Checks a master password against the open vault's key, without touching the file. For
    /// confirming a person before something sensitive leaves the program. This derives a key, which
    /// takes a moment: call it away from the window's thread.
    ///
    /// # Errors
    /// [`Error::InvalidPassword`] if it is wrong, or [`Error::Locked`].
    pub fn verify_master_password(&self, password: &str) -> Result<()> {
        let open = self.open()?;
        let key = crypto::derive_key(password, &open.salt, open.kdf)?;
        let same: bool = key.as_slice().ct_eq(open.key.as_slice()).into();
        if same {
            Ok(())
        } else {
            Err(Error::InvalidPassword)
        }
    }

    /// Re-encrypts the vault under a new master password. Derives keys, which takes a moment.
    ///
    /// # Errors
    /// [`Error::WrongCurrentPassword`], [`Error::PasswordTooShort`], [`Error::Locked`] or
    /// [`Error::Io`]. When this is `Ok` the password has changed, even if
    /// [`PasswordChanged::old_copy`] says a copy could not be removed.
    pub fn change_master_password(&mut self, current: &str, new: &str) -> Result<PasswordChanged> {
        let open = self.open()?;
        let current_key = crypto::derive_key(current, &open.salt, open.kdf)?;
        let same: bool = current_key.as_slice().ct_eq(open.key.as_slice()).into();
        if !same {
            return Err(Error::WrongCurrentPassword);
        }
        require_strong_enough(new)?;
        let before = (open.key.clone(), open.salt, open.kdf);
        self.rekey(new)?;
        if let Err(e) = self.persist() {
            // The file still has the old key. Keeping the new one here would let the next save
            // apply a password that was never confirmed.
            if let Some(open) = self.open.as_mut() {
                (open.key, open.salt, open.kdf) = before;
            }
            return Err(e);
        }
        // The copy made when a format 1 vault was upgraded still opens with the old password.
        let copy = self.legacy_backup_path();
        let removed = wipe_file(&copy);
        // Only a copy that is still there matters: one that could not be overwritten but is gone
        // is as removed as a file can be made.
        let old_copy = (removed.is_err() && copy.exists()).then_some(copy);
        Ok(PasswordChanged { old_copy })
    }

    /// Where the copy of a format 1 vault is kept: `<vault>.v1.bak`.
    fn legacy_backup_path(&self) -> PathBuf {
        let mut name = self.path.as_os_str().to_owned();
        name.push(".v1.bak");
        PathBuf::from(name)
    }

    /// Locks the vault and deletes its file, the copy of a format 1 vault and any half-written
    /// file, overwriting each with zeros first. The overwrite is best effort: a solid-state disk
    /// or a journaling file system may keep the old bytes elsewhere.
    ///
    /// # Errors
    /// [`Error::Io`] if a file cannot be overwritten or removed.
    pub fn erase(&mut self) -> Result<()> {
        self.lock();
        for path in [
            self.path.clone(),
            self.legacy_backup_path(),
            atomic::temp_path(&self.path),
        ] {
            wipe_file(&path)?;
        }
        Ok(())
    }
}

/// A fingerprint of a file's bytes.
fn seal(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

/// Overwrites a file with zeros and removes it. A file that is not there is fine.
fn wipe_file(path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let length = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    // A failed overwrite must not keep the file from being removed.
    let overwritten = (|| {
        let mut file = fs::OpenOptions::new().write(true).open(path)?;
        let zeros = [0u8; 8192];
        let mut left = length;
        while left > 0 {
            let n = usize::try_from(left.min(zeros.len() as u64)).unwrap_or(zeros.len());
            file.write_all(&zeros[..n])?;
            left -= n as u64;
        }
        file.sync_all()
    })();
    let removed = fs::remove_file(path);
    overwritten.and(removed)
}

/// Checks a new master password: long enough, and not plainly guessable. Opening an existing
/// vault never applies this, so no vault is ever shut out by it.
///
/// # Errors
/// [`Error::PasswordTooShort`] or [`Error::Guessable`], with the words to show.
pub fn check_new_master_password(password: &str) -> Result<()> {
    require_strong_enough(password)
}

/// Refuses a new master password that is too short or plainly guessable.
fn require_strong_enough(password: &str) -> Result<()> {
    if password.chars().count() < MIN_MASTER_PASSWORD_LENGTH {
        return Err(Error::PasswordTooShort(MIN_MASTER_PASSWORD_LENGTH));
    }
    if let Some(why) = crate::password::guessable(password) {
        return Err(Error::Guessable(why));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changed_behind_the_programs_back_is_not_overwritten() {
        let (_dir, mut v) = temp_vault("changed");
        v.unlock("a fine, longer passphrase").unwrap();
        v.create_secret(Kind::Note, "one", &Fields::default())
            .unwrap();
        let path = v.path().to_path_buf();
        let kept = fs::read(&path).unwrap();
        v.create_secret(Kind::Note, "two", &Fields::default())
            .unwrap();
        // An older copy comes back (a restore, a sync conflict...).
        fs::write(&path, &kept).unwrap();
        assert!(matches!(
            v.create_secret(Kind::Note, "three", &Fields::default()),
            Err(Error::ChangedOnDisk)
        ));
        assert_eq!(
            fs::read(&path).unwrap(),
            kept,
            "the file was left as it was found"
        );
        // Locking and unlocking loads what is there, and saving works again.
        v.lock();
        v.unlock("a fine, longer passphrase").unwrap();
        assert_eq!(v.secrets().unwrap().len(), 1);
        v.create_secret(Kind::Note, "three", &Fields::default())
            .unwrap();
    }

    #[test]
    fn erasing_removes_the_vault_and_its_old_copy() {
        let (dir, mut v) = temp_vault("erase");
        v.unlock("a fine, longer passphrase").unwrap();
        let bak = dir.join("vault.enc.v1.bak");
        fs::write(&bak, b"old").unwrap();
        v.erase().unwrap();
        assert!(!v.path().exists() && !bak.exists() && !v.is_unlocked());
        v.erase().unwrap();
    }

    #[test]
    fn changing_the_password_removes_the_old_format_copy() {
        let (dir, mut v) = temp_vault("rekey-bak");
        v.unlock("a fine, longer passphrase").unwrap();
        let bak = dir.join("vault.enc.v1.bak");
        fs::write(&bak, b"old").unwrap();
        let changed = v
            .change_master_password("a fine, longer passphrase", "another fine passphrase")
            .unwrap();
        assert!(!bak.exists());
        assert_eq!(changed.old_copy, None);
    }

    #[test]
    fn an_old_copy_that_cannot_be_removed_is_reported_not_hidden() {
        let (dir, mut v) = temp_vault("rekey-stuck");
        v.unlock("a fine, longer passphrase").unwrap();
        // A folder cannot be overwritten or removed like a file: stands in for a copy that is
        // locked, read-only or held open by something else.
        let bak = dir.join("vault.enc.v1.bak");
        fs::create_dir(&bak).unwrap();
        fs::write(bak.join("inside"), b"x").unwrap();
        let changed = v
            .change_master_password("a fine, longer passphrase", "another fine passphrase")
            .expect("the password did change, so this is not an error");
        assert_eq!(changed.old_copy.as_deref(), Some(bak.as_path()));
        // And it really did: the new password opens the vault, the old one does not.
        v.lock();
        assert!(matches!(
            v.unlock("a fine, longer passphrase"),
            Err(Error::InvalidPassword)
        ));
        v.unlock("another fine passphrase").unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_master_password_can_be_verified() {
        let (_dir, mut v) = temp_vault("verify");
        assert!(matches!(v.verify_master_password("x"), Err(Error::Locked)));
        v.unlock("a fine, longer passphrase").unwrap();
        assert!(
            v.verify_master_password("a fine, longer passphrase")
                .is_ok()
        );
        assert!(matches!(
            v.verify_master_password("another passphrase"),
            Err(Error::InvalidPassword)
        ));
    }

    #[test]
    fn a_plainly_guessable_new_password_is_refused() {
        assert!(matches!(
            check_new_master_password("Password1234!"),
            Err(Error::Guessable(_))
        ));
        assert!(check_new_master_password("a fine, longer passphrase").is_ok());
    }

    fn temp_vault(name: &str) -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("mimi-test-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");
        (dir, Vault::new(path))
    }

    #[test]
    fn create_reopen_edit_and_delete() {
        let (dir, mut v) = temp_vault("basic");
        assert_eq!(
            v.unlock("correct horse battery").unwrap(),
            Unlocked { created: true }
        );
        let s = v
            .create_secret(
                Kind::Login,
                "Gmail",
                &Fields {
                    username: "me".into(),
                    password: "pw".into(),
                    ..Fields::default()
                },
            )
            .unwrap();
        v.lock();
        assert!(matches!(v.secrets(), Err(Error::Locked)));
        assert!(matches!(
            v.unlock("wrong password here"),
            Err(Error::InvalidPassword)
        ));
        assert_eq!(
            v.unlock("correct horse battery").unwrap(),
            Unlocked { created: false }
        );
        assert_eq!(v.secrets().unwrap().len(), 1);
        v.update_secret(
            &s.id,
            "Gmail 2",
            &Fields {
                password: "new".into(),
                ..Fields::default()
            },
        )
        .unwrap();
        v.lock();
        v.unlock("correct horse battery").unwrap();
        assert_eq!(v.secrets().unwrap()[0].name, "Gmail 2");
        assert_eq!(v.secrets().unwrap()[0].text(keys::PASSWORD), "new");
        v.delete_secret(&s.id).unwrap();
        assert!(v.secrets().unwrap().is_empty());
        assert!(matches!(v.delete_secret("nope"), Err(Error::NotFound)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_short_password_makes_no_vault() {
        let (dir, mut v) = temp_vault("short");
        assert!(matches!(
            v.unlock("short"),
            Err(Error::PasswordTooShort(12))
        ));
        assert!(!v.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changing_the_password() {
        let (dir, mut v) = temp_vault("change");
        v.unlock("first password 1").unwrap();
        v.create_secret(
            Kind::Note,
            "n",
            &Fields {
                note: "x".into(),
                ..Fields::default()
            },
        )
        .unwrap();
        assert!(matches!(
            v.change_master_password("not it at all!", "second password 2"),
            Err(Error::WrongCurrentPassword)
        ));
        assert!(matches!(
            v.change_master_password("first password 1", "tiny"),
            Err(Error::PasswordTooShort(_))
        ));
        v.change_master_password("first password 1", "second password 2")
            .unwrap();
        v.lock();
        assert!(v.unlock("first password 1").is_err());
        v.unlock("second password 2").unwrap();
        assert_eq!(v.secrets().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_changed_header_is_refused() {
        let (dir, mut v) = temp_vault("tamper");
        v.unlock("a good password!").unwrap();
        v.lock();
        let text = fs::read_to_string(v.path()).unwrap();
        let mut header: Value = serde_json::from_str(&text).unwrap();
        // Flip one bit of the salt: the key changes, and the header no longer matches either.
        let mut salt = B64.decode(header["salt"].as_str().unwrap()).unwrap();
        salt[0] ^= 1;
        header["salt"] = Value::String(B64.encode(salt));
        fs::write(v.path(), header.to_string()).unwrap();
        assert!(matches!(
            v.unlock("a good password!"),
            Err(Error::InvalidPassword)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_newer_vault_is_not_opened() {
        let (dir, mut v) = temp_vault("newer");
        fs::write(v.path(), r#"{"version":3,"salt":"AA==","data":"AA=="}"#).unwrap();
        assert!(matches!(
            v.unlock("whatever password"),
            Err(Error::NewerVersion)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_format_1_vault_is_upgraded_and_kept() {
        let (dir, mut v) = temp_vault("legacy");
        // Written the way MimiDesktop's format 1 was: PBKDF2, no header data, flat secrets.
        let salt = crypto::generate_salt();
        let key = crypto::derive_key("legacy password", &salt, Kdf::Pbkdf2).unwrap();
        let payload = r#"{"secrets":[{"id":"1","name":"Old","type":"password","url":"u","username":"x","password":"p","createdAt":5,"updatedAt":6}]}"#;
        let data = crypto::encrypt(&key, payload, None).unwrap();
        let file = json!({"version":1,"salt":B64.encode(salt),"data":B64.encode(data)}).to_string();
        fs::write(v.path(), &file).unwrap();
        v.unlock("legacy password").unwrap();
        assert_eq!(v.secrets().unwrap()[0].text(keys::PASSWORD), "p");
        assert_eq!(v.file_info().unwrap().version, 2);
        assert_eq!(
            fs::read_to_string(dir.join("vault.enc.v1.bak")).unwrap(),
            file
        );
        v.lock();
        v.unlock("legacy password").unwrap();
        assert_eq!(v.secrets().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_checked_without_its_password() {
        let (dir, mut v) = temp_vault("check");
        v.unlock("a fine, longer passphrase").unwrap();
        v.create_secret(Kind::Note, "one", &Fields::default())
            .unwrap();
        let good = fs::read(v.path()).unwrap();
        assert_eq!(
            Vault::check_file_bytes(&good).unwrap(),
            FileInfo { version: 2 }
        );

        // What a damaged or foreign file looks like.
        for (what, bytes) in [
            ("empty", Vec::new()),
            ("not JSON", b"PK\x03\x04 a zip, not a vault".to_vec()),
            ("cut short", good[..good.len() / 2].to_vec()),
            ("JSON of another kind", br#"{"hello":"world"}"#.to_vec()),
        ] {
            assert!(
                matches!(Vault::check_file_bytes(&bytes), Err(Error::InvalidFormat)),
                "{what} is refused"
            );
        }

        // Pieces of a real header, each made wrong in turn.
        let header: Value = serde_json::from_slice(&good).unwrap();
        let wrong = |edit: &dyn Fn(&mut Value)| {
            let mut h = header.clone();
            edit(&mut h);
            Vault::check_file_bytes(h.to_string().as_bytes())
        };
        assert!(matches!(
            wrong(&|h| h["salt"] = json!(B64.encode([1u8; 8]))),
            Err(Error::InvalidFormat)
        ));
        assert!(matches!(
            wrong(&|h| h["data"] = json!(B64.encode([1u8; 8]))),
            Err(Error::InvalidFormat)
        ));
        assert!(matches!(
            wrong(&|h| h["data"] = json!("not base64!")),
            Err(Error::InvalidFormat)
        ));
        assert!(matches!(
            wrong(&|h| h["kdf"]["N"] = json!(1u64 << 30)),
            Err(Error::InvalidFormat)
        ));
        assert!(matches!(
            wrong(&|h| h["kdf"]["name"] = json!("argon2")),
            Err(Error::InvalidFormat)
        ));
        assert!(matches!(
            wrong(&|h| h["version"] = json!(3)),
            Err(Error::NewerVersion)
        ));
        assert!(matches!(
            wrong(&|h| h["version"] = json!(0)),
            Err(Error::InvalidFormat)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_upgrade_leaves_the_vault_locked_and_unlocks_later() {
        let (dir, mut v) = temp_vault("failed-upgrade");
        let salt = crypto::generate_salt();
        let key = crypto::derive_key("legacy password", &salt, Kdf::Pbkdf2).unwrap();
        let payload = r#"{"secrets":[{"id":"1","name":"Old","type":"password","password":"p"}]}"#;
        let data = crypto::encrypt(&key, payload, None).unwrap();
        let file = json!({"version":1,"salt":B64.encode(salt),"data":B64.encode(data)}).to_string();
        fs::write(v.path(), &file).unwrap();
        // The upgrade cannot save: a folder is where its temporary file goes.
        let blocker = atomic::temp_path(v.path());
        fs::create_dir(&blocker).unwrap();
        assert!(v.unlock("legacy password").is_err());
        assert!(
            !v.is_unlocked(),
            "an unlock that failed must not leave the key and secrets in memory"
        );
        assert!(v.secrets().is_err());
        assert_eq!(
            fs::read_to_string(v.path()).unwrap(),
            file,
            "still format 1"
        );
        // Once the cause is gone, the same password opens it and upgrades it.
        fs::remove_dir(&blocker).unwrap();
        v.unlock("legacy password").unwrap();
        assert!(v.is_unlocked());
        assert_eq!(v.file_info().unwrap().version, 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_vault_that_cannot_be_saved_is_not_left_open() {
        let (dir, mut v) = temp_vault("failed-create");
        fs::create_dir(atomic::temp_path(v.path())).unwrap();
        assert!(v.unlock("a fine, longer passphrase").is_err());
        assert!(!v.is_unlocked());
        assert!(!v.exists(), "no vault file was made");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Makes the next save fail: a folder is where its temporary file goes.
    fn block_saving(v: &Vault) -> PathBuf {
        let blocker = atomic::temp_path(v.path());
        fs::create_dir(&blocker).unwrap();
        blocker
    }

    #[test]
    fn a_save_that_fails_leaves_the_file_and_what_is_shown_as_they_were() {
        let (dir, mut v) = temp_vault("failed-save");
        v.unlock("a fine, longer passphrase").unwrap();
        let kept = v
            .create_secret(Kind::Note, "kept", &Fields::default())
            .unwrap();
        let before = fs::read(v.path()).unwrap();
        let blocker = block_saving(&v);

        // Each way of changing the vault, failing to save.
        assert!(
            v.create_secret(Kind::Note, "new", &Fields::default())
                .is_err()
        );
        let renamed = Fields {
            note: "changed".into(),
            ..Fields::default()
        };
        assert!(v.update_secret(&kept.id, "renamed", &renamed).is_err());
        assert!(v.delete_secret(&kept.id).is_err());
        assert!(v.delete_secrets(std::slice::from_ref(&kept.id)).is_err());

        assert_eq!(
            fs::read(v.path()).unwrap(),
            before,
            "the file was not touched"
        );
        let shown = v.secrets().unwrap();
        assert_eq!(shown.len(), 1, "what is shown is what the file holds");
        assert_eq!(shown[0].name, "kept");
        assert_eq!(shown[0].text(keys::NOTE), "");

        // Once saving works again, nothing that failed comes back.
        fs::remove_dir(&blocker).unwrap();
        v.create_secret(Kind::Note, "later", &Fields::default())
            .unwrap();
        v.lock();
        v.unlock("a fine, longer passphrase").unwrap();
        let names: Vec<&str> = v
            .secrets()
            .unwrap()
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["kept", "later"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_password_change_that_cannot_be_saved_does_not_change_the_password() {
        let (dir, mut v) = temp_vault("failed-rekey");
        v.unlock("a fine, longer passphrase").unwrap();
        let blocker = block_saving(&v);
        assert!(
            v.change_master_password("a fine, longer passphrase", "another fine passphrase")
                .is_err()
        );
        // Saving again, later, must not quietly apply the password that was refused.
        fs::remove_dir(&blocker).unwrap();
        v.create_secret(Kind::Note, "after", &Fields::default())
            .unwrap();
        v.lock();
        assert!(matches!(
            v.unlock("another fine passphrase"),
            Err(Error::InvalidPassword)
        ));
        v.unlock("a fine, longer passphrase").unwrap();
        assert_eq!(v.secrets().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}

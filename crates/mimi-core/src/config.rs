//! `config.json`: the settings, and where the vault lives.
//!
//! The file is MimiDesktop's: `{ dataPath?, theme?, idleLockMinutes? }`. Keys this program does
//! not know are kept when it saves, so the two programs can share a backup.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{Error, Result};

/// The name of the settings file.
pub const CONFIG_FILE: &str = "config.json";
/// The name of the vault file.
pub const VAULT_FILE: &str = "vault.enc";
/// The folder backups are offered in, inside the app's folder.
pub const BACKUP_FOLDER: &str = "backups";
/// The minutes of inactivity before locking that can be chosen. 0 is never.
pub const IDLE_LOCK_CHOICES: [u32; 5] = [0, 5, 10, 15, 30];
/// The idle lock when nothing is chosen.
pub const DEFAULT_IDLE_LOCK_MINUTES: u32 = 10;

/// The colours the window is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    /// Light.
    Light,
    /// Dark (the default).
    Dark,
}

/// The settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    map: Map<String, Value>,
}

impl Config {
    /// Reads the file; empty settings if it is missing or not JSON.
    pub fn load(path: &Path) -> Self {
        let map = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        Self { map }
    }

    /// Reads a config.json taken from a backup. Unlike [`Config::load`], it refuses what is not a
    /// settings object.
    ///
    /// # Errors
    /// [`Error::Message`] if it is not JSON, not an object, or `dataPath` is not text.
    pub fn parse_backup(bytes: &[u8]) -> Result<Self> {
        let bad = || Error::message("The config.json in this backup is not valid");
        let Value::Object(map) = serde_json::from_slice::<Value>(bytes).map_err(|_| bad())? else {
            return Err(bad());
        };
        match map.get("dataPath") {
            None | Some(Value::Null | Value::String(_)) => Ok(Self { map }),
            Some(_) => Err(bad()),
        }
    }

    /// Writes the file, with two-space indentation like MimiDesktop.
    ///
    /// # Errors
    /// [`Error::Io`].
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text =
            serde_json::to_string_pretty(&self.map).map_err(|e| Error::message(e.to_string()))?;
        crate::atomic::write(path, text.as_bytes())?;
        Ok(())
    }

    /// The custom data folder, if one is chosen.
    pub fn data_path(&self) -> Option<PathBuf> {
        self.map
            .get("dataPath")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }

    /// Chooses the data folder.
    pub fn set_data_path(&mut self, path: &Path) {
        self.map.insert(
            "dataPath".into(),
            path.to_string_lossy().into_owned().into(),
        );
    }

    /// The theme: dark unless light is chosen.
    pub fn theme(&self) -> Theme {
        match self.map.get("theme").and_then(Value::as_str) {
            Some("light") => Theme::Light,
            _ => Theme::Dark,
        }
    }

    /// Chooses the theme.
    pub fn set_theme(&mut self, theme: Theme) {
        let word = if theme == Theme::Light {
            "light"
        } else {
            "dark"
        };
        self.map.insert("theme".into(), word.into());
    }

    /// Minutes of inactivity before locking: one of [`IDLE_LOCK_CHOICES`]; 0 is never.
    pub fn idle_lock_minutes(&self) -> u32 {
        self.map
            .get("idleLockMinutes")
            .and_then(Value::as_u64)
            .and_then(|m| u32::try_from(m).ok())
            .filter(|m| IDLE_LOCK_CHOICES.contains(m))
            .unwrap_or(DEFAULT_IDLE_LOCK_MINUTES)
    }

    /// Chooses the idle lock; a number that is not one of the choices is ignored.
    pub fn set_idle_lock_minutes(&mut self, minutes: u32) {
        if IDLE_LOCK_CHOICES.contains(&minutes) {
            self.map.insert("idleLockMinutes".into(), minutes.into());
        }
    }
}

/// Where Mimi keeps its files.
#[derive(Debug, Clone)]
pub struct AppFolder(PathBuf);

impl AppFolder {
    /// The folder for the person using this program: `%APPDATA%\Mimi` on Windows. `None` if the
    /// system names no such folder.
    pub fn standard() -> Option<Self> {
        dirs::config_dir().map(|d| Self(d.join("Mimi")))
    }

    /// Any folder, for tests and for `--data`.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// The folder.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The settings file.
    pub fn config_path(&self) -> PathBuf {
        self.0.join(CONFIG_FILE)
    }

    /// Where backups are offered.
    pub fn backup_dir(&self) -> PathBuf {
        self.0.join(BACKUP_FOLDER)
    }

    /// The folder holding the vault: the chosen one, or this folder.
    pub fn data_dir(&self, config: &Config) -> PathBuf {
        config.data_path().unwrap_or_else(|| self.0.clone())
    }

    /// The vault file.
    pub fn vault_path(&self, config: &Config) -> PathBuf {
        self.data_dir(config).join(VAULT_FILE)
    }
}

/// Whether two paths are one folder. Windows ignores case.
pub fn same_directory(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = std::path::absolute(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .into_owned();
        let s = s.trim_end_matches(['\\', '/']).to_owned();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_keys_survive_a_save() {
        let dir = std::env::temp_dir().join(format!("mimi-config-{}", uuid::Uuid::new_v4()));
        let path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            &path,
            r#"{"theme":"light","somethingElse":[1,2],"idleLockMinutes":15}"#,
        )
        .unwrap();
        let mut c = Config::load(&path);
        assert_eq!((c.theme(), c.idle_lock_minutes()), (Theme::Light, 15));
        c.set_theme(Theme::Dark);
        c.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("somethingElse") && text.contains("\"dark\""));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn defaults() {
        let c = Config::default();
        assert_eq!(
            (c.theme(), c.idle_lock_minutes(), c.data_path()),
            (Theme::Dark, 10, None)
        );
        let mut c = c;
        c.set_idle_lock_minutes(7);
        assert_eq!(c.idle_lock_minutes(), 10, "7 is not a choice");
        c.set_idle_lock_minutes(0);
        assert_eq!(c.idle_lock_minutes(), 0);
    }

    #[test]
    fn a_backups_config_is_checked() {
        assert!(Config::parse_backup(br#"{"dataPath":"C:\\x"}"#).is_ok());
        assert!(Config::parse_backup(br#"{"dataPath":5}"#).is_err());
        assert!(Config::parse_backup(b"[]").is_err());
        assert!(Config::parse_backup(b"nope").is_err());
    }

    #[test]
    fn folders_are_compared_by_name() {
        assert!(same_directory(Path::new("a/b"), Path::new("a/b/")));
        assert!(!same_directory(Path::new("a/b"), Path::new("a/c")));
    }
}

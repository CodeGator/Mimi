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

/// Why `config.json` could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// It could not be read (the words are the system's).
    Unreadable(String),
    /// It was read but is not a settings file: not JSON, or not an object.
    Damaged,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Unreadable(why) => write!(f, "{CONFIG_FILE} could not be read ({why})"),
            Problem::Damaged => write!(f, "{CONFIG_FILE} is damaged: it is not a settings file"),
        }
    }
}

/// What reading the settings found.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The settings: the file's, or the defaults if it could not be used.
    pub config: Config,
    /// Why the file could not be used, if it could not.
    pub problem: Option<Problem>,
}

/// The settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    map: Map<String, Value>,
}

impl Config {
    /// Reads the file. A file that is not there is no problem (nothing is set yet). One that is
    /// there but cannot be used gives the default settings and says why, so that the person can be
    /// told: the settings name where the vault is, and defaults would quietly look elsewhere.
    pub fn load(path: &Path) -> Loaded {
        let nothing = |problem| Loaded {
            config: Self::default(),
            problem,
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return nothing(None),
            Err(e) => return nothing(Some(Problem::Unreadable(e.to_string()))),
        };
        // An editor may have put a byte order mark in front.
        let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        match serde_json::from_slice::<Value>(text) {
            Ok(Value::Object(map)) => Loaded {
                config: Self { map },
                problem: None,
            },
            _ => nothing(Some(Problem::Damaged)),
        }
    }

    /// Copies a settings file that could not be used to `<file>.bad`, so that what it said (where
    /// the vault is, for one) is not lost when the settings are next saved.
    ///
    /// # Errors
    /// [`Error::Io`] if it cannot be read or the copy cannot be written.
    pub fn set_aside(path: &Path) -> Result<PathBuf> {
        let mut name = path.as_os_str().to_owned();
        name.push(".bad");
        let kept = PathBuf::from(name);
        crate::atomic::write(&kept, &std::fs::read(path)?)?;
        Ok(kept)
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

    /// Whether the welcome tour has been dealt with: `None` until Mimi has decided (settings from
    /// before the tour say nothing), `Some(false)` when the person asked to see it again.
    pub fn tour_seen(&self) -> Option<bool> {
        self.map.get("tourSeen").and_then(Value::as_bool)
    }

    /// Records that the tour was shown (or skipped), or that it is wanted again.
    pub fn set_tour_seen(&mut self, seen: bool) {
        self.map.insert("tourSeen".into(), seen.into());
    }

    /// Whether browser autofill is turned on. Off until the person turns it on.
    pub fn autofill_on(&self) -> bool {
        self.map
            .get("autofillOn")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Turns browser autofill on or off.
    pub fn set_autofill_on(&mut self, on: bool) {
        self.map.insert("autofillOn".into(), on.into());
    }

    /// The browsers paired for autofill (only a hash of each one's secret). Entries that cannot be
    /// read are left out.
    pub fn autofill_clients(&self) -> Vec<crate::pairing::Client> {
        self.map
            .get("autofillClients")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|v| serde_json::from_value(v.clone()).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Records the paired browsers.
    pub fn set_autofill_clients(&mut self, clients: &[crate::pairing::Client]) {
        let list = serde_json::to_value(clients).unwrap_or(Value::Array(Vec::new()));
        self.map.insert("autofillClients".into(), list);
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
        let mut c = Config::load(&path).config;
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
    fn the_tour_flag_is_unknown_until_set() {
        let mut c = Config::default();
        assert_eq!(c.tour_seen(), None);
        c.set_tour_seen(true);
        assert_eq!(c.tour_seen(), Some(true));
        c.set_tour_seen(false);
        assert_eq!(c.tour_seen(), Some(false));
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

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mimi-config-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_missing_file_is_no_problem_but_a_unusable_one_is_reported() {
        let dir = scratch("load");
        let path = dir.join("config.json");
        let missing = Config::load(&path);
        assert_eq!(missing.problem, None);
        assert_eq!(missing.config, Config::default());

        for (what, bytes) in [
            ("cut off", &b"{\"dataPath\": \"D:\\\\Vaults"[..]),
            ("not JSON", b"hello"),
            ("empty", b""),
            ("an array", b"[1,2]"),
            ("a string", b"\"text\""),
        ] {
            std::fs::write(&path, bytes).unwrap();
            let loaded = Config::load(&path);
            assert_eq!(loaded.problem, Some(Problem::Damaged), "{what}");
            assert_eq!(loaded.config, Config::default(), "{what}");
        }

        // Something that is there but cannot be read as a file.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(matches!(
            Config::load(&path).problem,
            Some(Problem::Unreadable(_))
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_byte_order_mark_from_an_editor_is_not_a_problem() {
        let dir = scratch("bom");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            b"\xEF\xBB\xBF{\"theme\":\"light\",\"dataPath\":\"D:\\\\V\"}",
        )
        .unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.theme(), Theme::Light);
        assert_eq!(loaded.config.data_path(), Some(PathBuf::from("D:\\V")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_copied_aside_untouched() {
        let dir = scratch("aside");
        let path = dir.join("config.json");
        std::fs::write(&path, b"{\"dataPath\": \"E:\\\\Mine").unwrap();
        let kept = Config::set_aside(&path).unwrap();
        assert_eq!(kept, dir.join("config.json.bad"));
        assert_eq!(std::fs::read(&kept).unwrap(), std::fs::read(&path).unwrap());
        // Saving settings later replaces the file, not the copy.
        Config::default().save(&path).unwrap();
        assert_eq!(
            std::fs::read(&kept).unwrap(),
            b"{\"dataPath\": \"E:\\\\Mine"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn problems_are_described_in_words() {
        assert_eq!(
            Problem::Damaged.to_string(),
            "config.json is damaged: it is not a settings file"
        );
        assert!(
            Problem::Unreadable("Access is denied.".into())
                .to_string()
                .contains("Access is denied.")
        );
    }
}

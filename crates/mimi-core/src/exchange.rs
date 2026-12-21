//! Export and import files: logins, notes or API keys, as JSON, optionally encrypted with a
//! password. The formats are MimiDesktop's.
//!
//! A plain export is
//! `{ format, exportType, serializationVersion, exportedAt, _notice, <logins|notes|apiKeys> }`.
//! Passwords and keys are base64 (`password_b64`, `key_b64`), so that they are not readable at a
//! glance. An encrypted export wraps the plain text:
//! `{ format, exportType, serializationVersion, encrypted: true, salt_b64, data_b64 }`, the key
//! coming from PBKDF2 (as in vault format 1) and no additional data.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde_json::{Value, json};

use crate::crypto::{self, Kdf};
use crate::secret::{self, Fields, Secret, keys};
use zeroize::{Zeroize, Zeroizing};

/// The version of export files that this program writes and reads.
pub const EXPORT_SERIALIZATION_VERSION: i64 = 1;

/// The warning written into every plain export.
pub const EXPORT_NOTICE: &str =
    "Mimi export – sensitive data. Delete after use. Do not store in cloud or shared folders.";

/// What an export holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// Logins.
    Logins,
    /// Secure notes.
    Notes,
    /// API keys.
    ApiKeys,
}

impl ExportKind {
    /// The file's `format`.
    pub fn format(self) -> &'static str {
        match self {
            ExportKind::Logins => "mimi-logins-export",
            ExportKind::Notes => "mimi-notes-export",
            ExportKind::ApiKeys => "mimi-api-keys-export",
        }
    }

    /// The file's `exportType`, and the name of its list.
    pub fn export_type(self) -> &'static str {
        match self {
            ExportKind::Logins => "logins",
            ExportKind::Notes => "notes",
            ExportKind::ApiKeys => "apiKeys",
        }
    }

    /// The words for it in a sentence.
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Logins => "logins",
            ExportKind::Notes => "notes",
            ExportKind::ApiKeys => "API keys",
        }
    }

    /// The start of a default file name.
    pub fn file_stem(self) -> &'static str {
        match self {
            ExportKind::Logins => "logins-export",
            ExportKind::Notes => "notes-export",
            ExportKind::ApiKeys => "api-keys-export",
        }
    }

    fn from_export_type(s: &str) -> Option<Self> {
        match s {
            "logins" => Some(ExportKind::Logins),
            "notes" => Some(ExportKind::Notes),
            "apiKeys" => Some(ExportKind::ApiKeys),
            _ => None,
        }
    }

    fn from_format(s: &str) -> Option<Self> {
        [ExportKind::Logins, ExportKind::Notes, ExportKind::ApiKeys]
            .into_iter()
            .find(|k| k.format() == s)
    }
}

/// An entry read from an import file or a CSV.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// Its name.
    pub name: String,
    /// Its fields (an API key's key is in `key`).
    pub fields: Fields,
}

impl std::fmt::Debug for Imported {
    /// Never shows what was read: the fields are redacted, and so is the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Imported")
            .field("name", &secret::redacted(&self.name))
            .field("fields", &self.fields)
            .finish()
    }
}

impl Drop for Imported {
    /// Wipes what was read from the file: its passwords and keys are no longer needed once they are
    /// in the vault.
    fn drop(&mut self) {
        self.name.zeroize();
        self.fields.zeroize();
    }
}

/// Why an import failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The file holds a different kind of export. The words say which import to use instead.
    WrongType(String),
    /// Anything else, in words to show.
    Failed(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::WrongType(s) | ImportError::Failed(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for ImportError {}

fn failed(s: &str) -> ImportError {
    ImportError::Failed(s.to_owned())
}

/// What reading an export file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// A plain export's entries.
    Items(Vec<Imported>),
    /// The file is encrypted: ask for its password and call [`read_encrypted`].
    NeedsPassword,
}

/// Today's date as `YYYY-MM-DD`, for default file names.
pub fn date_stamp() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%d").to_string()
}

/// A default file name for an export, which says it should be deleted.
pub fn default_file_name(kind: ExportKind) -> String {
    format!(
        "{}-DELETE-AFTER-USE-{}.json",
        kind.file_stem(),
        date_stamp()
    )
}

/// Makes an export file's text from secrets. With a password the text is encrypted (the password
/// should have been trimmed by the caller, as MimiDesktop does); without, it is readable.
///
/// # Errors
/// An error if encryption fails, which it does not for sizes an export reaches.
pub fn export(
    kind: ExportKind,
    secrets: &[&Secret],
    password: Option<&str>,
) -> crate::Result<String> {
    let b64 = |s: &str| B64.encode(s.as_bytes());
    let list: Vec<Value> = secrets
        .iter()
        .map(|s| match kind {
            ExportKind::Logins => json!({
                "name": s.name,
                "url": s.text(keys::URL),
                "username": s.text(keys::USERNAME),
                "password_b64": b64(s.text(keys::PASSWORD)),
                "comments": s.text(keys::COMMENTS),
            }),
            ExportKind::Notes => json!({ "name": s.name, "note": s.text(keys::NOTE) }),
            ExportKind::ApiKeys => json!({
                "name": s.name,
                "key_b64": b64(s.text(keys::KEY)),
                "comments": s.text(keys::COMMENTS),
                "expiresOn": s.text(keys::EXPIRES_ON),
            }),
        })
        .collect();
    let mut payload = serde_json::Map::new();
    payload.insert("format".into(), kind.format().into());
    payload.insert("exportType".into(), kind.export_type().into());
    payload.insert(
        "serializationVersion".into(),
        EXPORT_SERIALIZATION_VERSION.into(),
    );
    payload.insert(
        "exportedAt".into(),
        jiff::Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
            .into(),
    );
    payload.insert("_notice".into(), EXPORT_NOTICE.into());
    payload.insert(kind.export_type().into(), Value::Array(list));
    let mut tree = Value::Object(payload);
    let text = serde_json::to_string_pretty(&tree);
    // The entries, passwords and all, are in the text now.
    secret::wipe_json(&mut tree);
    let mut text = text.map_err(|e| crate::Error::message(e.to_string()))?;
    let Some(password) = password.filter(|p| !p.trim().is_empty()) else {
        return Ok(text);
    };
    let salt = crypto::generate_salt();
    let sealed = crypto::derive_key(password, &salt, Kdf::Pbkdf2)
        .and_then(|key| crypto::encrypt(&key, &text, None));
    // Only the encrypted text goes on.
    text.zeroize();
    let sealed = sealed?;
    let wrapped = json!({
        "format": kind.format(),
        "exportType": kind.export_type(),
        "serializationVersion": EXPORT_SERIALIZATION_VERSION,
        "encrypted": true,
        "salt_b64": B64.encode(salt),
        "data_b64": B64.encode(sealed),
    });
    serde_json::to_string_pretty(&wrapped).map_err(|e| crate::Error::message(e.to_string()))
}

/// Checks an export's header against what the person is importing.
fn validate(data: &Value, expected: ExportKind) -> Result<(), ImportError> {
    let obj = data
        .as_object()
        .ok_or_else(|| failed("Invalid export file format"))?;
    let format = obj.get("format").and_then(Value::as_str);
    let guess = if obj.contains_key("logins") {
        Some(ExportKind::Logins)
    } else if obj.contains_key("notes") {
        Some(ExportKind::Notes)
    } else if obj.contains_key("apiKeys") {
        Some(ExportKind::ApiKeys)
    } else {
        None
    };
    let export_type = obj
        .get("exportType")
        .and_then(Value::as_str)
        .and_then(ExportKind::from_export_type)
        .or(guess);
    let wrong = |contains: ExportKind| {
        ImportError::WrongType(format!(
            "This file contains {}, but you are importing {}. Use Import {} instead.",
            contains.label(),
            expected.label(),
            contains.label()
        ))
    };
    if format != Some(expected.format()) {
        let contains = export_type.or_else(|| format.and_then(ExportKind::from_format));
        return Err(match contains {
            Some(c) if c != expected => wrong(c),
            _ => failed("Invalid export file format"),
        });
    }
    if let Some(t) = export_type
        && t != expected
    {
        return Err(wrong(t));
    }
    let version = obj
        .get("serializationVersion")
        .or_else(|| obj.get("version"))
        .and_then(Value::as_f64);
    match version {
        None => Err(failed(
            "Invalid export file format (missing serialization version)",
        )),
        Some(v) if v > EXPORT_SERIALIZATION_VERSION as f64 => Err(failed(
            "This file was created by a newer version of the application. Please upgrade to import it.",
        )),
        Some(_) => Ok(()),
    }
}

/// The entries of a validated export.
fn extract(data: &Value, kind: ExportKind) -> Result<Vec<Imported>, ImportError> {
    let list = data
        .get(kind.export_type())
        .and_then(Value::as_array)
        .ok_or_else(|| failed("Invalid export file format"))?;
    let s = |e: &Value, k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    // A value that was base64 in the file; the plain field is used if it is not there.
    let unb64 = |e: &Value, coded: &str, plain: &str| match e.get(coded).and_then(Value::as_str) {
        Some(c) if !c.is_empty() => {
            let decoded = Zeroizing::new(B64.decode(c).unwrap_or_default());
            String::from_utf8_lossy(&decoded).into_owned()
        }
        _ => s(e, plain),
    };
    Ok(list
        .iter()
        .map(|e| {
            let fields = match kind {
                ExportKind::Logins => Fields {
                    url: s(e, "url"),
                    username: s(e, "username"),
                    password: unb64(e, "password_b64", "password"),
                    comments: s(e, "comments"),
                    ..Fields::default()
                },
                ExportKind::Notes => Fields {
                    note: s(e, "note"),
                    ..Fields::default()
                },
                ExportKind::ApiKeys => Fields {
                    key: unb64(e, "key_b64", "password"),
                    comments: s(e, "comments"),
                    expires_on: s(e, "expiresOn"),
                    ..Fields::default()
                },
            };
            Imported {
                name: s(e, "name"),
                fields,
            }
        })
        .collect())
}

/// Reads an export file's text.
///
/// # Errors
/// [`ImportError::WrongType`] if it holds another kind of export, [`ImportError::Failed`] for
/// anything else that is wrong with it.
pub fn read(text: &str, kind: ExportKind) -> Result<Read, ImportError> {
    let mut data: Value =
        serde_json::from_str(text).map_err(|_| failed("Invalid export file format"))?;
    if data.get("encrypted") == Some(&Value::Bool(true)) {
        return Ok(Read::NeedsPassword);
    }
    let items = validate(&data, kind).and_then(|()| extract(&data, kind));
    // The entries have their own copies now.
    secret::wipe_json(&mut data);
    items.map(Read::Items)
}

/// Reads an encrypted export file's text with its password (not trimmed, as MimiDesktop).
///
/// # Errors
/// [`ImportError::Failed`] if the file is not encrypted, the password is wrong, or the contents
/// are not an export of this kind.
pub fn read_encrypted(
    text: &str,
    password: &str,
    kind: ExportKind,
) -> Result<Vec<Imported>, ImportError> {
    if password.is_empty() {
        return Err(failed("Password required"));
    }
    let data: Value =
        serde_json::from_str(text).map_err(|_| failed("Invalid export file format"))?;
    let field = |k: &str| {
        data.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    if data.get("encrypted") != Some(&Value::Bool(true)) {
        return Err(failed("File is not password protected"));
    }
    let (Some(salt), Some(sealed)) = (field("salt_b64"), field("data_b64")) else {
        return Err(failed("File is not password protected"));
    };
    let wrong = || failed("Failed to decrypt (wrong password?)");
    let salt = B64.decode(salt).map_err(|_| wrong())?;
    let sealed = B64.decode(sealed).map_err(|_| wrong())?;
    let key = crypto::derive_key(password, &salt, Kdf::Pbkdf2).map_err(|_| wrong())?;
    let plain = crypto::decrypt(&key, &sealed, None).map_err(|_| wrong())?;
    let mut inner: Value = serde_json::from_str(&plain).map_err(|_| wrong())?;
    let items = validate(&inner, kind).and_then(|()| extract(&inner, kind));
    secret::wipe_json(&mut inner);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Kind;

    fn login(name: &str, pw: &str) -> Secret {
        Secret::new(
            Kind::Login,
            name,
            &Fields {
                url: "https://x".into(),
                username: "me".into(),
                password: pw.into(),
                comments: "c".into(),
                ..Fields::default()
            },
        )
    }

    #[test]
    fn plain_logins_round_trip_with_unicode_passwords() {
        let s = login("Mail", "pä$$wörd✓");
        let text = export(ExportKind::Logins, &[&s], None).unwrap();
        assert!(
            !text.contains("pä$$wörd"),
            "the password is not readable in the file"
        );
        let Read::Items(items) = read(&text, ExportKind::Logins).unwrap() else {
            panic!()
        };
        assert_eq!(items[0].name, "Mail");
        assert_eq!(items[0].fields.password, "pä$$wörd✓");
    }

    #[test]
    fn encrypted_round_trip_and_wrong_password() {
        let s = Secret::new(
            Kind::ApiKey,
            "k",
            &Fields {
                key: "sk-1".into(),
                expires_on: "2031-02-03".into(),
                ..Fields::default()
            },
        );
        let text = export(ExportKind::ApiKeys, &[&s], Some("export pw")).unwrap();
        assert_eq!(
            read(&text, ExportKind::ApiKeys).unwrap(),
            Read::NeedsPassword
        );
        let items = read_encrypted(&text, "export pw", ExportKind::ApiKeys).unwrap();
        assert_eq!(
            (
                items[0].fields.key.as_str(),
                items[0].fields.expires_on.as_str()
            ),
            ("sk-1", "2031-02-03")
        );
        assert!(read_encrypted(&text, "nope", ExportKind::ApiKeys).is_err());
    }

    #[test]
    fn a_blank_password_means_no_encryption() {
        let s = Secret::new(
            Kind::Note,
            "n",
            &Fields {
                note: "hi".into(),
                ..Fields::default()
            },
        );
        assert!(
            export(ExportKind::Notes, &[&s], Some("   "))
                .unwrap()
                .contains("\"note\": \"hi\"")
        );
    }

    #[test]
    fn the_wrong_kind_says_which_import_to_use() {
        let s = Secret::new(Kind::Note, "n", &Fields::default());
        let text = export(ExportKind::Notes, &[&s], None).unwrap();
        let Err(ImportError::WrongType(m)) = read(&text, ExportKind::Logins) else {
            panic!()
        };
        assert_eq!(
            m,
            "This file contains notes, but you are importing logins. Use Import notes instead."
        );
    }

    #[test]
    fn junk_and_newer_files_are_refused() {
        assert!(read("not json", ExportKind::Notes).is_err());
        assert!(read("{}", ExportKind::Notes).is_err());
        let newer = r#"{"format":"mimi-notes-export","exportType":"notes","serializationVersion":2,"notes":[]}"#;
        assert!(
            read(newer, ExportKind::Notes)
                .unwrap_err()
                .to_string()
                .contains("newer version")
        );
        let unversioned = r#"{"format":"mimi-notes-export","exportType":"notes","notes":[]}"#;
        assert!(
            read(unversioned, ExportKind::Notes)
                .unwrap_err()
                .to_string()
                .contains("missing serialization version")
        );
    }

    #[test]
    fn debug_output_of_what_was_read_hides_it() {
        let text = export(
            ExportKind::Logins,
            &[&login("Private Bank", "hunter2-the-password")],
            None,
        )
        .unwrap();
        let read = read(&text, ExportKind::Logins).unwrap();
        let shown = format!("{read:?}");
        assert!(shown.contains("Items"), "{shown}");
        for hidden in ["Private Bank", "hunter2", "https://x", "me"] {
            // "me" is a short word: look for it as the whole value only.
            let found = if hidden == "me" {
                shown.contains("\"me\"")
            } else {
                shown.contains(hidden)
            };
            assert!(!found, "{hidden} was printed: {shown}");
        }
    }
}

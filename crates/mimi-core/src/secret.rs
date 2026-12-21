//! A secret: a login, a secure note or an API key.
//!
//! On disk (serialization version 2) a secret is
//! `{ id, name, type, data, createdAt, updatedAt }` where `data` holds the fields of that type.
//! Version 1 kept the fields flat; [`Secret::from_json`] reads both. Fields this program does not
//! know are kept, so a vault written by a later minor version loses nothing here.

use serde_json::{Map, Value, json};

/// The version of the decrypted vault JSON that this program writes.
pub const SERIALIZATION_VERSION: i64 = 2;

/// The names of a secret's fields as they are stored. These strings are part of the vault format
/// and must not change.
pub mod keys {
    pub const URL: &str = "url";
    pub const USERNAME: &str = "username";
    pub const PASSWORD: &str = "password";
    pub const COMMENTS: &str = "comments";
    pub const NOTE: &str = "note";
    pub const KEY: &str = "key";
    pub const EXPIRES_ON: &str = "expiresOn";
}

/// What a secret is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A login: URL, user name, password, comments. Stored as `"password"`.
    Login,
    /// A secure note. Stored as `"note"`.
    Note,
    /// An API key: key, comments, expiry date. Stored as `"apikey"`.
    ApiKey,
    /// A type this program does not know, kept as it is.
    Other(String),
}

impl Kind {
    /// The word written to the file.
    pub fn as_str(&self) -> &str {
        match self {
            Kind::Login => "password",
            Kind::Note => "note",
            Kind::ApiKey => "apikey",
            Kind::Other(s) => s,
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "password" => Kind::Login,
            "note" => Kind::Note,
            "apikey" => Kind::ApiKey,
            other => Kind::Other(other.to_owned()),
        }
    }

    /// The fields a new secret of this kind starts with.
    fn default_data(&self) -> Map<String, Value> {
        let mut m = Map::new();
        let mut put = |k: &str| {
            m.insert(k.to_owned(), Value::String(String::new()));
        };
        match self {
            Kind::Login => {
                put(keys::URL);
                put(keys::USERNAME);
                put(keys::PASSWORD);
                put(keys::COMMENTS);
            }
            Kind::Note => put(keys::NOTE),
            Kind::ApiKey => {
                put(keys::KEY);
                put(keys::COMMENTS);
                put(keys::EXPIRES_ON);
            }
            Kind::Other(_) => {}
        }
        m
    }
}

/// What `{:?}` shows in place of a text that must not be printed: whether there is one, not what it
/// is. A `Debug` that printed passwords would put them in a log, a panic message or the output of
/// a failed `assert_eq!` the first time somebody wrote `{:?}`.
pub(crate) fn redacted(text: &str) -> &'static str {
    if text.is_empty() {
        "<empty>"
    } else {
        "<redacted>"
    }
}

/// The fields a person edits, all as text. Each kind uses its own: a login the first four, a note
/// `note`, an API key `key`, `comments` and `expires_on`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Fields {
    /// Web address (login).
    pub url: String,
    /// User name or email (login).
    pub username: String,
    /// Password (login).
    pub password: String,
    /// Comments (login and API key).
    pub comments: String,
    /// Content (note).
    pub note: String,
    /// The key itself (API key).
    pub key: String,
    /// Expiry date, `YYYY-MM-DD`, or empty (API key).
    pub expires_on: String,
}

impl std::fmt::Debug for Fields {
    /// Shows which fields are filled in, never what is in them.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fields")
            .field("url", &redacted(&self.url))
            .field("username", &redacted(&self.username))
            .field("password", &redacted(&self.password))
            .field("comments", &redacted(&self.comments))
            .field("note", &redacted(&self.note))
            .field("key", &redacted(&self.key))
            .field("expires_on", &redacted(&self.expires_on))
            .finish()
    }
}

impl zeroize::Zeroize for Fields {
    /// Wipes every field. (Not `ZeroizeOnDrop`: `Fields` is built with `..Fields::default()`, which
    /// a type with a destructor does not allow. Whoever holds the fields wipes them.)
    fn zeroize(&mut self) {
        self.url.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.comments.zeroize();
        self.note.zeroize();
        self.key.zeroize();
        self.expires_on.zeroize();
    }
}

/// One secret.
#[derive(Clone, PartialEq)]
pub struct Secret {
    /// Unique id (a UUID).
    pub id: String,
    /// Name shown in lists (the title, for an API key).
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// When it was made, in milliseconds since 1970.
    pub created_at: i64,
    /// When it last changed, in milliseconds since 1970.
    pub updated_at: i64,
    data: Map<String, Value>,
}

impl std::fmt::Debug for Secret {
    /// Shows what identifies it and when it changed; neither its name nor its fields.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("id", &self.id)
            .field("name", &redacted(&self.name))
            .field("kind", &self.kind)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field(
                "data",
                &format_args!("<{} fields, redacted>", self.data.len()),
            )
            .finish()
    }
}

impl Drop for Secret {
    /// Wipes what was decrypted, as far as Rust can: the text of every field.
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.id.zeroize();
        self.name.zeroize();
        wipe_map(&mut self.data);
    }
}

fn wipe_map(map: &mut Map<String, Value>) {
    map.iter_mut().for_each(|(_, v)| wipe_json(v));
}

/// Wipes every text in a JSON value, as far as Rust can: for a value that held decrypted secrets
/// and is about to be dropped.
pub(crate) fn wipe_json(v: &mut Value) {
    use zeroize::Zeroize;
    match v {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(wipe_json),
        Value::Object(o) => wipe_map(o),
        _ => {}
    }
}

/// The time now, in milliseconds since 1970.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl Secret {
    /// A new secret of a kind with these fields.
    pub fn new(kind: Kind, name: &str, fields: &Fields) -> Self {
        let now = now_ms();
        let mut s = Secret {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_owned(),
            data: kind.default_data(),
            kind,
            created_at: now,
            updated_at: now,
        };
        s.set_fields(fields);
        s
    }

    /// A text field of `data`, or "" if absent.
    pub fn text(&self, key: &str) -> &str {
        self.data.get(key).and_then(Value::as_str).unwrap_or("")
    }

    /// The fields as a person edits them.
    pub fn fields(&self) -> Fields {
        Fields {
            url: self.text(keys::URL).to_owned(),
            username: self.text(keys::USERNAME).to_owned(),
            password: self.text(keys::PASSWORD).to_owned(),
            comments: self.text(keys::COMMENTS).to_owned(),
            note: self.text(keys::NOTE).to_owned(),
            key: self.text(keys::KEY).to_owned(),
            expires_on: self.text(keys::EXPIRES_ON).to_owned(),
        }
    }

    /// Writes the fields that belong to this kind. Others are left alone.
    pub fn set_fields(&mut self, f: &Fields) {
        let mut put = |k: &str, v: &str| {
            self.data.insert(k.to_owned(), Value::String(v.to_owned()));
        };
        match self.kind {
            Kind::Login => {
                put(keys::URL, &f.url);
                put(keys::USERNAME, &f.username);
                put(keys::PASSWORD, &f.password);
                put(keys::COMMENTS, &f.comments);
            }
            Kind::Note => put(keys::NOTE, &f.note),
            Kind::ApiKey => {
                put(keys::KEY, &f.key);
                put(keys::COMMENTS, &f.comments);
                put(keys::EXPIRES_ON, &f.expires_on);
            }
            Kind::Other(_) => {}
        }
    }

    /// Changes name and fields, and the time of the change.
    pub fn update(&mut self, name: &str, fields: &Fields) {
        name.clone_into(&mut self.name);
        self.set_fields(fields);
        self.updated_at = now_ms();
    }

    /// What is written to the vault.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "type": self.kind.as_str(),
            "data": self.data,
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
        })
    }

    /// Reads a secret of either version. A missing id or time is made up, as MimiDesktop does.
    pub fn from_json(v: &Value) -> Self {
        let kind = Kind::parse(v.get("type").and_then(Value::as_str).unwrap_or("password"));
        let mut data = kind.default_data();
        let str_of = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        match v.get("data").and_then(Value::as_object) {
            Some(d) => data.extend(d.iter().map(|(k, x)| (k.clone(), x.clone()))),
            None => {
                // Version 1: the fields were beside the name.
                let mut put = |k: &str, val: Option<String>| {
                    data.insert(k.to_owned(), Value::String(val.unwrap_or_default()));
                };
                match kind {
                    Kind::Note => put(keys::NOTE, str_of("note")),
                    Kind::ApiKey => {
                        put(keys::KEY, str_of("password"));
                        put(keys::COMMENTS, str_of("comments"));
                        put(keys::EXPIRES_ON, str_of("expiresOn"));
                    }
                    Kind::Login => {
                        put(keys::URL, str_of("url"));
                        put(keys::USERNAME, str_of("username"));
                        put(keys::PASSWORD, str_of("password"));
                        put(keys::COMMENTS, str_of("comments"));
                    }
                    Kind::Other(_) => {}
                }
            }
        }
        let now = now_ms();
        let time = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
                .unwrap_or(now)
        };
        Secret {
            id: str_of("id").unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            name: str_of("name").unwrap_or_default(),
            kind,
            created_at: time("createdAt"),
            updated_at: time("updatedAt"),
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_1_login_is_lifted_into_data() {
        let v = json!({"id":"a","name":"Gmail","url":"u","username":"me","password":"pw","comments":"c","createdAt":1,"updatedAt":2});
        let s = Secret::from_json(&v);
        assert_eq!(s.kind, Kind::Login);
        assert_eq!(s.text(keys::PASSWORD), "pw");
        assert_eq!(s.created_at, 1);
        assert_eq!(s.to_json()["data"]["username"], "me");
    }

    #[test]
    fn a_version_1_api_key_keeps_its_key_in_password() {
        let v =
            json!({"id":"a","name":"k","type":"apikey","password":"sk-1","expiresOn":"2030-01-02"});
        let s = Secret::from_json(&v);
        assert_eq!(s.text(keys::KEY), "sk-1");
        assert_eq!(s.text(keys::EXPIRES_ON), "2030-01-02");
    }

    #[test]
    fn unknown_fields_survive() {
        let v = json!({"id":"a","name":"n","type":"note","data":{"note":"x","extra":5},"createdAt":1,"updatedAt":1});
        let s = Secret::from_json(&v);
        assert_eq!(s.to_json()["data"]["extra"], 5);
    }

    #[test]
    fn editing_a_note_leaves_other_kinds_fields_out() {
        let mut s = Secret::new(
            Kind::Note,
            "n",
            &Fields {
                note: "hi".into(),
                url: "ignored".into(),
                ..Fields::default()
            },
        );
        assert!(s.to_json()["data"].get("url").is_none());
        s.update(
            "n2",
            &Fields {
                note: "yo".into(),
                ..Fields::default()
            },
        );
        assert_eq!(s.text(keys::NOTE), "yo");
        assert_eq!(s.name, "n2");
    }

    #[test]
    fn wiping_json_and_fields_empties_every_text() {
        use zeroize::Zeroize;
        let mut v = json!({"a": "secret", "b": ["x", {"c": "deeper"}], "n": 5});
        wipe_json(&mut v);
        assert_eq!(v, json!({"a": "", "b": ["", {"c": ""}], "n": 5}));

        let mut f = Fields {
            url: "u".into(),
            username: "n".into(),
            password: "p".into(),
            comments: "c".into(),
            note: "t".into(),
            key: "k".into(),
            expires_on: "2030-01-01".into(),
        };
        f.zeroize();
        assert_eq!(f, Fields::default());
    }

    #[test]
    fn debug_output_never_holds_what_is_in_a_secret() {
        let fields = Fields {
            url: "https://bank.example".into(),
            username: "marty-the-user".into(),
            password: "hunter2-the-password".into(),
            comments: "the-comment".into(),
            note: "the-private-note".into(),
            key: "sk-the-api-key".into(),
            expires_on: String::new(),
        };
        let secret = Secret::new(Kind::Login, "My Bank Name", &fields);
        let shown = format!("{fields:?} {secret:?} {:?}", Some(&secret));
        for hidden in [
            "bank.example",
            "marty-the-user",
            "hunter2",
            "the-comment",
            "the-private-note",
            "sk-the-api-key",
            "My Bank Name",
        ] {
            assert!(!shown.contains(hidden), "{hidden} was printed: {shown}");
        }
        // What helps to tell them apart is still there.
        assert!(shown.contains(&secret.id) && shown.contains("Login"));
        assert!(
            shown.contains("password: \"<redacted>\"") || shown.contains("password: <redacted>")
        );
        assert!(shown.contains("expires_on: \"<empty>\"") || shown.contains("expires_on: <empty>"));
        // And it is still comparable: only the printing changed.
        assert_eq!(fields, fields.clone());
    }
}

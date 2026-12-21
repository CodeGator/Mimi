//! How imported entries are matched with existing ones, and how a match is merged: what is
//! imported replaces what is there where it has a value (an empty value keeps what is there),
//! and comments and notes that differ are appended.

use crate::exchange::Imported;
use crate::secret::{Fields, Kind, Secret, keys};

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// The imported value if it has any text, else the existing one.
fn pick(existing: &str, imported: &str) -> String {
    let i = imported.trim();
    if i.is_empty() {
        existing.to_owned()
    } else {
        i.to_owned()
    }
}

/// [`pick`] for a password or a key: what the file has is used exactly as written, spaces at the
/// ends included, because trimming would change the secret itself. A blank value in the file still
/// leaves the existing one in place.
fn pick_exact(existing: &str, imported: &str) -> String {
    if imported.trim().is_empty() {
        existing.to_owned()
    } else {
        imported.to_owned()
    }
}

/// Two texts as one: either if the other is empty or inside it, otherwise both with `joiner`.
fn combine(existing: &str, imported: &str, joiner: &str) -> String {
    let (e, i) = (existing.trim(), imported.trim());
    if e.is_empty() || i.is_empty() {
        return pick(e, i);
    }
    if e == i || e.contains(i) || i.contains(e) {
        return if e.chars().count() >= i.chars().count() {
            e
        } else {
            i
        }
        .to_owned();
    }
    format!("{e}{joiner}{i}")
}

/// The login with this name and URL (ignoring case and surrounding spaces).
pub fn find_login<'a>(secrets: &'a [Secret], imported: &Imported) -> Option<&'a Secret> {
    secrets.iter().find(|s| {
        s.kind == Kind::Login
            && norm(&s.name) == norm(&imported.name)
            && norm(s.text(keys::URL)) == norm(&imported.fields.url)
    })
}

/// The existing secret an import of this kind matches: a login by name and URL, a note or an API
/// key by name.
pub fn find<'a>(kind: &Kind, secrets: &'a [Secret], imported: &Imported) -> Option<&'a Secret> {
    match kind {
        Kind::Login => find_login(secrets, imported),
        Kind::Note | Kind::ApiKey => secrets
            .iter()
            .find(|s| &s.kind == kind && norm(&s.name) == norm(&imported.name)),
        Kind::Other(_) => None,
    }
}

/// The name and fields an existing secret gets from a merge with an imported one.
pub fn merged(existing: &Secret, imported: &Imported) -> (String, Fields) {
    let ex = existing.fields();
    let im = &imported.fields;
    let name = pick(&existing.name, &imported.name);
    let fields = match existing.kind {
        Kind::Login => Fields {
            url: pick(&ex.url, &im.url),
            username: pick(&ex.username, &im.username),
            password: pick_exact(&ex.password, &im.password),
            comments: combine(&ex.comments, &im.comments, "\n"),
            ..Fields::default()
        },
        Kind::Note => Fields {
            note: combine(&ex.note, &im.note, "\n\n"),
            ..Fields::default()
        },
        Kind::ApiKey => Fields {
            key: pick_exact(&ex.key, &im.key),
            comments: combine(&ex.comments, &im.comments, "\n"),
            expires_on: pick(&ex.expires_on, &im.expires_on),
            ..Fields::default()
        },
        Kind::Other(_) => ex,
    };
    (name, fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported(name: &str, f: Fields) -> Imported {
        Imported {
            name: name.into(),
            fields: f,
        }
    }

    #[test]
    fn a_login_matches_on_name_and_url() {
        let a = Secret::new(
            Kind::Login,
            "Gmail",
            &Fields {
                url: "https://MAIL.com ".into(),
                ..Fields::default()
            },
        );
        let list = vec![a];
        let same = imported(
            " gmail",
            Fields {
                url: "https://mail.com".into(),
                ..Fields::default()
            },
        );
        assert!(find_login(&list, &same).is_some());
        let other = imported(
            "gmail",
            Fields {
                url: "https://other.com".into(),
                ..Fields::default()
            },
        );
        assert!(find_login(&list, &other).is_none());
    }

    #[test]
    fn imported_text_fills_in_and_comments_are_appended() {
        let ex = Secret::new(
            Kind::Login,
            "A",
            &Fields {
                username: "old".into(),
                password: "pw".into(),
                comments: "one".into(),
                ..Fields::default()
            },
        );
        let (name, f) = merged(
            &ex,
            &imported(
                "",
                Fields {
                    username: "new".into(),
                    comments: "two".into(),
                    ..Fields::default()
                },
            ),
        );
        assert_eq!(name, "A");
        assert_eq!((f.username.as_str(), f.password.as_str()), ("new", "pw"));
        assert_eq!(f.comments, "one\ntwo");
    }

    #[test]
    fn comments_inside_each_other_are_not_doubled() {
        let ex = Secret::new(
            Kind::Login,
            "A",
            &Fields {
                comments: "alpha beta".into(),
                ..Fields::default()
            },
        );
        let (_, f) = merged(
            &ex,
            &imported(
                "A",
                Fields {
                    comments: "alpha".into(),
                    ..Fields::default()
                },
            ),
        );
        assert_eq!(f.comments, "alpha beta");
    }

    #[test]
    fn notes_join_with_a_blank_line() {
        let ex = Secret::new(
            Kind::Note,
            "N",
            &Fields {
                note: "first".into(),
                ..Fields::default()
            },
        );
        let (_, f) = merged(
            &ex,
            &imported(
                "N",
                Fields {
                    note: "second".into(),
                    ..Fields::default()
                },
            ),
        );
        assert_eq!(f.note, "first\n\nsecond");
    }

    #[test]
    fn api_keys_keep_their_expiry_unless_a_new_one_comes() {
        let ex = Secret::new(
            Kind::ApiKey,
            "K",
            &Fields {
                key: "k1".into(),
                expires_on: "2030-01-01".into(),
                ..Fields::default()
            },
        );
        let (_, f) = merged(
            &ex,
            &imported(
                "K",
                Fields {
                    key: "k2".into(),
                    ..Fields::default()
                },
            ),
        );
        assert_eq!(
            (f.key.as_str(), f.expires_on.as_str()),
            ("k2", "2030-01-01")
        );
    }

    #[test]
    fn a_password_or_key_with_spaces_at_the_ends_is_merged_as_written() {
        let existing = Secret::new(
            Kind::Login,
            "Site",
            &Fields {
                password: "old".into(),
                ..Fields::default()
            },
        );
        let file = imported(
            "Site",
            Fields {
                password: "  spaced out  ".into(),
                ..Fields::default()
            },
        );
        assert_eq!(merged(&existing, &file).1.password, "  spaced out  ");

        // A blank password in the file keeps the existing one.
        let blank = imported(
            "Site",
            Fields {
                password: "   ".into(),
                ..Fields::default()
            },
        );
        assert_eq!(merged(&existing, &blank).1.password, "old");

        let key = Secret::new(Kind::ApiKey, "K", &Fields::default());
        let file = imported(
            "K",
            Fields {
                key: " sk-1 ".into(),
                ..Fields::default()
            },
        );
        assert_eq!(merged(&key, &file).1.key, " sk-1 ");
    }
}

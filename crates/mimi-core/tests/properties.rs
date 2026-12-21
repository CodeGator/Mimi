//! Property tests: rules that must hold for any input, checked on many made-up ones.
//!
//! The ordinary tests check the cases somebody thought of. These check the rules those cases are
//! examples of: that what is exported can be imported again, that nothing is lost by merging or by
//! a trip through the vault's JSON, that encryption cannot be tampered with, and that no text or
//! file a stranger could hand to Mimi makes it panic.
//!
//! A failing property is shrunk to a small example and written to `proptest-regressions/`, which is
//! kept in git so that the example is tried first from then on.

use std::path::PathBuf;

use mimi_core::config::Config;
use mimi_core::crypto::{self, Key};
use mimi_core::exchange::{self, ExportKind, Imported, Read};
use mimi_core::lastpass;
use mimi_core::merge;
use mimi_core::password::{self, Charset};
use mimi_core::query;
use mimi_core::secret::{Fields, Kind, Secret};
use mimi_core::vault::{self, Vault};
use mimi_core::{Error, backup};
use proptest::prelude::*;
use serde_json::{Value, json};
use zeroize::Zeroizing;

// ----- what is made up -----

fn kind() -> impl Strategy<Value = ExportKind> {
    prop_oneof![
        Just(ExportKind::Logins),
        Just(ExportKind::Notes),
        Just(ExportKind::ApiKeys),
    ]
}

fn fields() -> impl Strategy<Value = Fields> {
    (
        any::<String>(),
        any::<String>(),
        any::<String>(),
        any::<String>(),
        any::<String>(),
        any::<String>(),
        any::<String>(),
    )
        .prop_map(
            |(url, username, password, comments, note, key, expires_on)| Fields {
                url,
                username,
                password,
                comments,
                note,
                key,
                expires_on,
            },
        )
}

fn secret_kind(kind: ExportKind) -> Kind {
    match kind {
        ExportKind::Logins => Kind::Login,
        ExportKind::Notes => Kind::Note,
        ExportKind::ApiKeys => Kind::ApiKey,
    }
}

/// The fields a kind of entry keeps, and nothing else.
fn kept(kind: ExportKind, f: &Fields) -> Fields {
    match kind {
        ExportKind::Logins => Fields {
            url: f.url.clone(),
            username: f.username.clone(),
            password: f.password.clone(),
            comments: f.comments.clone(),
            ..Fields::default()
        },
        ExportKind::Notes => Fields {
            note: f.note.clone(),
            ..Fields::default()
        },
        ExportKind::ApiKeys => Fields {
            key: f.key.clone(),
            comments: f.comments.clone(),
            expires_on: f.expires_on.clone(),
            ..Fields::default()
        },
    }
}

fn entries() -> impl Strategy<Value = Vec<(String, Fields)>> {
    prop::collection::vec((any::<String>(), fields()), 0..5)
}

fn secrets_of(kind: ExportKind, entries: &[(String, Fields)]) -> Vec<Secret> {
    entries
        .iter()
        .map(|(name, f)| Secret::new(secret_kind(kind), name, f))
        .collect()
}

fn same_entries(kind: ExportKind, read: &[Imported], made: &[(String, Fields)]) -> bool {
    read.len() == made.len()
        && read
            .iter()
            .zip(made)
            .all(|(r, (name, f))| r.name == *name && r.fields == kept(kind, f))
}

// ----- export and import -----

proptest! {
    /// What is exported can be imported again, whatever the text in it: any Unicode, empty,
    /// control characters, quotes and braces.
    #[test]
    fn a_plain_export_reads_back_as_it_was(kind in kind(), made in entries()) {
        let secrets = secrets_of(kind, &made);
        let refs: Vec<&Secret> = secrets.iter().collect();
        let text = exchange::export(kind, &refs, None).unwrap();
        let Ok(Read::Items(items)) = exchange::read(&text, kind) else {
            return Err(TestCaseError::fail("a plain export was not read as items"));
        };
        prop_assert!(same_entries(kind, &items, &made));
    }
}

proptest! {
    // Each case derives three keys with 600,000 rounds, so only a few. PROPTEST_CASES
    // overrides this number, which is why the test is also ignored: it runs only when
    // asked for (`-- --ignored`), never in a plain `cargo test` or in CI.
    #![proptest_config(ProptestConfig::with_cases(6))]

    /// The same through a password, which also has to be the right one.
    #[test]
    #[ignore = "slow: derives three PBKDF2 keys per case; run with --ignored"]
    fn an_encrypted_export_reads_back_with_its_password_only(
        kind in kind(),
        made in prop::collection::vec((any::<String>(), fields()), 0..3),
        password in any::<String>().prop_filter("not blank", |p| !p.trim().is_empty()),
        other in any::<String>().prop_filter("not blank", |p| !p.trim().is_empty()),
    ) {
        let secrets = secrets_of(kind, &made);
        let refs: Vec<&Secret> = secrets.iter().collect();
        let text = exchange::export(kind, &refs, Some(&password)).unwrap();
        prop_assert!(matches!(exchange::read(&text, kind), Ok(Read::NeedsPassword)));
        let items = exchange::read_encrypted(&text, &password, kind).unwrap();
        prop_assert!(same_entries(kind, &items, &made));
        if other != password {
            prop_assert!(exchange::read_encrypted(&text, &other, kind).is_err());
        }
    }
}

// ----- merging -----

fn login(name: &str, f: &Fields) -> Secret {
    Secret::new(Kind::Login, name, f)
}

fn imported(name: &str, f: &Fields) -> Imported {
    Imported {
        name: name.to_owned(),
        fields: f.clone(),
    }
}

proptest! {
    /// A password is used as it is written, spaces at the ends included: merging must never be
    /// what changes it. Only a blank one in the file leaves the existing password in place.
    #[test]
    fn merging_never_alters_a_password_or_key(
        existing in fields(), file in fields(), name in any::<String>(),
    ) {
        let (_, login_fields) = merge::merged(&login(&name, &existing), &imported(&name, &file));
        let wanted = if file.password.trim().is_empty() { &existing.password } else { &file.password };
        prop_assert_eq!(&login_fields.password, wanted);

        let key = |f: &Fields| Fields { key: f.key.clone(), ..Fields::default() };
        let (_, key_fields) = merge::merged(
            &Secret::new(Kind::ApiKey, &name, &key(&existing)),
            &imported(&name, &key(&file)),
        );
        let wanted = if file.key.trim().is_empty() { &existing.key } else { &file.key };
        prop_assert_eq!(&key_fields.key, wanted);
    }

    /// Merging the same file again changes nothing, so importing twice is harmless.
    #[test]
    fn merging_twice_is_merging_once(existing in fields(), file in fields(), name in any::<String>()) {
        for kind in [Kind::Login, Kind::Note, Kind::ApiKey] {
            let once = merge::merged(&Secret::new(kind.clone(), &name, &existing), &imported(&name, &file));
            let again = merge::merged(&Secret::new(kind, &once.0, &once.1), &imported(&name, &file));
            prop_assert_eq!(&again, &once);
        }
    }

    /// Comments and notes are joined, never dropped.
    #[test]
    fn merging_keeps_both_comments(existing in fields(), file in fields(), name in any::<String>()) {
        let (_, f) = merge::merged(&login(&name, &existing), &imported(&name, &file));
        prop_assert!(f.comments.contains(existing.comments.trim()));
        prop_assert!(f.comments.contains(file.comments.trim()));
    }
}

// ----- the vault's JSON -----

fn json_leaf() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i32>().prop_map(Value::from),
        any::<String>().prop_map(Value::from),
    ]
}

fn json_value() -> impl Strategy<Value = Value> {
    json_leaf().prop_recursive(2, 12, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..3).prop_map(Value::Array),
            prop::collection::btree_map(any::<String>(), inner, 0..3)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

proptest! {
    /// A secret survives a trip through the JSON the vault stores, and so does anything in it that
    /// this version does not know: a vault written by a later version loses nothing here.
    #[test]
    fn a_secret_survives_the_vaults_json_with_unknown_fields(
        id in any::<String>(),
        name in any::<String>(),
        kind in prop_oneof![
            Just("password".to_owned()), Just("note".to_owned()), Just("apikey".to_owned()),
            any::<String>(),
        ],
        data in prop::collection::btree_map(any::<String>(), json_value(), 0..5),
        created in -1_000_000_000_000_i64..1_000_000_000_000,
        updated in -1_000_000_000_000_i64..1_000_000_000_000,
    ) {
        let stored = json!({
            "id": id, "name": name, "type": kind,
            "data": data, "createdAt": created, "updatedAt": updated,
        });
        let secret = Secret::from_json(&stored);
        let written = secret.to_json();
        prop_assert_eq!(Secret::from_json(&written), secret);
        for (key, value) in &data {
            prop_assert_eq!(&written["data"][key], value, "field {:?} was changed", key);
        }
        prop_assert_eq!(&written["id"], &stored["id"]);
        prop_assert_eq!(&written["type"], &stored["type"]);
    }
}

// ----- encryption -----

fn key() -> impl Strategy<Value = Key> {
    any::<[u8; 32]>().prop_map(Zeroizing::new)
}

proptest! {
    #[test]
    fn what_is_encrypted_decrypts_and_nothing_else_does(
        key_a in key(), key_b in key(),
        text in any::<String>(),
        aad in prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
        other_aad in prop::collection::vec(any::<u8>(), 0..32),
        flip in any::<prop::sample::Index>(),
        change in 1u8..=255,
        cut in any::<prop::sample::Index>(),
    ) {
        let sealed = crypto::encrypt(&key_a, &text, aad.as_deref()).unwrap();
        prop_assert_eq!(&*crypto::decrypt(&key_a, &sealed, aad.as_deref()).unwrap(), &text);

        // Every time is a new IV, so the same text never looks the same twice.
        prop_assert_ne!(&crypto::encrypt(&key_a, &text, aad.as_deref()).unwrap(), &sealed);

        // Any changed byte, anywhere (IV, text or tag), is noticed.
        let mut tampered = sealed.clone();
        let at = flip.index(tampered.len());
        tampered[at] ^= change;
        prop_assert!(matches!(
            crypto::decrypt(&key_a, &tampered, aad.as_deref()),
            Err(Error::InvalidPassword)
        ));

        // So is a cut, which may be reported as a short file or as a failed check.
        let shorter = &sealed[..cut.index(sealed.len())];
        prop_assert!(crypto::decrypt(&key_a, shorter, aad.as_deref()).is_err());

        // Another key, or another header, does not open it.
        if *key_a != *key_b {
            prop_assert!(crypto::decrypt(&key_b, &sealed, aad.as_deref()).is_err());
        }
        if other_aad != aad.unwrap_or_default() {
            prop_assert!(crypto::decrypt(&key_a, &sealed, Some(&other_aad)).is_err());
        }
    }
}

// ----- lists and the generator -----

proptest! {
    /// Every page is inside the list, the pages together are the list, and no page number or page
    /// size, however absurd, panics.
    #[test]
    fn paging_covers_the_list_exactly_once(len in 0usize..300, page in any::<usize>(), size in any::<usize>()) {
        let items: Vec<usize> = (0..len).collect();
        let (slice, shown, pages) = query::page(&items, page, size);
        prop_assert!(pages >= 1 && (1..=pages).contains(&shown));
        prop_assert!(slice.len() <= size.max(1));

        let mut all = Vec::new();
        for n in 1..=pages {
            let (part, got, _) = query::page(&items, n, size);
            prop_assert_eq!(got, n);
            prop_assert!(len == 0 || !part.is_empty(), "no page is empty");
            all.extend_from_slice(part);
        }
        prop_assert_eq!(all, items);
    }

    #[test]
    fn a_generated_password_has_the_length_and_only_the_characters_asked_for(
        length in 0usize..200,
        upper in any::<bool>(), lower in any::<bool>(), numbers in any::<bool>(), symbols in any::<bool>(),
    ) {
        let set = Charset { upper, lower, numbers, symbols };
        let made = password::generate(length, set);
        if !(upper || lower || numbers || symbols) {
            prop_assert!(made.is_empty());
        } else {
            prop_assert_eq!(
                made.chars().count(),
                length.clamp(password::MIN_GENERATED, password::MAX_GENERATED)
            );
            prop_assert!(made.chars().all(|c| {
                (c.is_ascii_uppercase() && upper)
                    || (c.is_ascii_lowercase() && lower)
                    || (c.is_ascii_digit() && numbers)
                    || (!c.is_ascii_alphanumeric() && symbols)
            }), "{made:?} with {set:?}");
        }
    }
}

// ----- nothing a stranger hands over makes Mimi panic -----

/// A real vault file (made by MimiDesktop's own code) to damage.
fn real_vault() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vault-v2.enc");
    std::fs::read(path).unwrap()
}

/// What damage does to bytes: some cut out, some put in.
fn damaged(original: &[u8], from: usize, len: usize, put: &[u8]) -> Vec<u8> {
    let from = from % (original.len() + 1);
    let to = (from + len).min(original.len());
    [&original[..from], put, &original[to..]].concat()
}

proptest! {
    #[test]
    fn arbitrary_text_is_read_or_refused_never_a_panic(text in any::<String>(), kind in kind(), pw in any::<String>()) {
        let _ = exchange::read(&text, kind);
        // (A password only matters once the text looks like an encrypted export.)
        let _ = exchange::read_encrypted(&text, &pw, kind);
        let _ = lastpass::parse(&text);
        let _ = password::strength(&text);
        let _ = password::guessable(&text);
        let _ = vault::check_new_master_password(&text);
        let _ = Config::parse_backup(text.as_bytes());
        let _ = Vault::check_file_bytes(text.as_bytes());
    }

    #[test]
    fn arbitrary_bytes_are_never_a_panic(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = Vault::check_file_bytes(&bytes);
        let _ = Config::parse_backup(&bytes);
    }

    /// Files that are nearly right reach the code that arbitrary bytes never get to.
    #[test]
    fn a_damaged_vault_file_is_accepted_or_refused_never_a_panic(
        from in any::<usize>(), len in 0usize..64, put in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let _ = Vault::check_file_bytes(&damaged(&real_vault(), from, len, &put));
    }

    #[test]
    fn a_damaged_export_is_read_or_refused_never_a_panic(
        kind in kind(), made in entries(),
        from in any::<usize>(), len in 0usize..64, put in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let secrets = secrets_of(kind, &made);
        let refs: Vec<&Secret> = secrets.iter().collect();
        let text = exchange::export(kind, &refs, None).unwrap();
        let hurt = String::from_utf8_lossy(&damaged(text.as_bytes(), from, len, &put)).into_owned();
        let _ = exchange::read(&hurt, kind);
    }

    /// Whatever a LastPass file holds, what comes out has a name to show.
    #[test]
    fn lastpass_logins_always_have_a_name_and_an_address(text in any::<String>()) {
        for login in lastpass::parse(&text) {
            prop_assert!(!login.name.is_empty());
            prop_assert!(!login.fields.url.is_empty());
        }
    }
}

proptest! {
    // Files are made and read for each case.
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A zip of any contents is read or refused, and what is taken is only what its names say.
    #[test]
    fn a_zip_with_any_names_and_contents_is_read_or_refused(
        entries in prop::collection::vec(("[ -~]{0,16}", prop::collection::vec(any::<u8>(), 0..64)), 0..5),
    ) {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("mimi-prop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in &entries {
            if zip.start_file(name.as_str(), options).is_ok() {
                zip.write_all(bytes).unwrap();
            }
        }
        zip.finish().unwrap();
        if let Ok(read) = backup::read(&path) {
            // Only an entry that is exactly `vault.enc` can be the vault.
            let wanted = entries.iter().any(|(n, _)| n == "vault.enc");
            prop_assert_eq!(read.vault.is_some(), wanted);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

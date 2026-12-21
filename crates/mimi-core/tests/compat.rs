//! Compatibility with MimiDesktop (the Electron app).
//!
//! `tests/fixtures` holds files that MimiDesktop's own code wrote (`node tools/compat.mjs make`):
//! these tests open them. The last test writes files into `target/tmp/compat` for MimiDesktop's
//! code to open (`node tools/compat.mjs check`), so that both directions are checked.

use std::fs;
use std::path::{Path, PathBuf};

use mimi_core::exchange::{self, ExportKind, Read};
use mimi_core::secret::{Fields, Kind};
use mimi_core::vault::Vault;
use mimi_core::{Error, backup, config};

const MASTER: &str = "compat master pw ✓ 1";
const EXPORT_PW: &str = "export pw ✓";
const PASSWORD: &str = "p@ss wörd \"q\" \\ ✓";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A copy of a fixture in a folder of its own, as unlocking may rewrite the file.
fn scratch_copy(name: &str) -> (PathBuf, PathBuf) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mimi-compat-{}-{n}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vault.enc");
    fs::copy(fixture(name), &path).unwrap();
    (dir, path)
}

#[test]
fn opens_a_format_2_vault_written_by_mimidesktop() {
    let (dir, path) = scratch_copy("vault-v2.enc");
    let mut v = Vault::new(&path);
    assert!(matches!(
        v.unlock("wrong password!!"),
        Err(Error::InvalidPassword)
    ));
    assert!(!v.unlock(MASTER).unwrap().created);
    let secrets = v.secrets().unwrap();
    assert_eq!(secrets.len(), 3);
    let login = secrets.iter().find(|s| s.kind == Kind::Login).unwrap();
    assert_eq!(login.name, "Gmail ✓");
    assert_eq!(login.text("url"), "https://mail.example");
    assert_eq!(login.text("username"), "me@example.com");
    assert_eq!(login.text("password"), PASSWORD);
    assert_eq!(login.text("comments"), "line 1\nline 2");
    let note = secrets.iter().find(|s| s.kind == Kind::Note).unwrap();
    assert_eq!(note.text("note"), "Dear diary,\n\ttoday… 😀");
    let key = secrets.iter().find(|s| s.kind == Kind::ApiKey).unwrap();
    assert_eq!(
        (key.text("key"), key.text("expiresOn")),
        ("sk-test-123", "2031-02-03")
    );
    assert_eq!(v.data_version(), Some(2));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_vault_mimi_has_saved_still_opens_and_keeps_its_secrets() {
    let (dir, path) = scratch_copy("vault-v2.enc");
    let mut v = Vault::new(&path);
    v.unlock(MASTER).unwrap();
    v.create_secret(
        Kind::Note,
        "added",
        &Fields {
            note: "n".into(),
            ..Fields::default()
        },
    )
    .unwrap();
    v.lock();
    v.unlock(MASTER).unwrap();
    assert_eq!(v.secrets().unwrap().len(), 4);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn vault_files_written_by_mimidesktop_pass_the_restore_check() {
    for (name, version) in [("vault-v1.enc", 1), ("vault-v2.enc", 2)] {
        let bytes = fs::read(fixture(name)).unwrap();
        assert_eq!(
            Vault::check_file_bytes(&bytes).unwrap().version,
            version,
            "{name}"
        );
    }
}

#[test]
fn opens_a_format_1_vault_upgrades_it_and_keeps_a_copy() {
    let (dir, path) = scratch_copy("vault-v1.enc");
    let original = fs::read(&path).unwrap();
    let mut v = Vault::new(&path);
    v.unlock(MASTER).unwrap();
    assert_eq!(v.secrets().unwrap().len(), 2);
    assert_eq!(v.secrets().unwrap()[0].text("password"), "oldpw");
    assert_eq!(v.secrets().unwrap()[0].created_at, 1000);
    assert_eq!(v.file_info().unwrap().version, 2, "rewritten as format 2");
    assert_eq!(fs::read(dir.join("vault.enc.v1.bak")).unwrap(), original);
    v.lock();
    v.unlock(MASTER).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_exports_written_by_mimidesktop() {
    let plain = fs::read_to_string(fixture("logins-plain.json")).unwrap();
    let Read::Items(items) = exchange::read(&plain, ExportKind::Logins).unwrap() else {
        panic!()
    };
    assert_eq!(
        (items[0].name.as_str(), items[0].fields.password.as_str()),
        ("Gmail ✓", PASSWORD)
    );

    let sealed = fs::read_to_string(fixture("logins-encrypted.json")).unwrap();
    assert_eq!(
        exchange::read(&sealed, ExportKind::Logins).unwrap(),
        Read::NeedsPassword
    );
    let items = exchange::read_encrypted(&sealed, EXPORT_PW, ExportKind::Logins).unwrap();
    assert_eq!(items[0].fields.password, PASSWORD);
    assert!(exchange::read_encrypted(&sealed, "wrong", ExportKind::Logins).is_err());

    let keys = fs::read_to_string(fixture("apikeys-encrypted.json")).unwrap();
    let items = exchange::read_encrypted(&keys, EXPORT_PW, ExportKind::ApiKeys).unwrap();
    assert_eq!(
        (
            items[0].fields.key.as_str(),
            items[0].fields.expires_on.as_str()
        ),
        ("sk-test-123", "2031-02-03")
    );
    assert!(
        matches!(
            exchange::read(&keys, ExportKind::Notes),
            Ok(Read::NeedsPassword)
        ),
        "type is checked after the password"
    );
}

/// Writes what Mimi makes, for `node tools/compat.mjs check` to open.
#[test]
fn writes_files_for_mimidesktop_to_open() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compat");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let mut v = Vault::new(dir.join("vault.enc"));
    v.unlock(MASTER).unwrap();
    let login = v
        .create_secret(
            Kind::Login,
            "Mail ✓",
            &Fields {
                url: "https://m".into(),
                username: "u".into(),
                password: PASSWORD.into(),
                comments: "a\nb".into(),
                ..Fields::default()
            },
        )
        .unwrap();
    v.create_secret(
        Kind::Note,
        "note",
        &Fields {
            note: "text".into(),
            ..Fields::default()
        },
    )
    .unwrap();
    v.create_secret(
        Kind::ApiKey,
        "key",
        &Fields {
            key: "sk".into(),
            expires_on: "2031-02-03".into(),
            ..Fields::default()
        },
    )
    .unwrap();
    v.lock();

    let text = exchange::export(ExportKind::Logins, &[&login], Some(EXPORT_PW)).unwrap();
    fs::write(dir.join("export-encrypted.json"), text).unwrap();

    let mut settings = config::Config::default();
    settings.set_theme(config::Theme::Light);
    settings.save(&dir.join("config.json")).unwrap();
    backup::write(
        &dir.join("backup.zip"),
        &[
            (&dir.join("vault.enc"), "vault.enc"),
            (&dir.join("config.json"), "config.json"),
        ],
    )
    .unwrap();
}

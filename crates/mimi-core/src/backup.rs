//! Backups: a zip of `vault.enc` and `config.json`. Reading takes only those two names, into
//! memory and up to a size limit, so nothing in the zip chooses where anything is written.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::atomic;
use crate::error::{Error, Result};

/// The largest `vault.enc` accepted, so that a made-up zip cannot fill the memory.
pub const MAX_VAULT_BYTES: u64 = 256 * 1024 * 1024;
/// The largest `config.json` accepted.
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// What a backup holds.
#[derive(Debug, Default)]
pub struct Backup {
    /// `vault.enc`, if the zip has it.
    pub vault: Option<Vec<u8>>,
    /// `config.json`, if the zip has it.
    pub config: Option<Vec<u8>>,
}

/// Writes a zip of these files (path on disk, name in the zip). Files that do not exist are left
/// out. An existing zip is replaced.
///
/// # Errors
/// [`Error::Io`] or a zip error in words.
pub fn write(zip_path: &Path, files: &[(&Path, &str)]) -> Result<()> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9));
    // Through a temporary file, so that a failure cannot destroy the backup that was there.
    atomic::write_with(zip_path, |file| {
        let zip_error = |e: zip::result::ZipError| std::io::Error::other(e.to_string());
        let mut zip = ZipWriter::new(file);
        for (path, name) in files {
            if !path.is_file() {
                continue;
            }
            zip.start_file(*name, options).map_err(zip_error)?;
            zip.write_all(&std::fs::read(path)?)?;
        }
        zip.finish().map_err(zip_error)?;
        Ok(())
    })?;
    Ok(())
}

/// Reads a backup zip.
///
/// # Errors
/// [`Error::Message`] if the zip cannot be read or a file in it is over its limit.
pub fn read(zip_path: &Path) -> Result<Backup> {
    let mut zip =
        ZipArchive::new(File::open(zip_path)?).map_err(|e| Error::message(e.to_string()))?;
    let mut backup = Backup::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| Error::message(e.to_string()))?;
        // A name that is not valid text is not one of ours.
        let entry_name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        let (name, limit) = match entry_name.as_str() {
            "vault.enc" => ("vault.enc", MAX_VAULT_BYTES),
            "config.json" => ("config.json", MAX_CONFIG_BYTES),
            _ => continue,
        };
        if entry.size() > limit {
            return Err(Error::message(format!("{name} in the backup is too large")));
        }
        // The stated size is not trusted: stop one byte past the limit.
        let mut data = Vec::new();
        entry.by_ref().take(limit + 1).read_to_end(&mut data)?;
        if data.len() as u64 > limit {
            return Err(Error::message(format!("{name} in the backup is too large")));
        }
        match name {
            "vault.enc" => backup.vault = Some(data),
            _ => backup.config = Some(data),
        }
    }
    Ok(backup)
}

/// A default backup file name, from the time now: `backup-2026-12-21T09-30-00.zip`.
pub fn default_file_name() -> String {
    format!(
        "backup-{}.zip",
        jiff::Timestamp::now().strftime("%Y-%m-%dT%H-%M-%S")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mimi-backup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_then_read() {
        let dir = temp_dir();
        let (v, c, z) = (dir.join("v"), dir.join("c"), dir.join("b.zip"));
        std::fs::write(&v, b"vault bytes").unwrap();
        std::fs::write(&c, br#"{"theme":"dark"}"#).unwrap();
        write(
            &z,
            &[
                (&v, "vault.enc"),
                (&c, "config.json"),
                (&dir.join("missing"), "x.txt"),
            ],
        )
        .unwrap();
        let b = read(&z).unwrap();
        assert_eq!(b.vault.unwrap(), b"vault bytes");
        assert_eq!(b.config.unwrap(), br#"{"theme":"dark"}"#);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_zip_without_a_vault_reads_as_none() {
        let dir = temp_dir();
        let (f, z) = (dir.join("f"), dir.join("b.zip"));
        std::fs::write(&f, b"x").unwrap();
        write(&z, &[(&f, "other.txt")]).unwrap();
        assert!(read(&z).unwrap().vault.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_default_name_looks_right() {
        let n = default_file_name();
        assert!(n.starts_with("backup-") && n.ends_with(".zip"));
        assert_eq!(n.len(), "backup-2026-12-21T09-30-00.zip".len());
    }

    /// A zip made by hand, entry by entry, as a stranger could make one.
    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn only_the_two_known_names_are_taken_and_nothing_chooses_a_path() {
        let dir = temp_dir();
        let z = dir.join("b.zip");
        zip_of(
            &z,
            &[
                ("../vault.enc", b"up"),
                ("sub/vault.enc", b"down"),
                ("/vault.enc", b"root"),
                ("..\\vault.enc", b"back"),
                ("C:\\vault.enc", b"drive"),
                ("Vault.enc", b"case"),
                ("vault.enc.tmp", b"tmp"),
                ("config.json/", b"dir"),
                ("vault.enc", b"the real one"),
            ],
        );
        let b = read(&z).unwrap();
        assert_eq!(b.vault.as_deref(), Some(&b"the real one"[..]));
        assert!(b.config.is_none());
        // Reading wrote nothing anywhere.
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["b.zip"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_over_its_limit_is_refused_and_one_at_the_limit_is_not() {
        let dir = temp_dir();
        let z = dir.join("b.zip");
        let at_limit = vec![b'{'; MAX_CONFIG_BYTES as usize];
        zip_of(&z, &[("config.json", &at_limit)]);
        assert_eq!(read(&z).unwrap().config.unwrap().len(), at_limit.len());

        // One byte more: zeros, so the zip itself is tiny, as a zip bomb's would be.
        let over = vec![0u8; MAX_CONFIG_BYTES as usize + 1];
        zip_of(&z, &[("config.json", &over)]);
        let refused = read(&z).unwrap_err().to_string();
        assert!(
            refused.contains("config.json") && refused.contains("too large"),
            "{refused}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_not_a_zip_is_refused_in_words() {
        let dir = temp_dir();
        let z = dir.join("b.zip");
        for (what, bytes) in [
            ("empty", &b""[..]),
            ("text", b"this is not a zip file"),
            ("cut off", &b"PK\x03\x04 and then nothing"[..]),
        ] {
            std::fs::write(&z, bytes).unwrap();
            assert!(read(&z).is_err(), "{what}");
        }
        assert!(read(&dir.join("missing.zip")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Windows only: holding a file open without sharing is what makes reading it fail.
    #[cfg(windows)]
    #[test]
    fn a_backup_that_fails_half_way_leaves_the_earlier_one_intact() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir();
        let (good, locked, z) = (dir.join("good"), dir.join("locked"), dir.join("b.zip"));
        std::fs::write(&good, b"vault bytes").unwrap();
        std::fs::write(&locked, b"config bytes").unwrap();
        write(&z, &[(&good, "vault.enc")]).unwrap();
        let earlier = std::fs::read(&z).unwrap();

        let _held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        assert!(write(&z, &[(&good, "vault.enc"), (&locked, "config.json")]).is_err());
        assert_eq!(
            std::fs::read(&z).unwrap(),
            earlier,
            "the earlier backup is intact"
        );
        assert!(
            !crate::atomic::temp_path(&z).exists(),
            "no half-made zip is left"
        );
        drop(_held);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

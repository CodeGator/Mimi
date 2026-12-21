//! Writing a file so that a crash or a power cut leaves either the old file or the new one, never
//! half of one.
//!
//! The bytes go to `<name>.tmp` beside the file, are flushed to the disk, and only then does the
//! temporary file take the real name. Without the flush the rename can survive a power cut that the
//! data does not, which leaves an empty file where the vault was.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The temporary file used for `path`: its name with `.tmp` added.
#[must_use]
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Writes `bytes` to `path`, replacing what is there.
///
/// # Errors
/// [`std::io::Error`] if the file cannot be written, flushed or renamed. The file that was there is
/// left as it was, and the temporary file is removed.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_with(path, |file| file.write_all(bytes))
}

/// Like [`write`], for a file that is made by writing to an open file (a zip, say). `fill` is given
/// the temporary file.
///
/// # Errors
/// As [`write`], and whatever `fill` returns.
pub fn write_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = temp_path(path);
    let made = (|| {
        let mut file = File::create(&tmp)?;
        fill(&mut file)?;
        // The data must be on the disk before the name changes.
        file.sync_all()
    })()
    .and_then(|()| fs::rename(&tmp, path));
    if made.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mimi-atomic-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn makes_and_replaces_a_file_and_leaves_no_temporary() {
        let dir = folder("replace");
        let file = dir.join("a.bin");
        write(&file, b"first").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"first");
        write(&file, b"second, and longer").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second, and longer");
        assert!(!temp_path(&file).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failure_leaves_the_old_file_and_removes_the_temporary() {
        let dir = folder("fail");
        let file = dir.join("a.bin");
        write(&file, b"keep me").unwrap();
        let failed = write_with(&file, |f| {
            f.write_all(b"half of a new fi")?;
            Err(std::io::Error::other("the disk is full"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&file).unwrap(), b"keep me");
        assert!(!temp_path(&file).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_rename_that_fails_removes_the_temporary_too() {
        let dir = folder("rename");
        // A folder where the file should go: the rename cannot replace it.
        let file = dir.join("taken");
        fs::create_dir(&file).unwrap();
        fs::write(file.join("inside"), b"x").unwrap();
        assert!(write(&file, b"data").is_err());
        assert!(file.is_dir());
        assert!(!temp_path(&file).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_temporary_is_named_like_the_vault_erase_expects() {
        assert_eq!(
            temp_path(Path::new("dir/vault.enc")),
            PathBuf::from("dir/vault.enc.tmp")
        );
    }
}

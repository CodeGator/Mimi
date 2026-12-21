//! One copy of Mimi at a time: two would write to the same vault.
//!
//! The first copy holds a file open that nothing else may open; a second finds it taken. The
//! system lets go of it when the first copy ends, however it ends.

use std::fs::{File, OpenOptions};
use std::path::Path;

/// Held while Mimi runs.
pub(crate) struct Claim(#[allow(dead_code)] Option<File>);

/// Claims the right to run, or `None` if another copy has it.
pub(crate) fn claim(folder: &Path) -> Option<Claim> {
    let _ = std::fs::create_dir_all(folder);
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share nothing: a second open fails while this one is held.
        options.share_mode(0);
    }
    match options.open(folder.join("mimi.lock")) {
        Ok(file) => Some(Claim(Some(file))),
        // 32 is Windows' "being used by another process".
        Err(e) if e.raw_os_error() == Some(32) => None,
        // Where the lock cannot be made the folder is not writable, and the vault cannot be
        // either: let the program start and say so where it matters.
        Err(_) => Some(Claim(None)),
    }
}

//! One copy of Mimi at a time: two would write to the same vault.
//!
//! The first copy holds a file open that nothing else may open; a second finds it taken. The
//! system lets go of it when the first copy ends, however it ends.
//!
//! A second copy then leaves an empty file asking the first to show its window, and ends. The
//! first looks for that file a few times a second.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The file a second copy makes to ask the first to come forward.
const SHOW: &str = "mimi.show";
/// How often the first copy looks for it.
const EVERY: Duration = Duration::from_millis(250);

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

/// Asks the copy that is running to show its window.
pub(crate) fn ask_to_show(folder: &Path) -> std::io::Result<()> {
    std::fs::write(folder.join(SHOW), [])
}

/// Whether another copy has asked for the window, as seen by a thread that keeps looking.
pub(crate) struct ShowRequests(Arc<AtomicBool>);

impl ShowRequests {
    /// Starts to look in `folder`, calling `wake` for each request. A request left from before
    /// is forgotten.
    pub(crate) fn watch(folder: &Path, wake: impl Fn() + Send + 'static) -> Self {
        let file = folder.join(SHOW);
        let _ = std::fs::remove_file(&file);
        let asked = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || look(&file, &seen, wake));
        Self(asked)
    }

    /// Whether there has been a request since the last call.
    pub(crate) fn take(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

/// Looks for the file until the program ends.
fn look(file: &PathBuf, asked: &AtomicBool, wake: impl Fn()) {
    loop {
        // Removing it is also the test for its being there.
        if std::fs::remove_file(file).is_ok() {
            asked.store(true, Ordering::Relaxed);
            wake();
        }
        std::thread::sleep(EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("mimi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[cfg(windows)]
    #[test]
    fn only_one_copy_holds_the_claim() {
        let folder = scratch("claim");
        let first = claim(&folder);
        assert!(first.is_some());
        assert!(claim(&folder).is_none());
        drop(first);
        assert!(claim(&folder).is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_request_is_seen_once_and_an_old_one_not_at_all() {
        let folder = scratch("show");
        ask_to_show(&folder).unwrap();
        let (tx, rx) = mpsc::channel();
        let requests = ShowRequests::watch(&folder, move || {
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(EVERY * 2).is_err());
        assert!(!requests.take());

        ask_to_show(&folder).unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(requests.take());
        assert!(!requests.take());
        assert!(!folder.join(SHOW).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}

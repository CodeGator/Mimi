//! Copying a secret to the clipboard, and taking it off again.
//!
//! A copied password is kept off Windows' clipboard history and cloud clipboard, and is cleared
//! after half a minute, when the vault is locked, and when Mimi quits. It is cleared only if the
//! clipboard still holds what Mimi put there: something the person copied since is left alone.

use std::time::{Duration, Instant};

use zeroize::Zeroize;

/// How long a copied secret stays on the clipboard.
pub(crate) const KEEP: Duration = Duration::from_secs(30);

/// What Mimi has put on the clipboard and not yet taken off.
#[derive(Default)]
pub(crate) struct Clipboard {
    held: Option<(String, Instant)>,
}

impl Clipboard {
    /// Puts `text` on the clipboard, out of its history. Err if the system clipboard cannot be used.
    pub(crate) fn copy(&mut self, text: &str) -> Result<(), String> {
        let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        let set = board.set();
        #[cfg(windows)]
        let set = {
            use arboard::SetExtWindows;
            set.exclude_from_monitoring()
        };
        set.text(text.to_owned()).map_err(|e| e.to_string())?;
        self.forget();
        self.held = Some((text.to_owned(), Instant::now()));
        Ok(())
    }

    /// How long until what is held is due to be cleared.
    pub(crate) fn due_in(&self) -> Option<Duration> {
        self.held
            .as_ref()
            .map(|(_, at)| KEEP.saturating_sub(at.elapsed()))
    }

    /// Clears the clipboard if what Mimi put there is old enough.
    pub(crate) fn tick(&mut self) {
        if self.due_in().is_some_and(|d| d.is_zero()) {
            self.clear_now();
        }
    }

    /// Clears the clipboard now, if it still holds what Mimi put there.
    pub(crate) fn clear_now(&mut self) {
        let Some((mut text, _)) = self.held.take() else {
            return;
        };
        if let Ok(mut board) = arboard::Clipboard::new() {
            let mut current = board.get_text().unwrap_or_default();
            if current == text {
                let _ = board.clear();
            }
            current.zeroize();
        }
        text.zeroize();
    }

    /// Forgets what is held, without touching the clipboard.
    fn forget(&mut self) {
        if let Some((mut text, _)) = self.held.take() {
            text.zeroize();
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        self.clear_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real system clipboard, and replaces what is on it: run by hand with `--ignored`.
    #[test]
    #[ignore = "replaces the contents of the system clipboard"]
    fn a_copied_secret_is_cleared_only_while_it_is_still_there() {
        let mut ours = Clipboard::default();
        ours.copy("mimi-test-secret-1").unwrap();
        let mut board = arboard::Clipboard::new().unwrap();
        assert_eq!(board.get_text().unwrap(), "mimi-test-secret-1");
        assert!(ours.due_in().unwrap() <= KEEP);
        ours.clear_now();
        assert!(board.get_text().map_or(true, |t| t.is_empty()), "cleared");

        // Something the person copied since is left alone.
        ours.copy("mimi-test-secret-2").unwrap();
        board.set_text("something else").unwrap();
        ours.clear_now();
        assert_eq!(board.get_text().unwrap(), "something else");
        board.clear().unwrap();
    }
}

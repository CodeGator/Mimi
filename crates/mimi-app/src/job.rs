//! Work that takes a moment: deriving a key costs about half a second and 128 MiB, so it is done
//! on a thread of its own while the window shows that it is working.
//!
//! The vault is handed to the thread and handed back with the answer, so that nothing else can
//! touch it meanwhile.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::Context;
use mimi_core::Result;
use mimi_core::vault::{PasswordChanged, Unlocked, Vault};
use zeroize::Zeroizing;

/// What is asked of the thread.
pub(crate) enum Work {
    /// Open the vault, or make it.
    Unlock { password: String, creating: bool },
    /// Change the master password.
    ChangePassword { current: String, new: String },
    /// Check the master password, before something sensitive leaves the program.
    Verify { password: String },
}

/// What came of it.
pub(crate) enum Done {
    Unlock {
        result: Result<Unlocked>,
        creating: bool,
    },
    ChangePassword(Result<PasswordChanged>),
    Verify(Result<()>),
    /// The work failed in a way nobody planned for. The vault is locked, whatever the work was.
    Failed,
}

/// Where a job stands.
#[allow(
    clippy::large_enum_variant,
    reason = "a return value that is matched at once, never stored: boxing the vault would only add an allocation"
)]
pub(crate) enum Poll {
    /// Still working.
    Waiting,
    /// Done: the vault, and what came of it.
    Finished(Vault, Done),
    /// The thread ended without giving the vault back, so the vault is gone and must be made again.
    Lost,
}

/// A piece of work in progress.
pub(crate) struct Job {
    rx: Receiver<(Vault, Done)>,
}

impl Job {
    /// Starts the work on a thread. The window is redrawn when it is done.
    pub(crate) fn start(ctx: &Context, mut vault: Vault, work: Work) -> Job {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let done = guarded(&mut vault, |vault| run(vault, work));
            // The window may be gone by now; then nobody is listening.
            let _ = tx.send((vault, done));
            ctx.request_repaint();
        });
        Job { rx }
    }

    /// A job whose thread ended without giving the vault back.
    #[cfg(test)]
    pub(crate) fn lost() -> Job {
        let (_gone, rx) = channel();
        Job { rx }
    }

    /// The vault and the outcome, once the work is done.
    pub(crate) fn poll(&self) -> Poll {
        match self.rx.try_recv() {
            Ok((vault, done)) => Poll::Finished(vault, done),
            Err(TryRecvError::Empty) => Poll::Waiting,
            Err(TryRecvError::Disconnected) => Poll::Lost,
        }
    }
}

/// Does the work. The passwords are wiped when this ends, and also if it is cut short.
fn run(vault: &mut Vault, work: Work) -> Done {
    match work {
        Work::Unlock { password, creating } => {
            let password = Zeroizing::new(password);
            let result = vault.unlock(&password);
            Done::Unlock { result, creating }
        }
        Work::Verify { password } => {
            let password = Zeroizing::new(password);
            Done::Verify(vault.verify_master_password(&password))
        }
        Work::ChangePassword { current, new } => {
            let (current, new) = (Zeroizing::new(current), Zeroizing::new(new));
            Done::ChangePassword(vault.change_master_password(&current, &new))
        }
    }
}

/// Runs `work` so that a panic in it cannot take the vault with it: the vault is locked and handed
/// back, and the outcome is [`Done::Failed`].
fn guarded(vault: &mut Vault, work: impl FnOnce(&mut Vault) -> Done) -> Done {
    catch_unwind(AssertUnwindSafe(|| work(vault))).unwrap_or_else(|_| {
        vault.lock();
        Done::Failed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_vault() -> (std::path::PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("mimi-job-{}", uuid::Uuid::new_v4()));
        let vault = Vault::new(dir.join("vault.enc"));
        (dir, vault)
    }

    #[test]
    fn work_that_panics_gives_back_a_locked_vault_and_a_failure() {
        let (dir, mut vault) = scratch_vault();
        vault.unlock("a fine, longer passphrase").unwrap();
        assert!(vault.is_unlocked());
        let done = guarded(&mut vault, |_| panic!("something nobody planned for"));
        assert!(matches!(done, Done::Failed));
        assert!(!vault.is_unlocked(), "the key and secrets were let go");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn work_that_goes_well_is_passed_on() {
        let (dir, mut vault) = scratch_vault();
        let done = guarded(&mut vault, |v| Done::Unlock {
            result: v.unlock("a fine, longer passphrase"),
            creating: true,
        });
        assert!(matches!(
            done,
            Done::Unlock {
                result: Ok(_),
                creating: true
            }
        ));
        assert!(vault.is_unlocked());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_job_is_waiting_finished_or_lost() {
        let (dir, vault) = scratch_vault();
        let (tx, rx) = channel();
        let job = Job { rx };
        assert!(matches!(job.poll(), Poll::Waiting));
        tx.send((vault, Done::Failed)).unwrap();
        assert!(matches!(job.poll(), Poll::Finished(_, Done::Failed)));
        // The sender is gone and nothing more will come: not "still working".
        drop(tx);
        assert!(matches!(job.poll(), Poll::Lost));
        let _ = std::fs::remove_dir_all(dir);
    }
}

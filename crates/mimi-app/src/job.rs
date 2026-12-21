//! Work that takes a moment: deriving a key costs about half a second and 128 MiB, so it is done
//! on a thread of its own while the window shows that it is working.
//!
//! The vault is handed to the thread and handed back with the answer, so that nothing else can
//! touch it meanwhile.

use std::sync::mpsc::{Receiver, channel};

use egui::Context;
use mimi_core::Result;
use mimi_core::vault::{Unlocked, Vault};
use zeroize::Zeroize;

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
    ChangePassword(Result<()>),
    Verify(Result<()>),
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
            let done = match work {
                Work::Unlock {
                    mut password,
                    creating,
                } => {
                    let result = vault.unlock(&password);
                    password.zeroize();
                    Done::Unlock { result, creating }
                }
                Work::Verify { mut password } => {
                    let result = vault.verify_master_password(&password);
                    password.zeroize();
                    Done::Verify(result)
                }
                Work::ChangePassword {
                    mut current,
                    mut new,
                } => {
                    let result = vault.change_master_password(&current, &new);
                    current.zeroize();
                    new.zeroize();
                    Done::ChangePassword(result)
                }
            };
            // The window may be gone by now; then nobody is listening.
            let _ = tx.send((vault, done));
            ctx.request_repaint();
        });
        Job { rx }
    }

    /// The vault and the outcome, once the work is done.
    pub(crate) fn poll(&self) -> Option<(Vault, Done)> {
        self.rx.try_recv().ok()
    }
}

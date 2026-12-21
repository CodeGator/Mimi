//! Asking for the master password again before something sensitive leaves the program: an
//! export or a printout holds secrets in plain text, and the window may have been left open.

use std::time::Instant;

use egui::Context;
use mimi_core::secret::Kind;
use zeroize::Zeroize;

use crate::app::MimiApp;
use crate::dialog::{self, Dialog, paragraph};
use crate::job::{Job, Work};
use crate::widgets::{error_text, note, password_field};

/// What is waiting for the password.
pub(crate) enum Action {
    Export {
        kind: Kind,
        ids: Vec<String>,
    },
    Print {
        kind: Kind,
        ids: Vec<String>,
    },
    /// Replace the vault with a backup (`pending_restore` holds it).
    Restore,
}

impl Action {
    /// What the person is asked to confirm.
    fn prompt(&self) -> &'static str {
        match self {
            Action::Export { .. } => "Confirm it's you requesting the export",
            Action::Print { .. } => "Confirm it's you requesting the printout",
            Action::Restore => "Confirm it's you requesting the restore",
        }
    }
}

/// The question, and what it is for.
pub(crate) struct Reauth {
    pub action: Action,
    pub password: String,
    pub show: bool,
    pub error: String,
    pub busy: bool,
    pub focus: bool,
}

impl Drop for Reauth {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

impl MimiApp {
    /// Asks for the master password, then does `action`.
    pub(crate) fn require_password(&mut self, action: Action) {
        self.reauth = Some(Reauth {
            action,
            password: String::new(),
            show: false,
            error: String::new(),
            busy: false,
            focus: true,
        });
    }

    pub(crate) fn reauth_dialog(&mut self, ctx: &Context) {
        let Some(form) = &mut self.reauth else { return };
        let busy = form.busy;
        let mut enter = false;
        let mut d = Dialog::new(
            "reauth",
            dialog::Kind::Plain,
            "Confirm your master password",
            &["Cancel", "Confirm"],
        );
        d.default = None;
        d.disabled = if busy { &[0, 1] } else { &[] };
        let prompt = form.action.prompt();
        let answer = d.show(ctx, |ui| {
            paragraph(ui, prompt);
            ui.add_space(8.0);
            let r = password_field(
                ui,
                &mut form.password,
                &mut form.show,
                "Master password",
                ui.available_width() - 40.0,
            );
            if std::mem::take(&mut form.focus) {
                r.request_focus();
            }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            error_text(ui, &form.error);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    note(ui, "Checking…");
                });
            }
        });
        match answer {
            Some(0) => {
                self.reauth = None;
                self.pending_restore = None;
                self.scrub = true;
            }
            Some(_) => self.submit_reauth(ctx),
            None if enter && !busy => self.submit_reauth(ctx),
            None => {}
        }
    }

    fn submit_reauth(&mut self, ctx: &Context) {
        if self.job.is_some() {
            return;
        }
        let Some(form) = &mut self.reauth else { return };
        if form.password.is_empty() {
            "Enter your master password.".clone_into(&mut form.error);
            return;
        }
        if !self.lockout.check(Instant::now()) {
            mimi_core::lockout::LOCKED_OUT_MESSAGE.clone_into(&mut form.error);
            return;
        }
        let Some(vault) = self.vault.take() else {
            return;
        };
        form.busy = true;
        form.error.clear();
        let password = form.password.clone();
        self.job = Some(Job::start(ctx, vault, Work::Verify { password }));
    }

    /// The answer of the check: do what was waiting, or say it was wrong.
    pub(crate) fn reauth_checked(&mut self, result: mimi_core::Result<()>) {
        let Some(form) = &mut self.reauth else { return };
        form.busy = false;
        match result {
            Ok(()) => {
                self.lockout.succeeded();
                self.scrub = true;
                if let Some(form) = self.reauth.take() {
                    self.run_action(&form.action);
                }
            }
            Err(mimi_core::Error::InvalidPassword) => {
                form.password.zeroize();
                form.focus = true;
                form.error = if self.lockout.failed(Instant::now()) {
                    mimi_core::lockout::LOCKED_OUT_MESSAGE.to_owned()
                } else {
                    "Invalid Password".to_owned()
                };
            }
            Err(e) => form.error = e.to_string(),
        }
    }

    fn run_action(&mut self, action: &Action) {
        match action {
            Action::Export { kind, ids } => self.start_export(kind, ids.clone()),
            Action::Print { kind, ids } => self.print_selected(kind, ids),
            Action::Restore => {
                if let Some(use_backup) = self.pending_restore.as_ref().and_then(|p| p.chosen) {
                    self.finish_restore(use_backup);
                }
            }
        }
    }
}

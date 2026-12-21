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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PendingRestore;
    use crate::app::testing::{finish_job, unlocked_app, vault_bytes};
    use crate::screenshot::DEMO_PASSWORD;

    /// An app with a restore waiting for the password: what it would write is `NEW`, so that
    /// "it ran" can be seen in the vault file.
    const NEW: &[u8] = b"the restored vault";

    fn waiting(name: &str, ctx: &Context) -> MimiApp {
        let mut app = unlocked_app(name, ctx);
        let dir = app.folder.data_dir(&app.config);
        app.pending_restore = Some(PendingRestore {
            vault: NEW.to_vec(),
            config: None,
            current: dir.clone(),
            backup: dir,
            chosen: Some(false),
        });
        app.require_password(Action::Restore);
        app
    }

    fn answer(app: &mut MimiApp, ctx: &Context, password: &str) {
        app.reauth.as_mut().unwrap().password = password.to_owned();
        app.submit_reauth(ctx);
        finish_job(app, ctx);
    }

    fn done_with(app: MimiApp) {
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_wrong_password_runs_nothing_and_a_right_one_runs_it() {
        let ctx = Context::default();
        let mut app = waiting("reauth-gate", &ctx);
        let before = vault_bytes(&app);

        answer(&mut app, &ctx, "not the master password");
        let form = app.reauth.as_ref().expect("still asking");
        assert_eq!(form.error, "Invalid Password");
        assert!(form.password.is_empty(), "the wrong guess was wiped");
        assert!(!form.busy);
        assert_eq!(vault_bytes(&app), before, "the vault was not touched");
        assert!(
            app.pending_restore.is_some(),
            "the restore is still waiting"
        );

        answer(&mut app, &ctx, DEMO_PASSWORD);
        assert!(app.reauth.is_none());
        assert_eq!(vault_bytes(&app), NEW, "now it ran");
        assert!(!app.is_unlocked(), "and the window is locked again");
        done_with(app);
    }

    #[test]
    fn an_empty_password_is_not_even_tried() {
        let ctx = Context::default();
        let mut app = waiting("reauth-empty", &ctx);
        app.reauth.as_mut().unwrap().password.clear();
        app.submit_reauth(&ctx);
        assert!(app.job.is_none(), "no key was derived");
        assert_eq!(
            app.reauth.as_ref().unwrap().error,
            "Enter your master password."
        );
        done_with(app);
    }

    #[test]
    fn five_wrong_passwords_lock_the_question_out_for_the_right_one_too() {
        let ctx = Context::default();
        let mut app = waiting("reauth-lockout", &ctx);
        let before = vault_bytes(&app);
        for _ in 0..mimi_core::lockout::MAX_FAILED_ATTEMPTS {
            answer(&mut app, &ctx, "not the master password");
        }
        assert_eq!(
            app.reauth.as_ref().unwrap().error,
            mimi_core::lockout::LOCKED_OUT_MESSAGE
        );
        // The right password is refused while locked out, and nothing is run.
        app.reauth.as_mut().unwrap().password = DEMO_PASSWORD.to_owned();
        app.submit_reauth(&ctx);
        assert!(app.job.is_none());
        assert_eq!(
            app.reauth.as_ref().unwrap().error,
            mimi_core::lockout::LOCKED_OUT_MESSAGE
        );
        assert_eq!(vault_bytes(&app), before);
        done_with(app);
    }

    /// The one thing that matters most here: export and print are reached only through the
    /// question. A new caller that skips it fails this test, to be looked at by a person.
    #[test]
    fn nothing_but_the_question_starts_an_export_or_a_printout() {
        fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push((
                        path.file_name().unwrap().to_string_lossy().into_owned(),
                        std::fs::read_to_string(&path).unwrap(),
                    ));
                }
            }
        }
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(files.len() > 10, "the sources were found");
        // reauth.rs asks first. screenshot.rs draws the export dialog for `--screenshot`, which
        // runs over a made-up vault in a scratch folder.
        let allowed = ["reauth.rs", "screenshot.rs"];
        for (name, text) in &files {
            if allowed.contains(&name.as_str()) {
                continue;
            }
            for call in [".start_export(", ".print_selected("] {
                assert!(
                    !text.contains(call),
                    "{name} calls {call} without asking for the master password"
                );
            }
        }
    }
}

//! The application: what is open, what is being asked, and the frame-by-frame drawing that ties the
//! screens together. The screens and flows are in the modules beside it, as more of `impl
//! MimiApp`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Context, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use mimi_core::Error;
use mimi_core::config::{AppFolder, Config, Theme};
use mimi_core::exchange::{ExportKind, Imported};
use mimi_core::lockout::{LOCKED_OUT_MESSAGE, Lockout};
use mimi_core::query::Sort;
use mimi_core::secret::{Kind, Secret};
use mimi_core::vault::Vault;
use zeroize::Zeroize;

use crate::about::AboutState;
use crate::dialog::Message;
use crate::editor::Editor;
use crate::job::{Done, Job, Poll, Work};

/// The shortcuts of the File menu.
const LOCK_KEYS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::L);
const GUIDE_KEYS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);
const UNLOCK_KEYS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::U);

/// The tabs of the unlocked window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Notes,
    Logins,
    ApiKeys,
    Health,
    Options,
}

impl Tab {
    pub(crate) const ALL: [Tab; 5] = [
        Tab::Notes,
        Tab::Logins,
        Tab::ApiKeys,
        Tab::Health,
        Tab::Options,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Notes => "Notes",
            Tab::Logins => "Logins",
            Tab::ApiKeys => "API keys",
            Tab::Health => "Health",
            Tab::Options => "Options",
        }
    }

    /// The kind of secret a tab lists.
    pub(crate) fn kind(self) -> Option<Kind> {
        match self {
            Tab::Notes => Some(Kind::Note),
            Tab::Logins => Some(Kind::Login),
            Tab::ApiKeys => Some(Kind::ApiKey),
            Tab::Health | Tab::Options => None,
        }
    }

    /// The list state's place in [`MimiApp::lists`].
    pub(crate) fn index(self) -> usize {
        match self {
            Tab::Notes => 0,
            Tab::Logins => 1,
            Tab::ApiKeys | Tab::Health | Tab::Options => 2,
        }
    }

    pub(crate) fn of(kind: &Kind) -> Tab {
        match kind {
            Kind::Note => Tab::Notes,
            Kind::ApiKey => Tab::ApiKeys,
            _ => Tab::Logins,
        }
    }
}

/// What a tab's list is showing: search, order, page and what is ticked.
pub(crate) struct ListState {
    pub query: String,
    pub sort: Sort,
    pub page: usize,
    pub page_size: usize,
    pub checked: HashSet<String>,
}

impl Default for ListState {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: Sort::default(),
            page: 1,
            page_size: 10,
            checked: HashSet::new(),
        }
    }
}

/// The unlock screen's fields.
#[derive(Default)]
pub(crate) struct UnlockForm {
    pub password: String,
    pub show: bool,
    pub error: String,
    /// The pasting warning is shown until then.
    pub paste_until: Option<Instant>,
    /// Put the cursor in the password field on the next frame.
    pub focus: bool,
}

/// What a confirmed delete removes.
pub(crate) enum DeleteTarget {
    One { id: String, name: String },
    Many { kind: Kind, ids: Vec<String> },
}

/// Where an export has got to.
pub(crate) struct ExportFlow {
    pub kind: ExportKind,
    pub ids: Vec<String>,
    /// `None` while the warning is shown; the password being typed once it is accepted.
    pub password: Option<(String, bool)>,
}

/// An encrypted export file waiting for its password.
pub(crate) struct ImportPassword {
    pub path: PathBuf,
    pub kind: ExportKind,
    pub password: String,
    pub show: bool,
    pub error: String,
}

/// One imported entry that matches an existing one.
pub(crate) struct Conflict {
    pub imported: Imported,
    pub existing_id: String,
    /// Merge (import dialogs) or overwrite (LastPass).
    pub chosen: bool,
}

/// Matching entries of an import, waiting for the person to choose.
pub(crate) struct Conflicts {
    pub kind: ExportKind,
    pub items: Vec<Conflict>,
}

/// A LastPass import, with its matching entries.
pub(crate) struct LastPassFlow {
    pub new: Vec<Imported>,
    pub items: Vec<Conflict>,
}

/// A backup chosen for restoring, whose data folder differs from this one.
pub(crate) struct PendingRestore {
    pub vault: Vec<u8>,
    pub config: Option<Config>,
    pub current: PathBuf,
    /// The data folder the backup was made with (the current one if it has none).
    pub backup: PathBuf,
    /// Set once the person has chosen the folder, while the master password is asked for.
    pub chosen: Option<bool>,
}

/// The change of master password dialog.
#[derive(Default)]
pub(crate) struct ChangePassword {
    pub current: String,
    pub new: String,
    pub confirm: String,
    pub show: [bool; 3],
    pub error: String,
    pub busy: bool,
}

impl Drop for ChangePassword {
    fn drop(&mut self) {
        for text in [&mut self.current, &mut self.new, &mut self.confirm] {
            text.zeroize();
        }
    }
}

impl Drop for ImportPassword {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

impl Drop for ExportFlow {
    fn drop(&mut self) {
        if let Some((password, _)) = &mut self.password {
            password.zeroize();
        }
    }
}

/// The whole application.
pub(crate) struct MimiApp {
    /// The splash screen shown when the program starts (already over in tests and screenshot
    /// runs).
    pub splash: crate::splash::Splash,
    pub folder: AppFolder,
    pub config: Config,
    /// The vault, or `None` while a [`Job`] has it.
    pub vault: Option<Vault>,
    pub job: Option<Job>,
    pub lockout: Lockout,
    /// Whether the vault file exists (the unlock screen then unlocks, otherwise creates).
    pub has_vault: bool,
    pub unlock: UnlockForm,
    pub tab: Tab,
    pub lists: [ListState; 3],
    /// An error about what was last done, shown at the top of the vault screen.
    pub error: String,
    pub editor: Option<Editor>,
    pub delete: Option<DeleteTarget>,
    pub change_password: Option<ChangePassword>,
    pub reauth: Option<crate::reauth::Reauth>,
    pub clipboard: crate::clipboard::Clipboard,
    /// Set to make egui forget what it remembers of typed text (including undo history) at the
    /// start of the next frame.
    pub scrub: bool,
    pub export: Option<ExportFlow>,
    pub import_password: Option<ImportPassword>,
    pub conflicts: Option<Conflicts>,
    pub lastpass: Option<LastPassFlow>,
    pub confirm_restore: bool,
    pub pending_restore: Option<PendingRestore>,
    pub delete_all: Option<String>,
    /// What the last backup or restore said, and whether it went wrong.
    pub backup_status: Option<(String, bool)>,
    pub message: Option<Message>,
    pub about: AboutState,
    pub show_about: bool,
    pub guide: crate::guide::Guide,
    pub updater: Option<crate::updates::UpdateCheck>,
    pub update_setup: crate::updates::Setup,
    pub show_terms: bool,
    pub show_privacy: bool,
    pub last_activity: Instant,
    /// When Mimi minimized itself after opening a login's website: that minimize does not lock.
    pub quiet_minimize: Option<Instant>,
    /// The window is minimized, and Mimi did it (so it stays unlocked until restored).
    pub minimized_quietly: bool,
    /// An autofill question brought Mimi forward from behind the browser: step back when it is answered.
    pub autofill_step_back: bool,
    /// The secret whose copy button was pressed, and when.
    pub copied: Option<(String, Instant)>,
    /// Pages written for printing, to be deleted.
    pub print_jobs: Vec<crate::print::Handoff>,
    pub shot: Option<crate::screenshot::Shot>,
    /// The welcome tour, while it is under way.
    pub tour: Option<crate::tour::Tour>,
    /// The tour is to start as soon as nothing else is being asked.
    pub tour_due: bool,
    /// Second copies asking for the window (none in tests and screenshot runs).
    pub show_requests: Option<crate::instance::ShowRequests>,
    /// Browser autofill (`autofill.rs`): the pipe's requests, and the one waiting for an answer.
    pub autofill: Option<crate::autofill::Link>,
    pub autofill_prompt: Option<crate::autofill::Prompt>,
    /// The browsers paired for autofill, shared with the pipe's threads.
    pub pairings: std::sync::Arc<std::sync::Mutex<mimi_core::pairing::Pairings>>,
    /// The pairing code is on the screen.
    pub pairing_open: bool,
    title: String,
}

/// What is said when work on the vault failed in a way nobody planned for.
const INTERNAL_ERROR: &str =
    "Mimi hit an internal error and locked the vault. Unlock it again to carry on.";

/// What is said when the settings file is there but cannot be used. The vault's place is kept in
/// it, so the defaults may look in the wrong folder.
fn settings_problem(folder: &AppFolder, problem: &mimi_core::config::Problem) -> Message {
    let path = folder.config_path();
    let kept = match Config::set_aside(&path) {
        Ok(copy) => format!(" The file was copied to {}.", copy.display()),
        Err(_) => String::new(),
    };
    Message::warning(
        "Settings could not be used",
        format!(
            "{problem}. Mimi is using its default settings.{kept}\n\nIf you keep your vault in a \
             folder of your own, Mimi cannot find it now and may offer to make a new, empty one. \
             Do not make one: close Mimi and put the settings file right, or choose the data \
             folder again under Options."
        ),
    )
}

impl MimiApp {
    pub(crate) fn new(ctx: &Context, folder: AppFolder) -> Self {
        ctx.set_fonts(crate::fonts::definitions());
        crate::style::apply(ctx);
        let loaded = Config::load(&folder.config_path());
        let message = loaded
            .problem
            .as_ref()
            .map(|problem| settings_problem(&folder, problem));
        let config = loaded.config;
        let paired = mimi_core::pairing::Pairings::new(config.autofill_clients());
        ctx.set_theme(egui_theme(config.theme()));
        let vault = Vault::new(folder.vault_path(&config));
        let has_vault = vault.exists();
        Self {
            splash: crate::splash::Splash::skipped(),
            folder,
            config,
            vault: Some(vault),
            job: None,
            lockout: Lockout::default(),
            has_vault,
            unlock: UnlockForm {
                focus: true,
                ..UnlockForm::default()
            },
            tab: Tab::Logins,
            lists: Default::default(),
            error: String::new(),
            editor: None,
            delete: None,
            change_password: None,
            reauth: None,
            clipboard: crate::clipboard::Clipboard::default(),
            scrub: false,
            export: None,
            import_password: None,
            conflicts: None,
            lastpass: None,
            confirm_restore: false,
            pending_restore: None,
            delete_all: None,
            backup_status: None,
            message,
            about: AboutState::default(),
            show_about: false,
            guide: crate::guide::Guide::default(),
            updater: None,
            update_setup: crate::updates::Setup::default(),
            show_terms: false,
            show_privacy: false,
            last_activity: Instant::now(),
            quiet_minimize: None,
            minimized_quietly: false,
            autofill_step_back: false,
            copied: None,
            print_jobs: Vec::new(),
            shot: None,
            tour: None,
            tour_due: false,
            show_requests: None,
            autofill: None,
            autofill_prompt: None,
            pairings: std::sync::Arc::new(std::sync::Mutex::new(paired)),
            pairing_open: false,
            title: String::new(),
        }
    }

    /// The app as a screenshot run has it: a made-up vault, unlocked.
    pub(crate) fn for_screenshot(
        cc: &eframe::CreationContext<'_>,
        shot: crate::screenshot::Shot,
    ) -> Self {
        let folder = AppFolder::at(&shot.scratch);
        crate::screenshot::seed(&folder);
        let mut app = Self::new(&cc.egui_ctx, folder);
        if let Some(v) = &mut app.vault {
            let _ = v.unlock(crate::screenshot::DEMO_PASSWORD);
        }
        app.shot = Some(shot);
        app
    }

    /// Whether the vault is unlocked. While a job has the vault it is, if it was unlocked before
    /// (changing the password).
    pub(crate) fn is_unlocked(&self) -> bool {
        match &self.vault {
            Some(v) => v.is_unlocked(),
            None => {
                self.change_password.as_ref().is_some_and(|c| c.busy)
                    || self.reauth.as_ref().is_some_and(|r| r.busy)
            }
        }
    }

    /// Every secret, or none while locked or busy.
    pub(crate) fn secrets(&self) -> &[Secret] {
        self.vault
            .as_ref()
            .and_then(|v| v.secrets().ok())
            .unwrap_or(&[])
    }

    /// Shows what went wrong at the top of the vault screen.
    pub(crate) fn fail(&mut self, e: impl std::fmt::Display) {
        self.error = e.to_string();
    }

    /// Locks the vault and forgets everything that was shown.
    pub(crate) fn lock(&mut self) {
        if let Some(v) = &mut self.vault {
            v.lock();
        }
        self.unlock.password.zeroize();
        self.unlock.error.clear();
        self.unlock.show = false;
        self.unlock.focus = true;
        self.error.clear();
        self.tour = None;
        self.tour_due = false;
        self.editor = None;
        self.delete = None;
        self.change_password = None;
        self.reauth = None;
        self.pending_restore = None;
        self.export = None;
        self.import_password = None;
        self.conflicts = None;
        self.lastpass = None;
        self.delete_all = None;
        self.confirm_restore = false;
        self.pending_restore = None;
        self.backup_status = None;
        self.lists = Default::default();
        self.cancel_printing();
        self.drop_autofill_prompt(mimi_core::autofill::Found::Locked);
        self.clipboard.clear_now();
        self.scrub = true;
        if let Some(v) = &self.vault {
            self.has_vault = v.exists();
        }
    }

    /// Starts again with the vault at the place the settings name now.
    pub(crate) fn reopen_vault(&mut self) {
        self.lock();
        let vault = Vault::new(self.folder.vault_path(&self.config));
        self.has_vault = vault.exists();
        self.vault = Some(vault);
    }

    /// Saves the settings.
    pub(crate) fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.folder.config_path()) {
            self.fail(format!("Could not save the settings: {e}"));
        }
    }

    pub(crate) fn set_theme(&mut self, ctx: &Context, theme: Theme) {
        self.config.set_theme(theme);
        self.save_config();
        ctx.set_theme(egui_theme(theme));
    }

    /// Deletes printed pages: all of them, or those the browser has had time to load.
    pub(crate) fn cancel_printing(&mut self) {
        for job in self.print_jobs.drain(..) {
            job.cancel();
        }
    }

    /// Copies a secret to the clipboard: kept out of its history, and cleared again soon.
    pub(crate) fn copy_to_clipboard(&mut self, ctx: &Context, mut text: String) {
        if self.clipboard.copy(&text).is_err() {
            // The system clipboard could not be opened: egui's own copy does not clear itself.
            ctx.copy_text(text.clone());
        }
        text.zeroize();
    }

    /// Starts to unlock (or make) the vault with the typed password.
    pub(crate) fn submit_unlock(&mut self, ctx: &Context) {
        if self.job.is_some() || self.vault.is_none() {
            return;
        }
        self.unlock.error.clear();
        let creating = !self.has_vault;
        if creating
            && let Err(e) = mimi_core::vault::check_new_master_password(&self.unlock.password)
        {
            self.unlock.error = e.to_string();
            return;
        }
        if self.unlock.password.is_empty() {
            return;
        }
        if !self.lockout.check(Instant::now()) {
            LOCKED_OUT_MESSAGE.clone_into(&mut self.unlock.error);
            return;
        }
        let Some(vault) = self.vault.take() else {
            return;
        };
        let password = self.unlock.password.clone();
        self.job = Some(Job::start(ctx, vault, Work::Unlock { password, creating }));
    }

    /// Starts to change the master password.
    pub(crate) fn submit_change_password(&mut self, ctx: &Context, current: String, new: String) {
        if self.job.is_some() {
            return;
        }
        let Some(vault) = self.vault.take() else {
            return;
        };
        if let Some(c) = &mut self.change_password {
            c.busy = true;
            c.error.clear();
        }
        self.job = Some(Job::start(
            ctx,
            vault,
            Work::ChangePassword { current, new },
        ));
    }

    /// Takes the outcome of a finished job.
    fn poll_job(&mut self, ctx: &Context) {
        let Some(job) = &self.job else { return };
        let (vault, done) = match job.poll() {
            Poll::Waiting => {
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            Poll::Finished(vault, done) => (vault, done),
            // The thread ended without giving the vault back: start again with the file.
            Poll::Lost => (
                Vault::new(self.folder.vault_path(&self.config)),
                Done::Failed,
            ),
        };
        self.job = None;
        self.vault = Some(vault);
        match done {
            Done::Failed => {
                // Everything on screen belonged to a vault that is no longer open.
                self.lock();
                INTERNAL_ERROR.clone_into(&mut self.unlock.error);
            }
            Done::Unlock { result, creating } => match result {
                Ok(_) => {
                    self.lockout.succeeded();
                    self.scrub = true;
                    self.unlock.password.zeroize();
                    self.unlock.show = false;
                    self.unlock.error.clear();
                    self.has_vault = true;
                    self.tab = Tab::Logins;
                    self.last_activity = Instant::now();
                    self.tour_after_unlock(creating);
                }
                Err(Error::InvalidPassword) => {
                    self.unlock.error = if self.lockout.failed(Instant::now()) {
                        LOCKED_OUT_MESSAGE.to_owned()
                    } else {
                        "Invalid Password".to_owned()
                    };
                }
                Err(e) => self.unlock.error = e.to_string(),
            },
            Done::Verify(result) => self.reauth_checked(result),
            Done::ChangePassword(result) => match (result, &mut self.change_password) {
                (Ok(changed), _) => {
                    self.change_password = None;
                    self.message = Some(match changed.old_copy {
                        None => Message::info(
                            "Master password changed",
                            "Use the new password the next time you unlock.",
                        ),
                        // The change is made; what is left is a copy that has to go.
                        Some(copy) => Message::warning(
                            "Master password changed, but an old copy is left",
                            format!(
                                "Use the new password the next time you unlock.\n\nA copy of your \
                                 vault from before an upgrade could not be removed: {}\n\nIt still \
                                 opens with your OLD password. Delete that file yourself.",
                                copy.display()
                            ),
                        ),
                    });
                }
                (Err(e), Some(dialog)) => {
                    dialog.busy = false;
                    dialog.error = e.to_string();
                }
                (Err(e), None) => self.fail(e),
            },
        }
    }

    /// Opens a login's address (from `widgets::site_address`) in the browser and minimizes Mimi, so
    /// that the browser is what the user sees. This minimize does not lock the vault; Mimi comes back
    /// from the taskbar, or when autofill asks.
    pub(crate) fn open_site(&mut self, ctx: &Context, address: String) {
        ctx.open_url(egui::OpenUrl::new_tab(address));
        self.minimize_quietly(ctx);
    }

    /// Minimizes the window without locking the vault (see `watch_activity`).
    pub(crate) fn minimize_quietly(&mut self, ctx: &Context) {
        self.quiet_minimize = Some(Instant::now());
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    /// Locks after a time without use, or when the window is minimized.
    fn watch_activity(&mut self, ctx: &Context) {
        let (active, minimized) = ctx.input(|i| {
            let moved = i.pointer.delta() != egui::Vec2::ZERO;
            // While the window is hidden, the input is still that of the last frame shown.
            let shown = i.viewport().visible() != Some(false);
            (
                shown && (!i.events.is_empty() || moved),
                i.viewport().minimized == Some(true),
            )
        });
        if active {
            self.last_activity = Instant::now();
        }
        if !self.is_unlocked() {
            self.minimized_quietly = false;
            self.quiet_minimize = None;
        }
        // A job has the vault: this is looked at again when it gives it back.
        if !self.is_unlocked() || self.job.is_some() {
            return;
        }
        if minimized {
            // Minimizing locks, except when Mimi did it to get out of the browser's way. The idle
            // timer below still applies then.
            let ours = self.minimized_quietly
                || self
                    .quiet_minimize
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
            if !ours {
                self.lock();
                return;
            }
            self.minimized_quietly = true;
            self.quiet_minimize = None;
        } else if self.minimized_quietly {
            self.minimized_quietly = false;
            self.last_activity = Instant::now();
        }
        let minutes = self.config.idle_lock_minutes();
        if minutes > 0 {
            let limit = Duration::from_secs(u64::from(minutes) * 60);
            if self.last_activity.elapsed() >= limit {
                self.lock();
            } else {
                ctx.request_repaint_after(
                    (limit - self.last_activity.elapsed()).min(Duration::from_secs(15)),
                );
            }
        }
    }

    /// What must go on whether or not the window is being drawn: eframe does not call `ui` for
    /// a minimized or covered window.
    fn background(&mut self, ctx: &Context) {
        self.answer_show_requests(ctx);
        self.poll_job(ctx);
        self.clipboard.tick();
        if let Some(due) = self.clipboard.due_in() {
            ctx.request_repaint_after(due + Duration::from_millis(50));
        }
        self.poll_autofill(ctx);
        self.watch_activity(ctx);
        if std::mem::take(&mut self.scrub) {
            // egui keeps typed text, and an undo history of it, in its memory.
            ctx.data_mut(|d| d.clear());
        }
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if ctx.input_mut(|i| i.consume_shortcut(&LOCK_KEYS))
            && self.is_unlocked()
            && self.job.is_none()
        {
            self.lock();
        }
        // The tour has the keys while it is showing.
        if self.tour.is_none() && ctx.input_mut(|i| i.consume_shortcut(&GUIDE_KEYS)) {
            self.guide.open = true;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&UNLOCK_KEYS)) {
            self.focus_unlock(ctx);
        }
    }

    /// Brings the window forward and puts the cursor in the password field.
    pub(crate) fn focus_unlock(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        if !self.is_unlocked() {
            self.unlock.focus = true;
        }
    }

    /// Restores and brings forward the window when a second copy of Mimi was started.
    fn answer_show_requests(&mut self, ctx: &Context) {
        let asked = self
            .show_requests
            .as_ref()
            .is_some_and(crate::instance::ShowRequests::take);
        // The splash is in front of everything already, and shows the window when it ends.
        if asked && self.splash.is_over() {
            // A minimized window cannot take the focus: restore it first.
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            self.focus_unlock(ctx);
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let bar = egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    let can_lock = self.is_unlocked() && self.job.is_none();
                    if ui
                        .add_enabled(
                            can_lock,
                            egui::Button::new("Lock")
                                .shortcut_text(ui.ctx().format_shortcut(&LOCK_KEYS)),
                        )
                        .clicked()
                    {
                        self.lock();
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Unlock")
                                .shortcut_text(ui.ctx().format_shortcut(&UNLOCK_KEYS)),
                        )
                        .clicked()
                    {
                        self.focus_unlock(&ctx);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("About").clicked() {
                        self.show_about = true;
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("User guide")
                                .shortcut_text(ui.ctx().format_shortcut(&GUIDE_KEYS)),
                        )
                        .clicked()
                    {
                        self.guide.open = true;
                        ui.close();
                    }
                    if ui.button("Terms of Service").clicked() {
                        self.show_terms = true;
                        ui.close();
                    }
                    if ui.button("Privacy").clicked() {
                        self.show_privacy = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Check for updates…").clicked() {
                        self.check_for_updates(&ctx);
                        ui.close();
                    }
                });
            });
        });
        crate::tour::mark(&ctx, crate::tour::Spot::Menu, bar.response.rect);
    }

    /// Decides, as the vault opens, whether the welcome tour is shown (see `tour::on_unlock`).
    fn tour_after_unlock(&mut self, creating: bool) {
        let (start, record) = crate::tour::on_unlock(self.config.tour_seen(), creating);
        if let Some(seen) = record {
            self.config.set_tour_seen(seen);
            self.save_config();
        }
        self.tour_due = start;
    }

    /// Starts the tour now, on the first list.
    pub(crate) fn begin_tour(&mut self) {
        self.tab = Tab::Logins;
        self.tour = Some(crate::tour::Tour::default());
    }

    /// Draws the tour, if there is one, and does what it was asked. It waits while a message is
    /// up, so that the message can still be answered.
    fn show_tour(&mut self, ctx: &Context) {
        if self.tour_due && self.tour.is_none() && self.message.is_none() && self.is_unlocked() {
            self.tour_due = false;
            self.begin_tour();
        }
        let Some(tour) = &mut self.tour else { return };
        let asked = tour.show(ctx);
        if !tour.go(asked) {
            self.tour = None;
        }
        // The next card is drawn at once, not a frame late.
        if asked != crate::tour::Move::Stay {
            ctx.request_repaint();
        }
    }

    /// The windows and questions that float over the screens.
    fn dialogs(&mut self, ctx: &Context) {
        // Only the topmost modal reacts to keys, and a message is always on top.
        if let Some(m) = &self.message
            && crate::dialog::show_message(ctx, m)
        {
            self.message = None;
        }
        if self.message.is_some() {
            return;
        }
        self.editor_dialog(ctx);
        self.delete_dialog(ctx);
        self.autofill_dialog(ctx);
        self.pairing_dialog(ctx);
        self.reauth_dialog(ctx);
        self.change_password_dialog(ctx);
        self.export_dialogs(ctx);
        self.import_dialogs(ctx);
        self.restore_dialogs(ctx);
        self.delete_all_dialog(ctx);
    }
}

fn egui_theme(theme: Theme) -> egui::Theme {
    match theme {
        Theme::Dark => egui::Theme::Dark,
        Theme::Light => egui::Theme::Light,
    }
}

impl eframe::App for MimiApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.background(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // The program is not drawn until the splash screen is over. (The vault is still
        // locked then, so there is nothing to watch or clear.)
        if self.splash.show(&ctx) {
            return;
        }
        self.drive_screenshot(&ctx);
        self.shortcuts(&ctx);
        if self
            .copied
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(1500))
        {
            self.copied = None;
        }

        let title = format!("Mimi - {}", env!("CARGO_PKG_VERSION"));
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        // The tour points at what is drawn this frame.
        crate::tour::forget_marks(&ctx);
        self.menu_bar(ui);
        egui::CentralPanel::default().show(ui, |ui| {
            if self.is_unlocked() {
                self.vault_screen(ui);
            } else {
                self.unlock_screen(ui);
            }
        });
        self.dialogs(&ctx);
        self.guide.show(&ctx);
        self.update_window(&ctx);
        self.show_tour(&ctx);
        crate::docs::show(&ctx, &crate::docs::TERMS, &mut self.show_terms);
        crate::docs::show(&ctx, &crate::docs::PRIVACY, &mut self.show_privacy);
        crate::about::show(&ctx, &mut self.about, &mut self.show_about);
    }

    fn on_exit(&mut self) {
        self.clipboard.clear_now();
        if let Some(v) = &mut self.vault {
            v.lock();
        }
        self.cancel_printing();
    }
}

/// Where the settings and vault are, for `config::AppFolder`.
pub(crate) fn data_folder(args: &[String]) -> Option<AppFolder> {
    match args {
        [flag, dir] if flag == "--data" => {
            if inside_program_folder(std::path::Path::new(dir)) {
                eprintln!("--data must name a folder outside the one Mimi runs from.");
                return None;
            }
            Some(AppFolder::at(dir))
        }
        _ => AppFolder::standard(),
    }
}

/// Whether `dir` is the folder the program runs from, or inside it. Data does not belong there:
/// it is read-only for ordinary users when installed, and replaced when Mimi is updated.
pub(crate) fn inside_program_folder(dir: &std::path::Path) -> bool {
    let Some(program) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(std::path::Path::to_path_buf))
    else {
        return false;
    };
    resolved(dir).starts_with(resolved(&program))
}

/// `path` made absolute, with links resolved as far as the path exists (it may not yet), so that
/// two spellings of one place compare equal.
fn resolved(path: &std::path::Path) -> std::path::PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rest = Vec::new();
    let mut head = absolute.as_path();
    loop {
        if let Ok(real) = std::fs::canonicalize(head) {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                head = parent;
            }
            _ => return absolute,
        }
    }
}

/// The folder backups are offered in, made if it is not there.
pub(crate) fn ensure_backup_dir(folder: &AppFolder) -> PathBuf {
    let dir = folder.backup_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The name of the vault's folder, for the options page.
pub(crate) fn data_dir_text(folder: &AppFolder, config: &Config) -> String {
    folder.data_dir(config).display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, ViewportId};

    fn unlocked(name: &str, ctx: &Context) -> MimiApp {
        let folder = std::env::temp_dir().join(format!("mimi-app-{name}-{}", std::process::id()));
        let folder = AppFolder::at(&folder);
        crate::screenshot::seed(&folder);
        let mut app = MimiApp::new(ctx, folder);
        let vault = app.vault.as_mut().unwrap();
        vault.unlock(crate::screenshot::DEMO_PASSWORD).unwrap();
        app
    }

    fn window(minimized: bool, occluded: bool) -> RawInput {
        let mut input = RawInput::default();
        let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
        root.minimized = Some(minimized);
        root.occluded = Some(occluded);
        input
    }

    /// A call as eframe makes it for a window it is not drawing.
    fn hidden(app: &mut MimiApp, ctx: &Context, input: &RawInput) {
        let _ = ctx.run_logic(input, |ctx| app.background(ctx));
    }

    #[test]
    fn locks_when_minimized_though_nothing_is_drawn() {
        let ctx = Context::default();
        let mut app = unlocked("minimize", &ctx);
        hidden(&mut app, &ctx, &window(false, true));
        assert!(app.is_unlocked());
        hidden(&mut app, &ctx, &window(true, false));
        assert!(!app.is_unlocked());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_minimize_made_by_opening_a_website_does_not_lock_until_restored() {
        let ctx = Context::default();
        let mut app = unlocked("quiet-minimize", &ctx);
        app.open_site(&ctx, "https://example.com".to_owned());
        hidden(&mut app, &ctx, &window(true, false));
        assert!(app.is_unlocked());
        hidden(&mut app, &ctx, &window(true, false));
        assert!(app.is_unlocked());
        // Back from the taskbar; a later minimize by the user locks as usual.
        hidden(&mut app, &ctx, &window(false, false));
        assert!(app.is_unlocked());
        hidden(&mut app, &ctx, &window(true, false));
        assert!(!app.is_unlocked());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn input_from_before_the_window_was_covered_is_not_activity() {
        let ctx = Context::default();
        let mut app = unlocked("idle", &ctx);
        let mut shown = window(false, false);
        shown.events.push(Event::PointerMoved(egui::pos2(1.0, 1.0)));
        let mut output = ctx.run_ui(shown, |ui| app.background(ui.ctx()));
        output.textures_delta.clear();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(3600));
        app.last_activity = long_ago.unwrap();
        hidden(&mut app, &ctx, &window(false, true));
        assert!(!app.is_unlocked());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn unlocking_needs_the_password_and_five_wrong_ones_lock_the_door() {
        use super::testing::{finish_job, locked_app};
        let ctx = Context::default();
        let mut app = locked_app("unlock-lockout", &ctx);
        let try_with = |app: &mut MimiApp, password: &str| {
            app.unlock.password = password.to_owned();
            app.submit_unlock(&ctx);
            finish_job(app, &ctx);
        };

        for attempt in 1..mimi_core::lockout::MAX_FAILED_ATTEMPTS {
            try_with(&mut app, "not the master password");
            assert_eq!(app.unlock.error, "Invalid Password", "attempt {attempt}");
            assert!(!app.is_unlocked());
        }
        try_with(&mut app, "not the master password");
        assert_eq!(app.unlock.error, LOCKED_OUT_MESSAGE);

        // The right password is not tried while locked out, and the vault stays shut.
        app.unlock.password = crate::screenshot::DEMO_PASSWORD.to_owned();
        app.submit_unlock(&ctx);
        assert!(app.job.is_none(), "no key was derived");
        assert_eq!(app.unlock.error, LOCKED_OUT_MESSAGE);
        assert!(!app.is_unlocked());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn the_right_password_opens_the_vault_and_clears_the_form() {
        use super::testing::{finish_job, locked_app};
        let ctx = Context::default();
        let mut app = locked_app("unlock-ok", &ctx);
        assert!(app.has_vault && !app.is_unlocked());
        app.unlock.password = crate::screenshot::DEMO_PASSWORD.to_owned();
        app.submit_unlock(&ctx);
        finish_job(&mut app, &ctx);
        assert!(app.is_unlocked());
        let logins = app
            .secrets()
            .iter()
            .filter(|s| s.kind == mimi_core::secret::Kind::Login)
            .count();
        assert_eq!(logins, 6, "the made-up vault's logins");
        assert!(
            app.unlock.password.is_empty(),
            "the typed password was wiped"
        );
        assert!(app.unlock.error.is_empty());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_job_whose_thread_vanished_locks_and_says_so() {
        let ctx = Context::default();
        let mut app = unlocked("lost-job", &ctx);
        // The vault was handed to a thread that has ended without returning it.
        app.vault = None;
        app.job = Some(Job::lost());
        app.poll_job(&ctx);
        assert!(app.job.is_none(), "not waiting for it any longer");
        assert!(app.vault.is_some(), "there is a vault to unlock again");
        assert!(!app.is_unlocked());
        assert_eq!(app.unlock.error, INTERNAL_ERROR);
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_damaged_settings_file_is_said_and_kept() {
        let ctx = Context::default();
        let dir = std::env::temp_dir().join(format!("mimi-app-badconfig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let damaged = br#"{"dataPath": "E:\\Mine"#;
        std::fs::write(dir.join("config.json"), damaged).unwrap();

        let app = MimiApp::new(&ctx, AppFolder::at(&dir));
        let message = app.message.as_ref().expect("the person is told");
        assert!(message.text.contains("damaged"), "{}", message.text);
        assert!(message.text.contains("config.json.bad"), "{}", message.text);
        assert_eq!(std::fs::read(dir.join("config.json.bad")).unwrap(), damaged);
        assert_eq!(app.config, Config::default());

        // A good file says nothing.
        std::fs::write(dir.join("config.json"), br#"{"theme":"light"}"#).unwrap();
        assert!(MimiApp::new(&ctx, AppFolder::at(&dir)).message.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What tests of the app have in common.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// An app over a scratch folder with a made-up vault in it, locked.
    pub(crate) fn locked_app(name: &str, ctx: &Context) -> MimiApp {
        let dir = std::env::temp_dir().join(format!("mimi-app-{name}-{}", std::process::id()));
        let folder = AppFolder::at(&dir);
        crate::screenshot::seed(&folder);
        MimiApp::new(ctx, folder)
    }

    /// The same, unlocked.
    pub(crate) fn unlocked_app(name: &str, ctx: &Context) -> MimiApp {
        let mut app = locked_app(name, ctx);
        let vault = app.vault.as_mut().unwrap();
        vault.unlock(crate::screenshot::DEMO_PASSWORD).unwrap();
        app
    }

    /// Lets the job on its thread finish, and takes its outcome as the window would.
    pub(crate) fn finish_job(app: &mut MimiApp, ctx: &Context) {
        for _ in 0..1500 {
            app.poll_job(ctx);
            if app.job.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the job did not finish");
    }

    /// What the vault file holds.
    pub(crate) fn vault_bytes(app: &MimiApp) -> Vec<u8> {
        std::fs::read(app.folder.vault_path(&app.config)).unwrap()
    }
}

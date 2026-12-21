//! Files in and out: exports and imports (logins, notes, API keys), the LastPass CSV, backups and
//! restores, the data location, and printing.

use std::path::PathBuf;

use egui::{Context, RichText};
use mimi_core::config::{Config, VAULT_FILE, same_directory};
use mimi_core::exchange::{self, ExportKind, ImportError, Imported, Read};
#[cfg(test)]
use mimi_core::secret::keys;
use mimi_core::secret::{Kind, Secret};
use mimi_core::vault::Vault;
use mimi_core::{backup, lastpass, merge};
use zeroize::{Zeroize, Zeroizing};

use crate::app::{Conflict, Conflicts, ImportPassword, LastPassFlow, MimiApp, PendingRestore, Tab};
use crate::dialog::{self, Dialog, Message, paragraph};
use crate::lists::export_kind;
use crate::widgets::{error_text, note, password_field};

/// The kind of secret an import kind makes.
fn secret_kind(kind: ExportKind) -> Kind {
    match kind {
        ExportKind::Logins => Kind::Login,
        ExportKind::Notes => Kind::Note,
        ExportKind::ApiKeys => Kind::ApiKey,
    }
}

impl MimiApp {
    // ----- export -----

    /// The warning, then the optional password, then the file.
    pub(crate) fn export_dialogs(&mut self, ctx: &Context) {
        let Some(flow) = &mut self.export else { return };
        let kind = flow.kind;
        match &mut flow.password {
            None => {
                let answer = Dialog::new("export_warning", dialog::Kind::Warning, "Export not secure", &["Cancel", "Continue"]).show(ctx, |ui| {
                    paragraph(ui, "Export files are not encrypted by default. Save only to a trusted location and delete after use. Do not store in cloud or shared folders.");
                    ui.add_space(6.0);
                    paragraph(ui, "You can optionally add password protection when exporting for extra security.");
                });
                match answer {
                    Some(1) => flow.password = Some((String::new(), false)),
                    Some(_) => self.export = None,
                    None => {}
                }
            }
            Some((password, show)) => {
                let mut enter = false;
                let mut d = Dialog::new(
                    "export_password",
                    dialog::Kind::Plain,
                    "Optional password protection",
                    &["Cancel", "Export"],
                );
                d.default = None;
                let answer = d.show(ctx, |ui| {
                    paragraph(ui, "Add a password to encrypt the export file. Leave blank to export unencrypted (less secure if the file is stolen).");
                    ui.add_space(8.0);
                    ui.label("Export password (optional)");
                    let r = password_field(ui, password, show, "Leave blank for unencrypted export", ui.available_width() - 40.0);
                    enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                match answer {
                    Some(1) => self.finish_export(kind),
                    Some(_) => {
                        password.zeroize();
                        self.export = None;
                    }
                    None if enter => self.finish_export(kind),
                    None => {}
                }
            }
        }
    }

    fn finish_export(&mut self, kind: ExportKind) {
        let Some(flow) = self.export.take() else {
            return;
        };
        let password = flow
            .password
            .as_ref()
            .map(|(p, _)| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        let chosen: Vec<&Secret> = self
            .secrets()
            .iter()
            .filter(|s| flow.ids.contains(&s.id))
            .collect();
        let count = chosen.len();
        if count == 0 {
            return;
        }
        let made = exchange::export(kind, &chosen, password.as_deref());
        if let Some(mut p) = password.clone() {
            use zeroize::Zeroize;
            p.zeroize();
        }
        // A plain export is every password in one text: wiped when this is done with it.
        let text = match made {
            Ok(text) => Zeroizing::new(text),
            Err(e) => return self.fail(format!("Export failed: {e}")),
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(format!("Export {}", kind.label()))
            .set_file_name(exchange::default_file_name(kind))
            .add_filter("JSON files", &["json"]);
        if let Some(dir) = dirs_downloads() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let path = with_extension(path, "json");
        match std::fs::write(&path, text.as_bytes()) {
            Ok(()) => {
                self.error.clear();
                let n = count;
                self.message = Some(Message::info(
                    "Export saved",
                    format!(
                        "{n} {} saved to {}.{}",
                        kind.label(),
                        path.display(),
                        if password.is_some() {
                            ""
                        } else {
                            " The file is not encrypted: delete it after use."
                        }
                    ),
                ));
            }
            Err(e) => self.fail(format!("Export failed: {e}")),
        }
    }

    // ----- import -----

    /// Asks for a file and imports what is in it.
    pub(crate) fn start_import(&mut self, kind: &Kind) {
        let Some(kind) = export_kind(kind) else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(format!("Select {} export file", kind.label()))
            .add_filter("JSON files", &["json"])
            .pick_file()
        else {
            return;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => Zeroizing::new(t),
            Err(e) => return self.fail(format!("Failed to read file: {e}")),
        };
        match exchange::read(&text, kind) {
            Ok(Read::NeedsPassword) => {
                self.import_password = Some(ImportPassword {
                    path,
                    kind,
                    password: String::new(),
                    show: false,
                    error: String::new(),
                });
            }
            Ok(Read::Items(items)) => {
                self.error.clear();
                self.apply_imported(kind, items);
            }
            Err(e) => self.import_failed(e),
        }
    }

    fn import_failed(&mut self, e: ImportError) {
        match e {
            ImportError::WrongType(text) => {
                self.message = Some(Message::warning("Wrong file type", text))
            }
            ImportError::Failed(text) => self.fail(text),
        }
    }

    /// The password of an encrypted export, the entries that match what is there, and the LastPass
    /// questions.
    pub(crate) fn import_dialogs(&mut self, ctx: &Context) {
        self.import_password_dialog(ctx);
        self.conflicts_dialog(ctx);
        self.lastpass_dialog(ctx);
    }

    fn import_password_dialog(&mut self, ctx: &Context) {
        let Some(form) = &mut self.import_password else {
            return;
        };
        let mut enter = false;
        let mut d = Dialog::new(
            "import_password",
            dialog::Kind::Plain,
            "Password required",
            &["Cancel", "Import"],
        );
        d.default = None;
        let noun = form.kind.label();
        let answer = d.show(ctx, |ui| {
            paragraph(
                ui,
                &format!(
                    "This {noun} export file is password protected. Enter the password to import."
                ),
            );
            ui.add_space(8.0);
            ui.label("Export password");
            let r = password_field(
                ui,
                &mut form.password,
                &mut form.show,
                "Enter export password",
                ui.available_width() - 40.0,
            );
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            error_text(ui, &form.error);
        });
        if answer == Some(0) {
            form.password.zeroize();
            self.import_password = None;
            return;
        }
        if answer != Some(1) && !enter {
            return;
        }
        if form.password.trim().is_empty() {
            "Enter the export password.".clone_into(&mut form.error);
            return;
        }
        let kind = form.kind;
        let result = std::fs::read_to_string(&form.path)
            .map(Zeroizing::new)
            .map_err(|e| ImportError::Failed(format!("Failed to read file: {e}")))
            .and_then(|text| exchange::read_encrypted(&text, &form.password, kind));
        match result {
            Ok(items) => {
                form.password.zeroize();
                self.import_password = None;
                self.error.clear();
                self.apply_imported(kind, items);
            }
            Err(e) => {
                form.password.clear();
                form.error = e.to_string();
            }
        }
    }

    /// Adds the entries that are new now; asks about the ones that match what is there.
    fn apply_imported(&mut self, kind: ExportKind, items: Vec<Imported>) {
        let secret_kind = secret_kind(kind);
        let mut new = Vec::new();
        let mut conflicts = Vec::new();
        for imported in items {
            match merge::find(&secret_kind, self.secrets(), &imported) {
                Some(existing) => conflicts.push(Conflict {
                    existing_id: existing.id.clone(),
                    imported,
                    chosen: false,
                }),
                None => new.push(imported),
            }
        }
        if !new.is_empty() {
            self.create_imported(&secret_kind, new);
        }
        if conflicts.is_empty() {
            self.tab = Tab::of(&secret_kind);
        } else {
            self.conflicts = Some(Conflicts {
                kind,
                items: conflicts,
            });
        }
    }

    fn create_imported(&mut self, kind: &Kind, items: Vec<Imported>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        for item in items {
            if let Err(e) = vault.create_secret(kind.clone(), &item.name, &item.fields) {
                return self.fail(format!("Import failed: {e}"));
            }
        }
        self.tab = Tab::of(kind);
    }

    /// Merges the entries ticked into the ones they match.
    fn merge_imported(&mut self, kind: &Kind, items: Vec<Conflict>) {
        for item in items.into_iter().filter(|c| c.chosen) {
            let Some(existing) = self.secrets().iter().find(|s| s.id == item.existing_id) else {
                continue;
            };
            let (name, mut fields) = merge::merged(existing, &item.imported);
            let Some(vault) = self.vault.as_mut() else {
                fields.zeroize();
                return;
            };
            let saved = vault.update_secret(&item.existing_id, &name, &fields);
            fields.zeroize();
            if let Err(e) = saved {
                return self.fail(format!("Import failed: {e}"));
            }
        }
        self.tab = Tab::of(kind);
    }

    fn conflicts_dialog(&mut self, ctx: &Context) {
        let Some(c) = &mut self.conflicts else { return };
        let (title, text) = match c.kind {
            ExportKind::Logins => (
                "Merge with existing logins",
                "These logins already exist. Choose which to merge. Where the file has a value it replaces what is there; comments are added to the ones you have.",
            ),
            ExportKind::Notes => (
                "Merge with existing notes",
                "These notes already exist. Choose which to merge. A note that differs is added after the one you have.",
            ),
            ExportKind::ApiKeys => (
                "Merge with existing API keys",
                "These API keys already exist. Choose which to merge. Where the file has a value it replaces what is there; comments are added to the ones you have.",
            ),
        };
        let mut d = Dialog::new(
            "conflicts",
            dialog::Kind::Warning,
            title,
            &["Cancel", "Merge selected"],
        );
        d.default = None;
        let answer = d.show_wide(ctx, 520.0, |ui| {
            paragraph(ui, text);
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for item in &mut c.items {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(
                                &mut item.chosen,
                                RichText::new(&item.imported.name).strong(),
                            );
                            if !item.imported.fields.url.is_empty() {
                                note(ui, &item.imported.fields.url);
                            }
                            if !item.imported.fields.username.is_empty() {
                                note(ui, &item.imported.fields.username);
                            }
                        });
                    }
                });
        });
        match answer {
            Some(1) => {
                if let Some(c) = self.conflicts.take() {
                    self.merge_imported(&secret_kind(c.kind), c.items);
                }
            }
            Some(_) => self.conflicts = None,
            None => {}
        }
    }

    // ----- LastPass -----

    pub(crate) fn start_lastpass_import(&mut self) {
        self.error.clear();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Select LastPass CSV file")
            .add_filter("CSV files", &["csv"])
            .pick_file()
        else {
            return;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => Zeroizing::new(t),
            Err(e) => return self.fail(format!("Failed to read file: {e}")),
        };
        let logins = lastpass::parse(&text);
        if logins.is_empty() {
            return self.fail("No logins found in the CSV file. (Secure notes are not imported.)");
        }
        let mut new = Vec::new();
        let mut items = Vec::new();
        for imported in logins {
            match merge::find_login(self.secrets(), &imported) {
                Some(existing) => items.push(Conflict {
                    existing_id: existing.id.clone(),
                    imported,
                    chosen: false,
                }),
                None => new.push(imported),
            }
        }
        let flow = LastPassFlow { new, items };
        if flow.items.is_empty() {
            self.apply_lastpass(flow);
        } else {
            self.lastpass = Some(flow);
        }
    }

    fn lastpass_dialog(&mut self, ctx: &Context) {
        let Some(flow) = &mut self.lastpass else {
            return;
        };
        let n = flow.items.len();
        let mut d = Dialog {
            default: None,
            cancel: Some(2),
            ..Dialog::new(
                "lastpass",
                dialog::Kind::Warning,
                "Conflicting entries",
                &["Ignore all", "Overwrite all", "Cancel", "Apply"],
            )
        };
        d.cancel = Some(2);
        let mut all = None;
        let answer = d.show_wide(ctx, 600.0, |ui| {
            paragraph(
                ui,
                &format!(
                    "{n} conflicting entr{} found. Choose to ignore (keep existing) or overwrite with imported data for each.",
                    if n == 1 { "y" } else { "ies" }
                ),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                for item in &mut flow.items {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&item.imported.name).strong());
                        if !item.imported.fields.url.is_empty() {
                            note(ui, &item.imported.fields.url);
                        }
                        ui.radio_value(&mut item.chosen, false, "Ignore");
                        ui.radio_value(&mut item.chosen, true, "Overwrite");
                    });
                }
            });
        });
        match answer {
            Some(0) => all = Some(false),
            Some(1) => all = Some(true),
            Some(2) => self.lastpass = None,
            Some(_) => {
                if let Some(flow) = self.lastpass.take() {
                    self.apply_lastpass(flow);
                }
            }
            None => {}
        }
        if let (Some(choice), Some(flow)) = (all, &mut self.lastpass) {
            flow.items.iter_mut().for_each(|c| c.chosen = choice);
        }
    }

    fn apply_lastpass(&mut self, flow: LastPassFlow) {
        let any_overwrite = flow.items.iter().any(|c| c.chosen);
        let any_new = !flow.new.is_empty();
        self.create_imported(&Kind::Login, flow.new);
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        for item in flow.items.into_iter().filter(|c| c.chosen) {
            let result = vault.update_secret(
                &item.existing_id,
                &item.imported.name,
                &item.imported.fields,
            );
            if let Err(e) = result {
                return self.fail(format!("Import failed: {e}"));
            }
        }
        self.error.clear();
        if any_new || any_overwrite {
            self.tab = Tab::Logins;
        }
    }

    // ----- backup and restore -----

    pub(crate) fn backup_data(&mut self) {
        self.backup_status = None;
        let dir = crate::app::ensure_backup_dir(&self.folder);
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save backup")
            .set_directory(dir)
            .set_file_name(backup::default_file_name())
            .add_filter("Zip files", &["zip"])
            .save_file()
        else {
            return;
        };
        let path = with_extension(path, "zip");
        let vault_path = self.folder.vault_path(&self.config);
        let config_path = self.folder.config_path();
        let result = backup::write(
            &path,
            &[
                (vault_path.as_path(), VAULT_FILE),
                (config_path.as_path(), mimi_core::config::CONFIG_FILE),
            ],
        );
        self.backup_status = Some(match result {
            Ok(()) => (format!("Backup saved to {}", path.display()), false),
            Err(e) => (e.to_string(), true),
        });
    }

    pub(crate) fn restore_from_backup(&mut self) {
        self.backup_status = None;
        let dir = crate::app::ensure_backup_dir(&self.folder);
        let Some(path) = rfd::FileDialog::new()
            .set_title("Select backup file")
            .set_directory(dir)
            .add_filter("Zip files", &["zip"])
            .pick_file()
        else {
            return;
        };
        self.restore_from_path(&path);
    }

    /// Reads the backup at `path` and, if it is sound, sets it up to be restored. Nothing is
    /// changed yet: that waits for the person's choices and the master password.
    pub(crate) fn restore_from_path(&mut self, path: &std::path::Path) {
        let fail = |app: &mut Self, text: String| app.backup_status = Some((text, true));
        let contents = match backup::read(path) {
            Ok(b) => b,
            Err(e) => return fail(self, e.to_string()),
        };
        let Some(vault) = contents.vault else {
            return fail(self, "Backup file must contain vault.enc".to_owned());
        };
        // A file that is not a vault must not get as far as replacing one.
        if let Err(e) = Vault::check_file_bytes(&vault) {
            let why = match e {
                mimi_core::Error::NewerVersion => e.to_string(),
                _ => "The vault.enc in this backup is not a valid Mimi vault, so nothing was \
                      restored. Your current vault was not changed."
                    .to_owned(),
            };
            return fail(self, why);
        }
        // Everything is decided before anything is changed, so that Cancel leaves all as it was.
        let current = self.folder.data_dir(&self.config);
        let restored = match contents
            .config
            .as_deref()
            .map(Config::parse_backup)
            .transpose()
        {
            Ok(c) => c,
            Err(e) => return fail(self, e.to_string()),
        };
        // Always asked about, and then the master password: a backup replaces the vault.
        let backup = restored
            .as_ref()
            .and_then(Config::data_path)
            .unwrap_or_else(|| current.clone());
        self.pending_restore = Some(PendingRestore {
            vault,
            config: restored,
            current,
            backup,
            chosen: None,
        });
    }

    /// Puts the vault (and the settings, if the backup had them) in `dir`, and locks.
    pub(crate) fn write_restored(&mut self, dir: PathBuf, vault: &[u8], config: Option<Config>) {
        // Through a flushed temporary file, so that a failure or a power cut cannot leave half a
        // vault.
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            mimi_core::atomic::write(&dir.join(VAULT_FILE), vault)
        };
        if let Err(e) = write() {
            self.backup_status = Some((format!("Restore failed: {e}"), true));
            return;
        }
        if let Some(mut config) = config {
            config.set_data_path(&dir);
            if let Err(e) = config.save(&self.folder.config_path()) {
                self.backup_status = Some((format!("Restore failed: {e}"), true));
                return;
            }
            self.config = config;
        }
        self.reopen_vault();
        self.backup_status = Some((
            "Restore complete. Please unlock with your master password.".to_owned(),
            false,
        ));
    }

    // ----- data location -----

    pub(crate) fn browse_data_location(&mut self) {
        let current = self.folder.data_dir(&self.config);
        let Some(chosen) = rfd::FileDialog::new()
            .set_title("Select data folder")
            .set_directory(&current)
            .pick_folder()
        else {
            return;
        };
        if crate::app::inside_program_folder(&chosen) {
            return self.fail("Choose a folder outside the folder Mimi is installed in: program folders are not for your data.");
        }
        let mut note_text = None;
        if !same_directory(&chosen, &current) {
            let (from, to) = (current.join(VAULT_FILE), chosen.join(VAULT_FILE));
            if to.exists() {
                // A vault already there is not replaced: it is the one that will be used.
                note_text = Some(
                    "That folder already has a vault, which will be used. Your previous vault was left where it was.",
                );
            } else if from.exists()
                && let Err(e) = std::fs::copy(&from, &to)
            {
                return self.fail(format!("Could not copy the vault to the new folder: {e}"));
            }
        }
        if looks_shared(&chosen) {
            note_text = Some(
                "That folder looks like a network or cloud-synced folder. The vault is encrypted, but other people or services may be able to see or change the file, and a sync conflict can bring back an older copy.",
            );
        }
        self.config.set_data_path(&chosen);
        self.save_config();
        self.reopen_vault();
        if let Some(text) = note_text {
            self.message = Some(Message::info("Data location changed", text));
        }
    }

    // ----- printing -----

    pub(crate) fn print_selected(&mut self, kind: &Kind, ids: &[String]) {
        let chosen: Vec<&Secret> = self
            .secrets()
            .iter()
            .filter(|s| &s.kind == kind && ids.contains(&s.id))
            .collect();
        if chosen.is_empty() {
            return;
        }
        let html = crate::print::page(kind, &chosen);
        match crate::print::open(html) {
            Ok(job) => {
                self.error.clear();
                self.print_jobs.retain(|j| !j.finished());
                self.print_jobs.push(job);
            }
            Err(e) => self.fail(e),
        }
    }
}

/// The folder exports are offered in.
fn dirs_downloads() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| PathBuf::from(h).join("Downloads"))
        .filter(|p| p.is_dir())
}

/// `path`, with `ext` added if it has none of its own.
fn with_extension(path: PathBuf, ext: &str) -> PathBuf {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".");
        name.push(ext);
        PathBuf::from(name)
    }
}

/// Whether a folder is on the network or in a well-known cloud sync folder.
fn looks_shared(path: &std::path::Path) -> bool {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\") {
        return true;
    }
    path.components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        [
            "onedrive",
            "dropbox",
            "google drive",
            "googledrive",
            "icloud",
            "box sync",
            "pcloud",
        ]
        .iter()
        .any(|n| name.starts_with(n))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_is_added_only_when_missing() {
        assert_eq!(
            with_extension(PathBuf::from("a/b"), "zip"),
            PathBuf::from("a/b.zip")
        );
        assert_eq!(
            with_extension(PathBuf::from("a/b.ZIP"), "zip"),
            PathBuf::from("a/b.ZIP")
        );
        assert_eq!(
            with_extension(PathBuf::from("a/b.txt"), "json"),
            PathBuf::from("a/b.txt.json")
        );
    }

    #[test]
    fn network_and_cloud_folders_are_noticed() {
        use std::path::Path;
        assert!(super::looks_shared(Path::new(r"\\server\share\mimi")));
        assert!(super::looks_shared(Path::new(
            r"C:\Users\a\OneDrive - Work\mimi"
        )));
        assert!(!super::looks_shared(Path::new(
            r"C:\Users\a\AppData\Roaming\Mimi"
        )));
    }

    // ----- restore and import, without the file pickers -----

    use crate::app::testing::{unlocked_app, vault_bytes};

    fn zip_with(app: &MimiApp, name: &str, entries: &[(&[u8], &str)]) -> PathBuf {
        let dir = app.folder.path().join("zips");
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        for (i, (bytes, in_zip)) in entries.iter().enumerate() {
            let file = dir.join(format!("{name}-{i}"));
            std::fs::write(&file, bytes).unwrap();
            files.push((file, *in_zip));
        }
        let zip = dir.join(format!("{name}.zip"));
        let pairs: Vec<(&std::path::Path, &str)> =
            files.iter().map(|(f, n)| (f.as_path(), *n)).collect();
        backup::write(&zip, &pairs).unwrap();
        zip
    }

    fn done(app: MimiApp) {
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_backup_that_is_not_sound_changes_nothing_and_says_why() {
        let ctx = egui::Context::default();
        let mut app = unlocked_app("restore-bad", &ctx);
        let before = vault_bytes(&app);

        let not_a_zip = app.folder.path().join("notes.zip");
        std::fs::write(&not_a_zip, b"this is not a zip").unwrap();
        let no_vault = zip_with(&app, "no-vault", &[(b"x", "other.txt")]);
        let not_a_vault = zip_with(&app, "junk", &[(b"MZ garbage, not JSON", "vault.enc")]);
        let newer = zip_with(
            &app,
            "newer",
            &[(br#"{"version":9,"salt":"AA==","data":"AA=="}"#, "vault.enc")],
        );
        let bad_config = {
            let vault = vault_bytes(&app);
            zip_with(
                &app,
                "bad-config",
                &[
                    (&vault, "vault.enc"),
                    (br#"{"dataPath": 7}"#, "config.json"),
                ],
            )
        };

        for (what, zip, words) in [
            ("not a zip", not_a_zip, ""),
            ("no vault", no_vault, "must contain vault.enc"),
            ("not a vault", not_a_vault, "not a valid Mimi vault"),
            ("newer", newer, "newer version"),
            ("bad config", bad_config, "config.json"),
        ] {
            app.backup_status = None;
            app.restore_from_path(&zip);
            let (text, is_error) = app.backup_status.clone().expect(what);
            assert!(is_error && text.contains(words), "{what}: {text}");
            assert!(app.pending_restore.is_none(), "{what}: nothing is waiting");
            assert_eq!(vault_bytes(&app), before, "{what}: the vault is as it was");
        }
        done(app);
    }

    #[test]
    fn a_sound_backup_waits_for_the_choice_and_replaces_the_vault_only_then() {
        let ctx = egui::Context::default();
        let mut app = unlocked_app("restore-good", &ctx);
        let here = app.folder.data_dir(&app.config);
        let elsewhere = app.folder.path().join("elsewhere");
        let backed_up = vault_bytes(&app);
        let config = format!(
            r#"{{"dataPath":{:?},"theme":"light"}}"#,
            elsewhere.to_str().unwrap()
        );
        let zip = zip_with(
            &app,
            "good",
            &[
                (&backed_up, "vault.enc"),
                (config.as_bytes(), "config.json"),
            ],
        );
        // The vault now is a different one.
        std::fs::write(app.folder.vault_path(&app.config), b"something newer").unwrap();

        app.restore_from_path(&zip);
        let pending = app
            .pending_restore
            .as_ref()
            .expect("waiting for the choice");
        assert_eq!(pending.current, here);
        assert_eq!(
            pending.backup, elsewhere,
            "the folder the backup was made with"
        );
        assert_eq!(pending.chosen, None);
        assert_eq!(
            std::fs::read(app.folder.vault_path(&app.config)).unwrap(),
            b"something newer",
            "nothing is replaced before the password"
        );

        // Choosing the backup's own folder, and confirming.
        app.finish_restore(true);
        assert_eq!(
            std::fs::read(elsewhere.join("vault.enc")).unwrap(),
            backed_up
        );
        assert!(!elsewhere.join("vault.enc.tmp").exists());
        assert_eq!(app.config.data_path(), Some(elsewhere));
        let saved = std::fs::read_to_string(app.folder.config_path()).unwrap();
        assert!(
            saved.contains("elsewhere") && saved.contains("light"),
            "{saved}"
        );
        assert!(!app.is_unlocked());
        done(app);
    }

    fn login(name: &str, url: &str, password: &str, comments: &str) -> Imported {
        Imported {
            name: name.into(),
            fields: mimi_core::secret::Fields {
                url: url.into(),
                username: "me".into(),
                password: password.into(),
                comments: comments.into(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn an_import_adds_the_new_and_asks_about_the_matching() {
        let ctx = egui::Context::default();
        let mut app = unlocked_app("import-conflicts", &ctx);
        let before = app.secrets().len();
        // "GitHub" at its URL is in the made-up vault already.
        let items = vec![
            login("Brand new", "https://new.example", "pw-new", ""),
            login(
                "github",
                " https://GITHUB.com ",
                "pw-imported",
                "from the file",
            ),
        ];
        app.apply_imported(ExportKind::Logins, items);

        assert_eq!(
            app.secrets().len(),
            before + 1,
            "only the new one was added"
        );
        assert!(app.secrets().iter().any(|s| s.name == "Brand new"));
        let conflicts = app.conflicts.as_ref().expect("asks about the match");
        assert_eq!(conflicts.items.len(), 1);
        let github = app.secrets().iter().find(|s| s.name == "GitHub").unwrap();
        assert_eq!(conflicts.items[0].existing_id, github.id);
        assert_eq!(
            github.text(keys::PASSWORD),
            "correct-horse-battery",
            "not changed yet"
        );
        done(app);
    }

    #[test]
    fn merging_takes_only_the_entries_that_were_ticked() {
        let ctx = egui::Context::default();
        let mut app = unlocked_app("import-merge", &ctx);
        let find = |app: &MimiApp, name: &str| {
            app.secrets()
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .clone()
        };
        let (github, gmail) = (find(&app, "GitHub"), find(&app, "Gmail"));
        let conflict = |secret: &Secret, chosen: bool| Conflict {
            imported: login(
                &secret.name,
                secret.text(keys::URL),
                "pw-imported",
                "from the file",
            ),
            existing_id: secret.id.clone(),
            chosen,
        };
        app.merge_imported(
            &Kind::Login,
            vec![conflict(&github, true), conflict(&gmail, false)],
        );

        let (github, gmail) = (find(&app, "GitHub"), find(&app, "Gmail"));
        // What is imported wins where it has text, and comments are joined.
        assert_eq!(github.text(keys::PASSWORD), "pw-imported");
        assert_eq!(
            github.text(keys::COMMENTS),
            "Made up for the picture.\nfrom the file"
        );
        assert_eq!(
            gmail.text(keys::PASSWORD),
            "correct-horse-battery",
            "not ticked, not merged"
        );
        done(app);
    }
}

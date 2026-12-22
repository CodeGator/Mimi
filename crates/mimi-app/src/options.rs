//! The Options tab, and the dialogs it opens: changing the master password, restoring a backup and
//! deleting everything.

use egui::{Context, RichText, Ui};
use egui_phosphor::regular as icon;
use mimi_core::config::{IDLE_LOCK_CHOICES, Theme};
use mimi_core::password;
use zeroize::Zeroize;

use crate::app::{ChangePassword, MimiApp, PendingRestore};
use crate::dialog::{self, Dialog, Message, paragraph};
use crate::widgets::{
    card, danger_button, danger_card, error_text, icon_button, note, password_field, section_title,
    strength_text,
};

/// What must be typed to delete everything.
/// The widest a card of the Options tab is.
const CARD_WIDTH: f32 = 640.0;

const CONFIRM_PHRASE: &str = "delete everything";

fn minutes_label(minutes: u32) -> String {
    if minutes == 0 {
        "Never".to_owned()
    } else {
        format!("{minutes} minutes")
    }
}

impl MimiApp {
    pub(crate) fn options_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // The cards are no wider than this; in a wider window they sit in the middle.
            let width = ui.available_width().min(CARD_WIDTH);
            let pad = (ui.available_width() - width) / 2.0;
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(width);
                card(ui, |ui| {
                    section_title(ui, "Theme");
                    ui.horizontal(|ui| {
                        let current = self.config.theme();
                        for (theme, label) in [(Theme::Light, "Light"), (Theme::Dark, "Dark")] {
                            if ui.add(egui::Button::selectable(current == theme, label)).clicked() {
                                self.set_theme(&ctx, theme);
                            }
                        }
                    });
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    section_title(ui, "Inactivity");
                    note(ui, "The vault can lock automatically after a period of inactivity.");
                    ui.horizontal(|ui| {
                        ui.label("Lock after");
                        let current = self.config.idle_lock_minutes();
                        egui::ComboBox::from_id_salt("idle")
                            .selected_text(minutes_label(current))
                            .show_ui(ui, |ui| {
                                // Longest last, "Never" at the end, as MimiDesktop lists them.
                                let order = IDLE_LOCK_CHOICES.iter().copied().filter(|&m| m != 0).chain([0]);
                                for m in order {
                                    if ui.selectable_label(current == m, minutes_label(m)).clicked() {
                                        self.config.set_idle_lock_minutes(m);
                                        self.save_config();
                                    }
                                }
                            });
                    });
                });
                ui.add_space(8.0);
                self.autofill_card(ui);
                ui.add_space(8.0);
                card(ui, |ui| {
                    section_title(ui, "Welcome tour");
                    note(ui, "A short walk through the main parts of the window. It is shown once, when a vault is first made.");
                    // Ticking it again is the reset: the tour comes the next time the vault is unlocked.
                    let mut at_unlock = self.config.tour_seen() != Some(true);
                    if ui
                        .checkbox(&mut at_unlock, "Show the welcome tour the next time the vault is unlocked")
                        .changed()
                    {
                        self.config.set_tour_seen(!at_unlock);
                        self.save_config();
                    }
                    if ui.button("Show the welcome tour now").clicked() {
                        self.begin_tour();
                    }
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    section_title(ui, "Backup / Restore");
                    note(ui, "Store backups only on trusted, non-shared storage. Do not put backup files in cloud sync folders.");
                    if let Some((text, failed)) = &self.backup_status {
                        if *failed {
                            error_text(ui, text);
                        } else {
                            ui.label(text);
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Backup data").clicked() {
                            self.backup_data();
                        }
                        if ui.button("Restore from backup").clicked() {
                            self.confirm_restore = true;
                        }
                    });
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    section_title(ui, "Convert");
                    note(ui, "Import logins from a LastPass CSV export. Secure notes are not imported. Conflicting entries can be ignored or overwritten.");
                    if ui.button("Import from LastPass CSV").clicked() {
                        self.start_lastpass_import();
                    }
                });
                ui.add_space(8.0);
                danger_card(ui, |ui| {
                    section_title(ui, "Password");
                    note(ui, "Change the master password for your vault. This action cannot be undone!");
                    if danger_button(ui, "Change master password", true).clicked() {
                        self.change_password = Some(ChangePassword::default());
                    }
                });
                ui.add_space(8.0);
                danger_card(ui, |ui| {
                    section_title(ui, "Data location");
                    note(ui, "Change the storage location of your vault.");
                    ui.label(RichText::new(crate::app::data_dir_text(&self.folder, &self.config)).monospace());
                    if danger_button(ui, "Change storage folder", true).clicked() {
                        self.browse_data_location();
                    }
                });
                ui.add_space(8.0);
                danger_card(ui, |ui| {
                    let color = crate::style::palette(&ctx).error;
                    ui.label(RichText::new("Delete Data").size(16.0).strong().color(color));
                    note(ui, "Delete ALL the data for your vault. This action cannot be undone!");
                    if danger_button(ui, "Delete all data", true).clicked() {
                        self.delete_all = Some(String::new());
                    }
                });
                    ui.add_space(8.0);
                    ui.add_space(12.0);
                });
            });
        });
    }

    /// The change of master password form.
    pub(crate) fn change_password_dialog(&mut self, ctx: &Context) {
        let Some(mut form) = self.change_password.take() else {
            return;
        };
        let mut submit = None;
        let mut show_rules = false;
        let busy = form.busy;
        let answer = {
            let mut d = Dialog::new(
                "change_password",
                dialog::Kind::Plain,
                "Change master password",
                &["Cancel", "Change master password"],
            );
            d.default = None;
            d.disabled = if busy { &[0, 1] } else { &[] };
            d.show(ctx, |ui| {
                let width = ui.available_width() - 40.0;
                ui.label("Current password");
                password_field(
                    ui,
                    &mut form.current,
                    &mut form.show[0],
                    "Current master password",
                    width,
                );
                ui.label("New password");
                password_field(
                    ui,
                    &mut form.new,
                    &mut form.show[1],
                    "New master password",
                    width,
                );
                if !form.new.is_empty() {
                    strength_text(ui, &password::strength(&form.new));
                }
                ui.horizontal(|ui| {
                    if ui.button("Generate a strong password").clicked() {
                        let made = password::generate(20, password::Charset::default());
                        form.new.clone_from(&made);
                        form.confirm = made;
                        form.show[1] = true;
                        form.show[2] = true;
                    }
                    if icon_button(ui, icon::QUESTION, "Password rules", true).clicked() {
                        show_rules = true;
                    }
                });
                if form.show[1] && !form.new.is_empty() {
                    note(ui, "Write it down somewhere safe: it cannot be recovered.");
                }
                ui.label("Confirm new password");
                password_field(
                    ui,
                    &mut form.confirm,
                    &mut form.show[2],
                    "Confirm new password",
                    width,
                );
                error_text(ui, &form.error);
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        note(ui, "Changing the password…");
                    });
                }
            })
        };
        if show_rules {
            self.message = Some(Message::info("Master password rules", password::rules()));
        }
        match answer {
            Some(0) => {
                self.scrub = true;
                form.current.zeroize();
                form.new.zeroize();
                form.confirm.zeroize();
                return;
            }
            Some(1) => {
                form.error.clear();
                if form.current.trim().is_empty() {
                    "Enter your current password.".clone_into(&mut form.error);
                } else if form.new.trim().is_empty() {
                    "Enter a new password.".clone_into(&mut form.error);
                } else if let Err(e) = mimi_core::vault::check_new_master_password(&form.new) {
                    form.error = e.to_string();
                } else if form.new != form.confirm {
                    "New password and confirmation do not match.".clone_into(&mut form.error);
                } else {
                    submit = Some((form.current.clone(), form.new.clone()));
                }
            }
            _ => {}
        }
        self.change_password = Some(form);
        if let Some((current, new)) = submit {
            self.submit_change_password(ctx, current, new);
        }
    }

    /// Asks before restoring, and where, if the backup was made with another data folder.
    pub(crate) fn restore_dialogs(&mut self, ctx: &Context) {
        if self.confirm_restore {
            let mut d = Dialog::new(
                "confirm_restore",
                dialog::Kind::Warning,
                "Restore from backup",
                &["Cancel", "Restore"],
            );
            d.default = None;
            d.danger = Some(1);
            match d.show(ctx, |ui| {
                paragraph(
                    ui,
                    "Restoring from a backup will overwrite your current vault data. This action cannot be undone. Do you want to continue?",
                );
            }) {
                Some(1) => {
                    self.confirm_restore = false;
                    self.restore_from_backup();
                }
                Some(_) => self.confirm_restore = false,
                None => {}
            }
        }
        if let Some(p) = self.pending_restore.as_ref().filter(|p| p.chosen.is_none()) {
            let (current, backup) = (
                p.current.display().to_string(),
                p.backup.display().to_string(),
            );
            let different = !mimi_core::config::same_directory(&p.current, &p.backup);
            let backup_has_vault = p.backup.join("vault.enc").exists();
            let labels: &[&str] = if different {
                &["Keep current folder", "Use the backup's folder", "Cancel"]
            } else {
                &["Restore", "Cancel"]
            };
            let d = Dialog {
                default: None,
                cancel: Some(labels.len() - 1),
                danger: Some(0),
                ..Dialog::new(
                    "restore_where",
                    dialog::Kind::Warning,
                    "Restore from backup",
                    labels,
                )
            };
            let answer = d.show_wide(ctx, 560.0, |ui| {
                if different {
                    paragraph(ui, "This backup was made with a different data folder.");
                    ui.add_space(6.0);
                    note(ui, "Current data folder:");
                    ui.label(RichText::new(&current).monospace());
                    note(ui, "Data folder in the backup:");
                    ui.label(RichText::new(&backup).monospace());
                    ui.add_space(6.0);
                    paragraph(ui, "The vault in the folder you choose is replaced by the one in the backup. Choose the backup's folder only if you recognize it.");
                    if backup_has_vault {
                        ui.add_space(4.0);
                        paragraph(ui, "The backup's folder already holds a vault, which would be replaced.");
                    }
                } else {
                    note(ui, "This vault will be replaced:");
                    ui.label(RichText::new(&current).monospace());
                    ui.add_space(6.0);
                    paragraph(ui, "Everything saved since the backup was made is lost, and this cannot be undone. Next you will be asked for your master password.");
                }
            });
            let choice = match (different, answer) {
                (_, None) => None,
                (true, Some(0)) => Some(Some(false)),
                (true, Some(1)) => Some(Some(true)),
                (false, Some(0)) => Some(Some(false)),
                _ => Some(None),
            };
            match choice {
                Some(Some(use_backup)) => {
                    if let Some(p) = &mut self.pending_restore {
                        p.chosen = Some(use_backup);
                    }
                    self.require_password(crate::reauth::Action::Restore);
                }
                Some(None) => self.pending_restore = None,
                None => {}
            }
        }
    }

    pub(crate) fn finish_restore(&mut self, use_backup_dir: bool) {
        let Some(PendingRestore {
            vault,
            config,
            current,
            backup,
            ..
        }) = self.pending_restore.take()
        else {
            return;
        };
        let dir = if use_backup_dir { backup } else { current };
        self.write_restored(dir, &vault, config);
    }

    /// The "type the words to delete everything" question.
    pub(crate) fn delete_all_dialog(&mut self, ctx: &Context) {
        let Some(typed) = self.delete_all.as_mut() else {
            return;
        };
        let matches = typed.trim() == CONFIRM_PHRASE;
        let mut d = Dialog::new(
            "delete_all",
            dialog::Kind::Warning,
            "Delete all data",
            &["Cancel", "Delete everything"],
        );
        d.default = None;
        d.danger = Some(1);
        d.disabled = if matches { &[] } else { &[1] };
        let answer = d.show(ctx, |ui| {
            paragraph(ui, "This will permanently delete your master password and all notes, logins, and API keys. This cannot be undone.");
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Type \"{CONFIRM_PHRASE}\" to confirm")));
            ui.add(egui::TextEdit::singleline(typed).hint_text(CONFIRM_PHRASE).desired_width(f32::INFINITY));
        });
        match answer {
            Some(1) => self.delete_everything(),
            Some(_) => self.delete_all = None,
            None => {}
        }
    }

    fn delete_everything(&mut self) {
        self.delete_all = None;
        let path = self.folder.vault_path(&self.config);
        // The vault is handed back locked; its file, the copy of an old format and any half-written
        // file are overwritten and removed.
        let mut vault = mimi_core::vault::Vault::new(&path);
        if let Err(e) = vault.erase() {
            self.reopen_vault();
            self.unlock.error = format!("Could not delete the vault file: {e}");
            return;
        }
        self.reopen_vault();
        self.has_vault = false;
    }
}

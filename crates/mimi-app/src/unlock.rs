//! The unlock screen, which also makes the vault when there is none.

use std::time::{Duration, Instant};

use egui::{RichText, Ui};
use egui_phosphor::regular as icon;
use mimi_core::password;

use crate::app::MimiApp;
use crate::dialog::Message;
use crate::widgets::{
    error_text, icon_button, note, password_field, primary_button, strength_text,
};

impl MimiApp {
    pub(crate) fn unlock_screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let creating = !self.has_vault;
        let busy = self.job.is_some();
        // The card, margins included, in the middle of the window.
        let card_width = 360.0_f32.min(ui.available_width() - 32.0).max(200.0);
        let pad = ((ui.available_width() - card_width) / 2.0).max(0.0);
        let top = ((ui.available_height() - 360.0) / 3.0).max(12.0);
        ui.add_space(top);
        ui.horizontal_top(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(card_width);
                crate::widgets::card(ui, |ui| {
                let width = ui.available_width();
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(if creating { "Create your master password" } else { "Unlock" }).size(24.0).strong());
                    ui.add_space(2.0);
                    note(
                        ui,
                        if creating {
                            "Choose a strong password. You'll use it to unlock Mimi and protect your notes, logins, and API keys."
                        } else {
                            "Enter your master password to open Mimi."
                        },
                    );
                });
                ui.add_space(10.0);

                let response = password_field(ui, &mut self.unlock.password, &mut self.unlock.show, "Master password", width);
                if std::mem::take(&mut self.unlock.focus) {
                    response.request_focus();
                }
                // A pasted password is allowed, but the person is told what is better.
                if response.has_focus() && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
                    self.unlock.paste_until = Some(Instant::now() + Duration::from_secs(5));
                    ctx.request_repaint_after(Duration::from_secs(5));
                }
                let enter = response.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));

                if creating {
                    ui.horizontal(|ui| {
                        if ui.button("Generate a strong password").clicked() {
                            self.unlock.password = password::generate(20, password::Charset::default());
                            self.unlock.show = true;
                        }
                        if icon_button(ui, icon::QUESTION, "Password rules", true).clicked() {
                            self.message = Some(Message::info("Master password rules", password::rules()));
                        }
                    });
                }
                if creating && self.unlock.show && !self.unlock.password.is_empty() {
                    note(ui, "A generated password must be written down somewhere safe: it cannot be recovered.");
                }
                error_text(ui, &self.unlock.error);
                if creating && !self.unlock.password.is_empty() {
                    strength_text(ui, &password::strength(&self.unlock.password));
                }
                if self.unlock.paste_until.is_some_and(|t| t > Instant::now()) {
                    note(ui, "For better security, prefer typing your password instead of pasting.");
                } else {
                    self.unlock.paste_until = None;
                }
                ui.add_space(6.0);
                let label = if busy { "Working…" } else if creating { "Create password" } else { "Unlock" };
                let clicked = ui.vertical_centered_justified(|ui| primary_button(ui, label, !busy).clicked()).inner;
                if clicked || (enter && !busy) {
                    self.submit_unlock(&ctx);
                }
                if busy {
                    ui.vertical_centered(|ui| ui.spinner());
                }
                ui.add_space(4.0);
                ui.vertical_centered(|ui| {
                    note(
                        ui,
                        if creating {
                            "Your data is encrypted on this device. If you forget this password, it cannot be recovered."
                        } else {
                            "Enter your password by typing. Avoid pasting from clipboard or using shared computers."
                        },
                    );
                });
            });
        });
        });
    }
}

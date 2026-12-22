//! The Health tab: the password health report (reused, weak, old and expiring), from what is
//! already in memory. Nothing is sent anywhere and no password is shown.

use egui::{RichText, Ui};
use mimi_core::health::{self, Item, OLD_DAYS};
use mimi_core::query;

use crate::app::MimiApp;
use crate::style::palette;
use crate::widgets::{card, note, section_title};

/// The widest a card of the tab is.
const CARD_WIDTH: f32 = 640.0;

/// A heading with its count, and the words that say what it means.
fn heading(ui: &mut Ui, title: &str, count: usize, what: &str) {
    ui.horizontal(|ui| {
        section_title(ui, title);
        let color = if count == 0 {
            palette(ui.ctx()).muted
        } else {
            palette(ui.ctx()).error
        };
        ui.label(
            RichText::new(count.to_string())
                .size(16.0)
                .strong()
                .color(color),
        );
    });
    note(ui, what);
    ui.add_space(4.0);
}

/// A name that opens its item.
fn link(ui: &mut Ui, item: &Item, open: &mut Option<String>) {
    let name = if item.name.trim().is_empty() {
        "—"
    } else {
        &item.name
    };
    if ui.link(name).on_hover_text("Open to change it").clicked() {
        *open = Some(item.id.clone());
    }
}

impl MimiApp {
    pub(crate) fn health_tab(&mut self, ui: &mut Ui) {
        let report = health::report(self.secrets());
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width().min(CARD_WIDTH);
                let pad = (ui.available_width() - width) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        card(ui, |ui| {
                            section_title(ui, "Password health");
                            if report.is_clean() {
                                note(
                                    ui,
                                    &format!(
                                        "Nothing to fix among {} logins with a password.",
                                        report.checked
                                    ),
                                );
                            } else {
                                note(
                                    ui,
                                    &format!(
                                        "Checked {} logins with a password, and your API keys. \
                                         This is worked out on this computer, from what is open \
                                         now. No password is shown or sent anywhere.",
                                        report.checked
                                    ),
                                );
                            }
                        });
                        ui.add_space(8.0);
                        card(ui, |ui| {
                            heading(
                                ui,
                                "Reused passwords",
                                report.reused_count(),
                                "Logins that share a password: if one site leaks it, the others \
                                 are open too.",
                            );
                            for (n, group) in report.reused.iter().enumerate() {
                                ui.label(
                                    RichText::new(format!("Shared by {}", group.len())).strong(),
                                );
                                for item in group {
                                    link(ui, item, &mut open);
                                }
                                if n + 1 < report.reused.len() {
                                    ui.add_space(6.0);
                                }
                            }
                        });
                        ui.add_space(8.0);
                        card(ui, |ui| {
                            heading(
                                ui,
                                "Weak passwords",
                                report.weak.len(),
                                "Short, or a common word. Use the generator to make a better one.",
                            );
                            for item in &report.weak {
                                link(ui, item, &mut open);
                            }
                        });
                        ui.add_space(8.0);
                        card(ui, |ui| {
                            heading(
                                ui,
                                "Old passwords",
                                report.old.len(),
                                &format!(
                                    "Logins not saved for {OLD_DAYS} days or more (any edit \
                                     counts as a change)."
                                ),
                            );
                            for (item, days) in &report.old {
                                ui.horizontal(|ui| {
                                    link(ui, item, &mut open);
                                    note(ui, &format!("{days} days"));
                                });
                            }
                        });
                        ui.add_space(8.0);
                        card(ui, |ui| {
                            heading(
                                ui,
                                "API keys expiring",
                                report.expiring.len(),
                                &format!(
                                    "Expired, or ending within {} days.",
                                    query::EXPIRING_SOON_DAYS
                                ),
                            );
                            let error = palette(ui.ctx()).error;
                            for e in &report.expiring {
                                ui.horizontal(|ui| {
                                    link(ui, &e.item, &mut open);
                                    let date = query::medium_date(e.date);
                                    if e.expired {
                                        ui.label(
                                            RichText::new(format!("expired {date}")).color(error),
                                        );
                                    } else {
                                        note(ui, &format!("expires {date}"));
                                    }
                                });
                            }
                        });
                    });
                });
            });
        if let Some(id) = open {
            self.open_edit(&id);
        }
    }
}

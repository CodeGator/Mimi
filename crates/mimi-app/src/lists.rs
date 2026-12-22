//! The unlocked window: the tabs, and the lists of notes, logins and API keys.

use egui::{Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui};
use egui_phosphor::regular as icon;
use mimi_core::query::{self, Expiry, PAGE_SIZES, Sort};
use mimi_core::secret::{Kind, Secret, keys};

use crate::app::{ExportFlow, MimiApp, Tab};
use crate::style::palette;
use crate::widgets::{icon_button, note, site_address};

/// Amber, for a key about to expire.
const SOON: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);

/// What a press in a list asks for, done once the list is drawn.
enum Act {
    New,
    Import,
    Export,
    Print,
    DeleteSelected,
    Edit(String),
    Delete(String, String),
    Copy(String, String),
    Open(String),
}

/// The words for the things in a tab.
struct Words {
    new: &'static str,
    import: &'static str,
    search: &'static str,
    none: &'static str,
    one: &'static str,
    many: &'static str,
}

fn words(tab: Tab) -> Words {
    match tab {
        Tab::Notes => Words {
            new: "New note",
            import: "Import notes",
            search: "Search notes...",
            none: "No notes yet.",
            one: "note",
            many: "notes",
        },
        Tab::ApiKeys => Words {
            new: "New API key",
            import: "Import API keys",
            search: "Search API keys...",
            none: "No API keys yet.",
            one: "API key",
            many: "API keys",
        },
        _ => Words {
            new: "New login",
            import: "Import logins",
            search: "Search logins...",
            none: "No logins yet.",
            one: "login",
            many: "logins",
        },
    }
}

impl MimiApp {
    /// The tabs and what is under the chosen one.
    pub(crate) fn vault_screen(&mut self, ui: &mut Ui) {
        if self.vault.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.spinner();
            });
            return;
        }
        if !self.error.is_empty() {
            let pal = palette(ui.ctx());
            let mut dismissed = false;
            Frame::new()
                .stroke(Stroke::new(1.0, pal.error))
                .corner_radius(8.0)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.error).color(pal.error));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            dismissed = ui.small_button(icon::X).on_hover_text("Dismiss").clicked();
                        });
                    });
                });
            if dismissed {
                self.error.clear();
            }
        }
        let tabs = ui.horizontal(|ui| {
            for tab in Tab::ALL {
                let chosen = self.tab == tab;
                let text = RichText::new(tab.label()).size(15.5);
                let text = if chosen {
                    text.strong().color(Color32::WHITE)
                } else {
                    text
                };
                let button =
                    ui.add(egui::Button::selectable(chosen, text).min_size(egui::vec2(88.0, 32.0)));
                if tab == Tab::Options {
                    crate::tour::mark(ui.ctx(), crate::tour::Spot::Options, button.rect);
                }
                if button.clicked() {
                    self.tab = tab;
                }
            }
        });
        crate::tour::mark(ui.ctx(), crate::tour::Spot::Tabs, tabs.response.rect);
        ui.add_space(4.0);
        match self.tab {
            Tab::Health => self.health_tab(ui),
            Tab::Options => self.options_tab(ui),
            tab => self.list_panel(ui, tab),
        }
    }

    fn list_panel(&mut self, ui: &mut Ui, tab: Tab) {
        let ctx = ui.ctx().clone();
        let pal = palette(&ctx);
        let Some(kind) = tab.kind() else { return };
        let w = words(tab);
        let mut acts: Vec<Act> = Vec::new();
        let secrets: &[Secret] = self
            .vault
            .as_ref()
            .and_then(|v| v.secrets().ok())
            .unwrap_or(&[]);
        let state = &mut self.lists[tab.index()];
        let has_items = secrets.iter().any(|s| s.kind == kind);
        let selected = state.checked.len();

        // First row: what can be done.
        let actions = ui.horizontal(|ui| {
            if icon_button(ui, icon::PLUS, w.new, true).clicked() {
                acts.push(Act::New);
            }
            if icon_button(ui, icon::DOWNLOAD_SIMPLE, w.import, true).clicked() {
                acts.push(Act::Import);
            }
            if has_items {
                if icon_button(ui, icon::UPLOAD_SIMPLE, "Export selected", selected > 0).clicked() {
                    acts.push(Act::Export);
                }
                if icon_button(ui, icon::PRINTER, "Print selected", selected > 0).clicked() {
                    acts.push(Act::Print);
                }
                let fill = pal.error.gamma_multiply(0.8);
                let button =
                    egui::Button::new(RichText::new(icon::TRASH).size(18.0).color(Color32::WHITE))
                        .fill(fill)
                        .min_size(egui::vec2(34.0, 30.0));
                if ui
                    .add_enabled(selected > 0, button)
                    .on_hover_text("Delete selected")
                    .clicked()
                {
                    acts.push(Act::DeleteSelected);
                }
            }
        });
        crate::tour::mark(&ctx, crate::tour::Spot::Actions, actions.response.rect);

        // Second row: search, order, count, select.
        let mut reset_page = false;
        let search_row = ui.horizontal(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .hint_text(w.search)
                    .desired_width(220.0)
                    .margin(Margin::symmetric(8, 6)),
            );
            reset_page |= search.changed();
            ui.label("Sort");
            egui::ComboBox::from_id_salt(("sort", tab.index()))
                .selected_text(state.sort.label())
                .show_ui(ui, |ui| {
                    for s in Sort::ALL {
                        if ui.selectable_value(&mut state.sort, s, s.label()).clicked() {
                            reset_page = true;
                        }
                    }
                });
        });
        crate::tour::mark(&ctx, crate::tour::Spot::Search, search_row.response.rect);
        if reset_page {
            state.page = 1;
        }
        let all = query::list(secrets, &kind, &state.query, state.sort);
        let total = all.len();
        ui.horizontal(|ui| {
            note(
                ui,
                &format!("{total} {}", if total == 1 { w.one } else { w.many }),
            );
            if has_items {
                if icon_button(ui, icon::CHECK_SQUARE, "Select all", true).clicked() {
                    state.checked.extend(all.iter().map(|s| s.id.clone()));
                }
                if icon_button(ui, icon::SQUARE, "Unselect all", true).clicked() {
                    state.checked.clear();
                }
                if selected > 0 {
                    note(ui, &format!("{selected} selected"));
                }
            }
        });
        // What was ticked and is no longer there, is no longer ticked.
        state
            .checked
            .retain(|id| secrets.iter().any(|s| &s.id == id));

        let (items, page, pages) = query::page(&all, state.page, state.page_size);
        state.page = page;
        let pagination = total > state.page_size;
        let footer = if pagination { 44.0 } else { 0.0 };
        let list = egui::ScrollArea::vertical()
            .id_salt(("list", tab.index()))
            .auto_shrink([false, false])
            .max_height((ui.available_height() - footer).max(60.0))
            .show(ui, |ui| {
                if total == 0 {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| note(ui, w.none));
                }
                for secret in items {
                    row(ui, secret, state, self.copied.as_ref(), &mut acts);
                }
            });
        crate::tour::mark(&ctx, crate::tour::Spot::List, list.inner_rect);

        if pagination {
            ui.horizontal(|ui| {
                ui.label("Page size");
                egui::ComboBox::from_id_salt(("page_size", tab.index()))
                    .selected_text(state.page_size.to_string())
                    .show_ui(ui, |ui| {
                        for size in PAGE_SIZES {
                            if ui
                                .selectable_value(&mut state.page_size, size, size.to_string())
                                .clicked()
                            {
                                state.page = 1;
                            }
                        }
                    });
                note(ui, &format!("Page {page} of {pages}"));
                if ui
                    .add_enabled(page > 1, egui::Button::new("Previous"))
                    .clicked()
                {
                    state.page = page - 1;
                }
                if ui
                    .add_enabled(page < pages, egui::Button::new("Next"))
                    .clicked()
                {
                    state.page = page + 1;
                }
            });
        }

        let ids: Vec<String> = state.checked.iter().cloned().collect();
        for act in acts {
            self.act(&ctx, tab, &kind, &ids, act);
        }
    }

    /// Does what a press in a list asked for.
    fn act(&mut self, ctx: &egui::Context, tab: Tab, kind: &Kind, ids: &[String], act: Act) {
        match act {
            Act::New => self.open_new(kind.clone()),
            Act::Import => self.start_import(kind),
            Act::Export if !ids.is_empty() => {
                self.require_password(crate::reauth::Action::Export {
                    kind: kind.clone(),
                    ids: ids.to_vec(),
                })
            }
            Act::Print if !ids.is_empty() => self.require_password(crate::reauth::Action::Print {
                kind: kind.clone(),
                ids: ids.to_vec(),
            }),
            Act::Export | Act::Print => {}
            Act::DeleteSelected => {
                self.delete = Some(crate::app::DeleteTarget::Many {
                    kind: kind.clone(),
                    ids: ids.to_vec(),
                });
            }
            Act::Edit(id) => self.open_edit(&id),
            Act::Delete(id, name) => self.delete = Some(crate::app::DeleteTarget::One { id, name }),
            Act::Open(address) => self.open_site(ctx, address),
            Act::Copy(id, text) => {
                self.copy_to_clipboard(ctx, text);
                self.copied = Some((id, std::time::Instant::now()));
                ctx.request_repaint_after(std::time::Duration::from_millis(1600));
            }
        }
        let _ = tab;
    }

    pub(crate) fn start_export(&mut self, kind: &Kind, ids: Vec<String>) {
        let Some(kind) = export_kind(kind) else {
            return;
        };
        if !ids.is_empty() {
            self.export = Some(ExportFlow {
                kind,
                ids,
                password: None,
            });
        }
    }
}

/// The export kind of a secret kind.
pub(crate) fn export_kind(kind: &Kind) -> Option<mimi_core::exchange::ExportKind> {
    use mimi_core::exchange::ExportKind;
    match kind {
        Kind::Login => Some(ExportKind::Logins),
        Kind::Note => Some(ExportKind::Notes),
        Kind::ApiKey => Some(ExportKind::ApiKeys),
        Kind::Other(_) => None,
    }
}

/// One row of a list.
fn row(
    ui: &mut Ui,
    secret: &Secret,
    state: &mut crate::app::ListState,
    copied: Option<&(String, std::time::Instant)>,
    acts: &mut Vec<Act>,
) {
    let pal = palette(ui.ctx());
    let expiry = query::expiry(secret);
    let stroke = match expiry {
        Expiry::Expired(_) => pal.error,
        Expiry::Soon(_) => SOON,
        _ => pal.border,
    };
    let mut over_a_control = false;
    let rect = Frame::new()
        .fill(pal.elevated)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut ticked = state.checked.contains(&secret.id);
                let tick = ui.checkbox(&mut ticked, "");
                over_a_control |= tick.hovered();
                if tick.changed() {
                    if ticked {
                        state.checked.insert(secret.id.clone());
                    } else {
                        state.checked.remove(&secret.id);
                    }
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(&secret.name).size(15.5).strong());
                    ui.horizontal(|ui| {
                        let sub = match secret.kind {
                            Kind::Login if !secret.text(keys::USERNAME).is_empty() => {
                                secret.text(keys::USERNAME).to_owned()
                            }
                            Kind::Login => "login".to_owned(),
                            Kind::ApiKey => "API key".to_owned(),
                            Kind::Note => "note".to_owned(),
                            Kind::Other(ref t) => t.clone(),
                        };
                        note(ui, &sub);
                        match expiry {
                            Expiry::Expired(d) => {
                                ui.label(
                                    RichText::new(format!("Expired · {}", query::medium_date(d)))
                                        .size(13.5)
                                        .color(pal.error),
                                );
                            }
                            Expiry::Soon(d) => {
                                ui.label(
                                    RichText::new(format!("Expires {}", query::medium_date(d)))
                                        .size(13.5)
                                        .color(SOON),
                                );
                            }
                            Expiry::Later(d) => {
                                note(ui, &format!("Expires {}", query::medium_date(d)))
                            }
                            Expiry::Unreadable => {
                                note(ui, &format!("Expires {}", secret.text(keys::EXPIRES_ON)))
                            }
                            Expiry::None => {}
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let delete = icon_button(ui, icon::TRASH, "Delete", true);
                    let edit = icon_button(ui, icon::PENCIL_SIMPLE, "Edit", true);
                    over_a_control |= delete.hovered() || edit.hovered();
                    if delete.clicked() {
                        acts.push(Act::Delete(secret.id.clone(), secret.name.clone()));
                    }
                    if edit.clicked() {
                        acts.push(Act::Edit(secret.id.clone()));
                    }
                    let (text, label) = match secret.kind {
                        Kind::Login => (secret.text(keys::PASSWORD), "Copy password"),
                        Kind::ApiKey => (secret.text(keys::KEY), "Copy API key"),
                        _ => ("", ""),
                    };
                    if secret.kind == Kind::Login
                        && let Some(address) = site_address(secret.text(keys::URL))
                    {
                        let open =
                            icon_button(ui, icon::ARROW_SQUARE_OUT, "Open the website", true);
                        over_a_control |= open.hovered();
                        if open.clicked() {
                            acts.push(Act::Open(address));
                        }
                    }
                    if !label.is_empty() {
                        let just_copied = copied.is_some_and(|(id, _)| id == &secret.id);
                        let (glyph, tip) = if just_copied {
                            (icon::CHECK, "Copied!")
                        } else {
                            (icon::COPY, label)
                        };
                        let copy = icon_button(ui, glyph, tip, true);
                        over_a_control |= copy.hovered();
                        if copy.clicked() {
                            acts.push(Act::Copy(secret.id.clone(), text.to_owned()));
                        }
                    }
                });
            });
        })
        .response
        .rect;
    // A press anywhere else on the row opens it.
    if !over_a_control && ui.rect_contains_pointer(rect) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if ui.input(|i| i.pointer.primary_clicked()) {
            acts.push(Act::Edit(secret.id.clone()));
        }
    }
}

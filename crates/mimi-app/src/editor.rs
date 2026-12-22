//! Making and changing a secret, the password generator, and deleting.

use egui::{Context, Key, Margin, RichText};
use mimi_core::password::{self, Charset, MAX_GENERATED, MIN_GENERATED};
use mimi_core::query;
use mimi_core::secret::{Fields, Kind};
use zeroize::Zeroize;

use crate::app::{DeleteTarget, MimiApp};
use crate::dialog::{self, Dialog, paragraph};
use crate::widgets::{password_field, site_address};

/// The password generator's settings and what it made.
pub(crate) struct Generator {
    length: usize,
    set: Charset,
    preview: String,
}

impl Generator {
    pub(crate) fn new() -> Self {
        let mut g = Generator {
            length: 16,
            set: Charset::default(),
            preview: String::new(),
        };
        g.regenerate();
        g
    }

    fn regenerate(&mut self) {
        self.preview = password::generate(self.length, self.set);
    }
}

/// A secret being made or changed.
pub(crate) struct Editor {
    /// The secret being changed, or `None` for a new one.
    pub id: Option<String>,
    pub kind: Kind,
    pub name: String,
    pub fields: Fields,
    pub show_password: bool,
    pub error: String,
    pub generator: Option<Generator>,
}

impl Editor {
    /// Overwrites what was typed.
    fn wipe(&mut self) {
        let f = &mut self.fields;
        for text in [
            &mut self.name,
            &mut f.url,
            &mut f.username,
            &mut f.password,
            &mut f.comments,
            &mut f.note,
            &mut f.key,
        ] {
            text.zeroize();
        }
        if let Some(g) = &mut self.generator {
            g.preview.zeroize();
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl MimiApp {
    pub(crate) fn open_new(&mut self, kind: Kind) {
        self.editor = Some(Editor {
            id: None,
            kind,
            name: String::new(),
            fields: Fields::default(),
            show_password: false,
            error: String::new(),
            generator: None,
        });
    }

    pub(crate) fn open_edit(&mut self, id: &str) {
        let Some(secret) = self.secrets().iter().find(|s| s.id == id) else {
            return;
        };
        self.editor = Some(Editor {
            id: Some(secret.id.clone()),
            kind: secret.kind.clone(),
            name: secret.name.clone(),
            fields: secret.fields(),
            show_password: false,
            error: String::new(),
            generator: None,
        });
    }

    /// The form for a secret.
    pub(crate) fn editor_dialog(&mut self, ctx: &Context) {
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        let generating = ed.generator.is_some();
        let title = match (&ed.id, &ed.kind) {
            (Some(_), _) => "Edit secret",
            (None, Kind::Note) => "New note",
            (None, Kind::ApiKey) => "New API key",
            (None, _) => "New login",
        };
        let kind = ed.kind.clone();
        let mut enter_in_field = false;
        let mut to_copy: Option<String> = None;
        let mut to_open: Option<String> = None;
        let answer = {
            // While the generator is open on top, this form leaves Enter and Escape to it.
            let mut d = Dialog::new("editor", dialog::Kind::Plain, title, &["Cancel", "Save"]);
            d.default = None;
            d.cancel = if generating { None } else { Some(0) };
            d.show_wide(ctx, 460.0, |ui| {
                let label = |ui: &mut egui::Ui, text: &str| {
                    ui.label(
                        RichText::new(text)
                            .size(13.5)
                            .color(ui.visuals().weak_text_color()),
                    );
                };
                let edit = |ui: &mut egui::Ui, text: &mut String, hint: &str| {
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(8, 6)),
                    )
                };
                label(
                    ui,
                    if kind == Kind::ApiKey {
                        "Title"
                    } else {
                        "Name"
                    },
                );
                let hint = match kind {
                    Kind::ApiKey => "e.g. OpenAI production",
                    Kind::Note => "e.g. Meeting notes",
                    _ => "e.g. Gmail",
                };
                let name = edit(ui, &mut ed.name, hint);
                if ed.id.is_none()
                    && !generating
                    && ed.name.is_empty()
                    && !name.has_focus()
                    && ed.error.is_empty()
                {
                    name.request_focus();
                }
                enter_in_field |= name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if kind == Kind::Login {
                    label(ui, "URL / Website");
                    let r = edit(ui, &mut ed.fields.url, "https://example.com");
                    enter_in_field |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if let Some(address) = site_address(&ed.fields.url)
                        && ui.button("Open the website").clicked()
                    {
                        to_open = Some(address);
                    }
                    label(ui, "Username / Email");
                    let r = edit(ui, &mut ed.fields.username, "Optional");
                    enter_in_field |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
                if matches!(kind, Kind::Login | Kind::ApiKey) {
                    label(
                        ui,
                        if kind == Kind::ApiKey {
                            "API key"
                        } else {
                            "Password"
                        },
                    );
                    let (text, hint) = if kind == Kind::ApiKey {
                        (&mut ed.fields.key, "Paste or type the key")
                    } else {
                        (&mut ed.fields.password, "Optional")
                    };
                    let value = text.clone();
                    let r = password_field(
                        ui,
                        text,
                        &mut ed.show_password,
                        hint,
                        ui.available_width() - 40.0,
                    );
                    enter_in_field |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let copy_tip = if kind == Kind::ApiKey {
                            "Copy API key"
                        } else {
                            "Copy password"
                        };
                        if ui.button(copy_tip).clicked() && !value.is_empty() {
                            to_copy = Some(value);
                        }
                        if kind == Kind::Login && ui.button("Generate").clicked() {
                            ed.generator = Some(Generator::new());
                        }
                    });
                }
                if kind == Kind::ApiKey {
                    label(ui, "Expiration date");
                    let r = edit(ui, &mut ed.fields.expires_on, "YYYY-MM-DD (optional)");
                    enter_in_field |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let expires = ed.fields.expires_on.trim();
                    if !expires.is_empty() && query::parse_date(expires).is_none() {
                        crate::widgets::error_text(
                            ui,
                            "Write the date as YYYY-MM-DD, for example 2027-03-31.",
                        );
                    } else {
                        crate::widgets::note(
                            ui,
                            "Optional. Leave blank if the key does not expire.",
                        );
                    }
                }
                if matches!(kind, Kind::Login | Kind::ApiKey) {
                    label(ui, "Comments");
                    let hint = if kind == Kind::ApiKey {
                        "Optional context (service, rotation, etc.)"
                    } else {
                        "Optional notes about this login"
                    };
                    ui.add(
                        egui::TextEdit::multiline(&mut ed.fields.comments)
                            .hint_text(hint)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                }
                if kind == Kind::Note {
                    label(ui, "Note");
                    ui.add(
                        egui::TextEdit::multiline(&mut ed.fields.note)
                            .hint_text("Secure note content")
                            .desired_rows(8)
                            .desired_width(f32::INFINITY),
                    );
                }
                crate::widgets::error_text(ui, &ed.error);
            })
        };
        if let Some(text) = to_copy {
            self.copy_to_clipboard(ctx, text);
        }
        if let Some(address) = to_open {
            self.open_site(ctx, address);
        }
        let save = answer == Some(1) || (enter_in_field && !generating);
        if answer == Some(0) {
            ed.wipe();
            return;
        }
        if save {
            if ed.name.trim().is_empty() {
                "Enter a name.".clone_into(&mut ed.error);
            } else if kind == Kind::ApiKey
                && !ed.fields.expires_on.trim().is_empty()
                && query::parse_date(&ed.fields.expires_on).is_none()
            {
                "Write the date as YYYY-MM-DD, for example 2027-03-31.".clone_into(&mut ed.error);
            } else if self.save_secret(&ed) {
                ed.wipe();
                return;
            }
        }
        self.generator_dialog(ctx, &mut ed);
        self.editor = Some(ed);
    }

    /// Saves what the form holds. False if it could not be saved (the reason is shown).
    fn save_secret(&mut self, ed: &Editor) -> bool {
        let f = &ed.fields;
        let mut fields = Fields {
            url: f.url.trim().to_owned(),
            username: f.username.trim().to_owned(),
            password: f.password.clone(),
            comments: f.comments.trim().to_owned(),
            note: f.note.trim().to_owned(),
            key: f.key.clone(),
            expires_on: f.expires_on.trim().to_owned(),
        };
        let name = ed.name.trim();
        let Some(vault) = self.vault.as_mut() else {
            return false;
        };
        let result = match &ed.id {
            Some(id) => vault.update_secret(id, name, &fields).map(|_| ()),
            None => vault
                .create_secret(ed.kind.clone(), name, &fields)
                .map(|_| ()),
        };
        // The copy made for the vault is not the editor's to keep.
        fields.zeroize();
        match result {
            Ok(()) => true,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    fn generator_dialog(&mut self, ctx: &Context, ed: &mut Editor) {
        let Some(g) = ed.generator.as_mut() else {
            return;
        };
        let mut changed = false;
        let answer = Dialog::new(
            "generator",
            dialog::Kind::Plain,
            "Generate password",
            &["Cancel", "OK"],
        )
        .show(ctx, |ui| {
            ui.label("Preview");
            ui.add(
                egui::TextEdit::singleline(&mut g.preview)
                    .desired_width(f32::INFINITY)
                    .interactive(false)
                    .font(egui::TextStyle::Monospace),
            );
            ui.add_space(6.0);
            changed |= ui
                .add(egui::Slider::new(&mut g.length, MIN_GENERATED..=MAX_GENERATED).text("Length"))
                .changed();
            ui.add_space(4.0);
            changed |= ui
                .checkbox(&mut g.set.upper, "Upper case letters")
                .changed();
            changed |= ui
                .checkbox(&mut g.set.lower, "Lower case letters")
                .changed();
            changed |= ui.checkbox(&mut g.set.numbers, "Numbers").changed();
            changed |= ui.checkbox(&mut g.set.symbols, "Symbols").changed();
            if ui.button("Generate another").clicked() {
                changed = true;
            }
            // At least one kind of character stays chosen.
            if !(g.set.upper || g.set.lower || g.set.numbers || g.set.symbols) {
                g.set.upper = true;
                changed = true;
            }
        });
        if changed {
            g.regenerate();
        }
        match answer {
            Some(1) => {
                if !g.preview.is_empty() {
                    ed.fields.password.zeroize();
                    ed.fields.password = std::mem::take(&mut g.preview);
                    ed.show_password = true;
                }
                ed.generator = None;
            }
            Some(_) => {
                g.preview.zeroize();
                ed.generator = None;
            }
            None => {}
        }
    }

    /// Asks before deleting.
    pub(crate) fn delete_dialog(&mut self, ctx: &Context) {
        let Some(target) = &self.delete else { return };
        let (title, text) = match target {
            DeleteTarget::One { name, .. } => (
                "Delete secret".to_owned(),
                format!("Are you sure you want to delete \"{name}\"? This cannot be undone."),
            ),
            DeleteTarget::Many { kind, ids } => {
                let (title, noun) = match kind {
                    Kind::Note => ("Delete selected notes", "note"),
                    Kind::ApiKey => ("Delete selected API keys", "API key"),
                    _ => ("Delete selected logins", "login"),
                };
                let n = ids.len();
                (
                    title.to_owned(),
                    format!(
                        "Delete {n} selected {noun}{}? This cannot be undone.",
                        if n == 1 { "" } else { "s" }
                    ),
                )
            }
        };
        let mut d = Dialog::new(
            "delete",
            dialog::Kind::Warning,
            &title,
            &["Cancel", "Delete"],
        );
        d.default = None;
        d.danger = Some(1);
        match d.show(ctx, |ui| paragraph(ui, &text)) {
            Some(1) => self.do_delete(),
            Some(_) => self.delete = None,
            None => {}
        }
    }

    fn do_delete(&mut self) {
        let Some(target) = self.delete.take() else {
            return;
        };
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let result = match &target {
            DeleteTarget::One { id, .. } => vault.delete_secret(id),
            DeleteTarget::Many { ids, .. } => vault.delete_secrets(ids),
        };
        match (result, target) {
            (Ok(()), DeleteTarget::One { id, .. }) => self.lists.iter_mut().for_each(|l| {
                l.checked.remove(&id);
            }),
            (Ok(()), DeleteTarget::Many { kind, .. }) => {
                self.lists[crate::app::Tab::of(&kind).index()]
                    .checked
                    .clear();
            }
            (Err(e), _) => self.fail(e),
        }
    }
}

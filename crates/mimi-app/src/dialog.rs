//! Message boxes and questions, all drawn the same way: one fixed width, a colored icon and a
//! title, the message wrapped in readable type, and buttons on the right. Enter presses the
//! highlighted button and Escape cancels, as in any other program.

use egui::{
    Align, Align2, Color32, Context, FontId, Frame, Id, Key, Layout, Margin, RichText, Sense, Ui,
    Vec2,
};

/// Width of every dialog's content (points).
pub(crate) const WIDTH: f32 = 440.0;
const BUTTON: Vec2 = Vec2::new(96.0, 30.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Info,
    Warning,
    Plain,
}

impl Kind {
    fn color(self) -> Color32 {
        match self {
            Kind::Info | Kind::Plain => Color32::from_rgb(70, 140, 220),
            Kind::Warning => Color32::from_rgb(220, 150, 30),
        }
    }

    fn glyph(self) -> Option<&'static str> {
        match self {
            Kind::Info => Some("i"),
            Kind::Warning => Some("!"),
            Kind::Plain => None,
        }
    }
}

/// Something to tell the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub kind: Kind,
    pub title: String,
    pub text: String,
}

impl Message {
    pub(crate) fn info(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Info,
            title: title.into(),
            text: text.into(),
        }
    }

    pub(crate) fn warning(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Warning,
            title: title.into(),
            text: text.into(),
        }
    }
}

/// A modal dialog: build it, then [`show`](Dialog::show) it every frame until a button answers.
pub(crate) struct Dialog<'a> {
    pub id: &'a str,
    pub kind: Kind,
    pub title: &'a str,
    /// Button labels, left to right.
    pub buttons: &'a [&'a str],
    /// The highlighted button; Enter presses it. `None`: Enter does nothing (a form with fields
    /// of its own decides).
    pub default: Option<usize>,
    /// The button Escape presses, if any.
    pub cancel: Option<usize>,
    /// Buttons that cannot be pressed now.
    pub disabled: &'a [usize],
    /// A button drawn in the danger color.
    pub danger: Option<usize>,
}

impl<'a> Dialog<'a> {
    /// A dialog with the usual choices: the last button cancels, the first is the default.
    pub(crate) fn new(id: &'a str, kind: Kind, title: &'a str, buttons: &'a [&'a str]) -> Self {
        Self {
            id,
            kind,
            title,
            buttons,
            default: Some(0),
            cancel: buttons
                .len()
                .checked_sub(1)
                .filter(|_| buttons.len() > 1)
                .or(Some(0)),
            disabled: &[],
            danger: None,
        }
    }

    /// Draws the dialog with `body` between the title and the buttons. Returns the index of the
    /// button pressed this frame.
    pub(crate) fn show(&self, ctx: &Context, body: impl FnOnce(&mut Ui)) -> Option<usize> {
        self.show_wide(ctx, WIDTH, body)
    }

    /// [`show`](Self::show) for a dialog `width` points wide.
    pub(crate) fn show_wide(
        &self,
        ctx: &Context,
        width: f32,
        body: impl FnOnce(&mut Ui),
    ) -> Option<usize> {
        let pal = crate::style::palette(ctx);
        let mut answer = None;
        let frame = Frame::popup(&ctx.global_style()).inner_margin(Margin::same(22));
        egui::Modal::new(Id::unique(self.id))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    if let Some(glyph) = self.kind.glyph() {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), 17.0, self.kind.color());
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            glyph,
                            FontId::proportional(22.0),
                            Color32::WHITE,
                        );
                        ui.add_space(6.0);
                    }
                    ui.label(RichText::new(self.title).size(19.0).strong());
                });
                ui.add_space(12.0);
                body(ui);
                ui.add_space(18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (i, label) in self.buttons.iter().enumerate().rev() {
                        // White only on the colored buttons; the others take the theme's text.
                        let colored = self.danger == Some(i) || self.default == Some(i);
                        let mut text = RichText::new(*label).size(14.5);
                        if colored {
                            text = text.color(Color32::WHITE);
                        }
                        let mut button = egui::Button::new(if self.default == Some(i) {
                            text.strong()
                        } else {
                            text
                        });
                        if self.danger == Some(i) {
                            button = button.fill(pal.error.gamma_multiply(0.8));
                        } else if self.default == Some(i) {
                            button = button.fill(pal.accent);
                        }
                        let enabled = !self.disabled.contains(&i);
                        if ui.add_enabled(enabled, button.min_size(BUTTON)).clicked() {
                            answer = Some(i);
                        }
                    }
                });
            });
        if answer.is_none() {
            if let Some(d) = self.default
                && !self.disabled.contains(&d)
                && ctx.input(|i| i.key_pressed(Key::Enter))
            {
                answer = Some(d);
            } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
                answer = self.cancel;
            }
        }
        answer
    }
}

/// The body text of a dialog: readable size, wrapped to the dialog's width.
pub(crate) fn paragraph(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(14.5));
}

/// Shows `message` with an OK button. True once it is dismissed.
pub(crate) fn show_message(ctx: &Context, message: &Message) -> bool {
    Dialog::new("message", message.kind, &message.title, &["OK"])
        .show(ctx, |ui| paragraph(ui, &message.text))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        input
    }

    /// egui 0.36 wants the textures a frame made to be uploaded; a test draws nothing, so they
    /// are dropped.
    fn run(ctx: &Context, input: egui::RawInput, f: impl FnMut(&mut egui::Ui)) {
        let mut out = ctx.run_ui(input, f);
        out.textures_delta.clear();
    }

    fn frame(input: egui::RawInput, dialog: &Dialog) -> Option<usize> {
        let ctx = Context::default();
        let mut answer = None;
        run(&ctx, input, |ui| {
            answer = dialog.show(ui.ctx(), |ui| paragraph(ui, "Sure?"));
        });
        answer
    }

    #[test]
    fn enter_presses_the_default_and_escape_the_cancel_button() {
        let dialog = Dialog::new("t", Kind::Warning, "Title", &["Yes", "Cancel"]);
        assert_eq!(frame(egui::RawInput::default(), &dialog), None);
        assert_eq!(frame(key(Key::Enter), &dialog), Some(0));
        assert_eq!(frame(key(Key::Escape), &dialog), Some(1));
    }

    #[test]
    fn a_disabled_default_cannot_be_pressed_with_enter() {
        let dialog = Dialog {
            disabled: &[0],
            ..Dialog::new("t", Kind::Warning, "Title", &["Delete", "Cancel"])
        };
        assert_eq!(frame(key(Key::Enter), &dialog), None);
        assert_eq!(frame(key(Key::Escape), &dialog), Some(1));
    }

    #[test]
    fn a_message_closes_with_enter() {
        let ctx = Context::default();
        let mut dismissed = false;
        run(&ctx, key(Key::Enter), |ui| {
            dismissed = show_message(
                ui.ctx(),
                &Message::warning("Failed", "Something went wrong."),
            );
        });
        assert!(dismissed);
    }
}

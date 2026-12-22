//! Small pieces drawn in several places.

use egui::{Color32, Frame, Margin, Response, RichText, Ui};
use egui_phosphor::regular as icon;
use mimi_core::password::{Level, Strength};

use crate::style::palette;

/// A button with a picture, and words that appear when the pointer rests on it.
pub(crate) fn icon_button(ui: &mut Ui, glyph: &str, tip: &str, enabled: bool) -> Response {
    let button =
        egui::Button::new(RichText::new(glyph).size(18.0)).min_size(egui::vec2(34.0, 30.0));
    ui.add_enabled(enabled, button).on_hover_text(tip)
}

/// The main button of a form.
pub(crate) fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let fill = palette(ui.ctx()).accent;
    let button = egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(fill);
    ui.add_enabled(enabled, button)
}

/// A button that deletes: red.
pub(crate) fn danger_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let fill = palette(ui.ctx()).error.gamma_multiply(0.8);
    let button = egui::Button::new(RichText::new(text).color(Color32::WHITE)).fill(fill);
    ui.add_enabled(enabled, button)
}

/// A password box with an eye to show or hide what is typed. Returns the box's response.
pub(crate) fn password_field(
    ui: &mut Ui,
    text: &mut String,
    show: &mut bool,
    hint: &str,
    width: f32,
) -> Response {
    ui.horizontal(|ui| {
        let eye_width = 34.0 + ui.spacing().item_spacing.x;
        let edit = egui::TextEdit::singleline(text)
            .password(!*show)
            .hint_text(hint)
            .desired_width((width - eye_width).max(40.0))
            .margin(Margin::symmetric(8, 6));
        let response = ui.add(edit);
        let (glyph, tip) = if *show {
            (icon::EYE_SLASH, "Hide password")
        } else {
            (icon::EYE, "Show password")
        };
        if icon_button(ui, glyph, tip, true).clicked() {
            *show = !*show;
        }
        response
    })
    .inner
}

/// A card: a bordered, rounded block that sets one thing apart.
pub(crate) fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let pal = palette(ui.ctx());
    Frame::new()
        .fill(pal.elevated)
        .stroke(egui::Stroke::new(1.0, pal.border))
        .corner_radius(10.0)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A card for what cannot be undone: a red outline and a faint red tint.
pub(crate) fn danger_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let pal = palette(ui.ctx());
    Frame::new()
        .fill(pal.elevated.lerp_to_gamma(pal.error, 0.10))
        .stroke(egui::Stroke::new(1.5, pal.error))
        .corner_radius(10.0)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A heading inside a card.
pub(crate) fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0).strong());
}

/// Words in the muted color.
pub(crate) fn note(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(13.5)
            .color(ui.visuals().weak_text_color()),
    );
}

/// An error in the error color, if there is one.
pub(crate) fn error_text(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        let color = palette(ui.ctx()).error;
        ui.label(RichText::new(text).color(color));
    }
}

/// What was made of a password, in the color of its level.
pub(crate) fn strength_text(ui: &mut Ui, strength: &Strength) {
    let color = match strength.level {
        Level::Weak => Color32::from_rgb(0xf8, 0x71, 0x71),
        Level::Fair => Color32::from_rgb(0xfb, 0xbf, 0x24),
        Level::Strong => Color32::from_rgb(0x34, 0xd3, 0x99),
    };
    ui.label(
        RichText::new(format!("Password strength: {}", strength.label))
            .size(13.5)
            .color(color),
    );
}

/// The address to open in the browser for a login's saved URL: `https` and `http` addresses as they
/// are, and a bare `example.com/login` as `https`. Nothing else is opened (no `file:`, `javascript:`
/// or program addresses), and nothing with spaces or control characters.
pub(crate) fn site_address(saved: &str) -> Option<String> {
    let saved = saved.trim();
    if saved.is_empty() || saved.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = match saved.split_once("://") {
        Some((s, r)) if s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http") => {
            (s.to_ascii_lowercase(), r)
        }
        Some(_) => return None,
        None => ("https".to_owned(), saved),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let ok = !host.is_empty()
        && !host.contains('@')
        && host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    ok.then(|| format!("{scheme}://{rest}"))
}

#[cfg(test)]
mod site_address_tests {
    use super::site_address;

    #[test]
    fn only_web_addresses_are_opened() {
        for (saved, want) in [
            ("https://500px.com", "https://500px.com"),
            (
                "  http://www.500px.com/login?x=1 ",
                "http://www.500px.com/login?x=1",
            ),
            ("example.com/login", "https://example.com/login"),
            ("HTTPS://Example.com", "https://Example.com"),
            ("http://localhost:8765/a", "http://localhost:8765/a"),
        ] {
            assert_eq!(site_address(saved).as_deref(), Some(want), "{saved}");
        }
        for saved in [
            "",
            "   ",
            "file:///C:/Windows/System32/calc.exe",
            "javascript://example.com/%0aalert(1)",
            "ms-msdt://example.com",
            "C:\\Windows\\notepad.exe",
            "https://user@evil.example",
            "https://exa mple.com",
            "https://",
            "https:///x",
            "\\\\server\\share",
            "-flag",
        ] {
            assert_eq!(site_address(saved), None, "{saved:?}");
        }
    }
}

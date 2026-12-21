//! The look of the interface: MimiDesktop's two palettes (dark, the default, and light), with
//! rounded corners and the same blue for what is chosen.

use egui::{Color32, Context, CornerRadius, Margin, Shadow, Stroke, Style, Theme, vec2};

/// The colors of one theme, named as MimiDesktop's stylesheet names them.
pub(crate) struct Palette {
    /// Behind everything.
    pub bg: Color32,
    /// Cards, windows and fields.
    pub elevated: Color32,
    /// Under the pointer.
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Chosen things and the main button.
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Ordinary buttons.
    pub secondary: Color32,
    pub secondary_hover: Color32,
    pub border: Color32,
    pub error: Color32,
    /// Opacity of the shadow of a window.
    shadow: u8,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub(crate) const DARK: Palette = Palette {
    bg: rgb(0x0f1419),
    elevated: rgb(0x1a2332),
    hover: rgb(0x243044),
    text: rgb(0xe6edf3),
    muted: rgb(0x8b949e),
    accent: rgb(0x3b82f6),
    accent_hover: rgb(0x2563eb),
    secondary: rgb(0x475569),
    secondary_hover: rgb(0x64748b),
    border: rgb(0x30363d),
    error: rgb(0xf87171),
    shadow: 110,
};

pub(crate) const LIGHT: Palette = Palette {
    bg: rgb(0xf6f8fa),
    elevated: rgb(0xffffff),
    hover: rgb(0xeaeef2),
    text: rgb(0x1f2937),
    muted: rgb(0x6b7280),
    accent: rgb(0x2563eb),
    accent_hover: rgb(0x1d4ed8),
    secondary: rgb(0xe2e8f0),
    secondary_hover: rgb(0xcbd5e1),
    border: rgb(0xd0d7de),
    error: rgb(0xdc2626),
    shadow: 40,
};

/// The palette of the theme in use.
pub(crate) fn palette(ctx: &Context) -> &'static Palette {
    if ctx.global_style().visuals.dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Gives both themes the look.
pub(crate) fn apply(ctx: &Context) {
    ctx.options_mut(|o| o.input_options.line_scroll_speed = 80.0);
    ctx.style_mut_of(Theme::Dark, |s| style(s, &DARK));
    ctx.style_mut_of(Theme::Light, |s| style(s, &LIGHT));
}

fn style(s: &mut Style, p: &Palette) {
    s.spacing.button_padding = vec2(10.0, 5.0);
    s.spacing.window_margin = Margin::same(16);
    s.spacing.item_spacing = vec2(8.0, 7.0);
    s.spacing.combo_height = 300.0;

    let v = &mut s.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.elevated;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(p.shadow),
    };
    v.popup_shadow = v.window_shadow;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.hover;
    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);

    // egui draws tab labels, menu items, the text in fields and strong text with these colors, so
    // they are the theme's text color; they must never be white on the light theme.
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.fg_stroke.color = p.text;
    v.widgets.hovered.fg_stroke.color = p.text;
    v.widgets.active.fg_stroke.color = p.text;
    v.widgets.open.fg_stroke.color = p.text;
    for widget in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(8);
    }
    for (widget, fill) in [
        (&mut v.widgets.inactive, p.secondary),
        (&mut v.widgets.hovered, p.secondary_hover),
        (&mut v.widgets.active, p.accent_hover),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, p.border);
    }
    if !v.dark_mode {
        // Dark text needs a light button: a pressed one stays light too, not blue.
        v.widgets.active.bg_fill = p.secondary_hover;
        v.widgets.active.weak_bg_fill = p.secondary_hover;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_themes_get_their_palette() {
        let ctx = Context::default();
        apply(&ctx);
        for (theme, palette) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
            let s = ctx.style_of(theme);
            assert_eq!(s.visuals.panel_fill, palette.bg);
            assert_eq!(s.visuals.selection.bg_fill, palette.accent);
            assert_eq!(s.visuals.widgets.hovered.bg_fill, palette.secondary_hover);
        }
    }
}

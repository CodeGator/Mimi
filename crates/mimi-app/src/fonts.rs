//! The fonts of the interface: Segoe UI where Windows has it, egui's own after it, and Phosphor's
//! pictures for the buttons.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// The fonts to set. Segoe UI is first, so it draws what it has; egui's own fonts follow, and
/// stand in for the signs it lacks.
pub(crate) fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = system_font("segoeui.ttf")
        && let Some(family) = fonts.families.get_mut(&FontFamily::Proportional)
    {
        fonts
            .font_data
            .insert("Segoe UI".to_owned(), Arc::new(FontData::from_owned(bytes)));
        family.insert(0, "Segoe UI".to_owned());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
}

/// A font file of Windows, if there is one by that name.
fn system_font(file: &str) -> Option<Vec<u8>> {
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(std::path::Path::new(&windows).join("Fonts").join(file)).ok()
}

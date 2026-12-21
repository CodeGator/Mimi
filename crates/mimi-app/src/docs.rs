//! The Terms of Service and Privacy windows. Their words are MimiDesktop's.

use egui::{Context, RichText};

/// A page: a title, an introduction and sections of paragraphs. A paragraph starting with "• " is
/// a point in a list.
pub(crate) struct Page {
    pub title: &'static str,
    pub intro: &'static str,
    pub sections: &'static [(&'static str, &'static [&'static str])],
}

pub(crate) const TERMS: Page = Page {
    title: "Terms of Service",
    intro: "Last updated: 2026. Please read these terms before using Mimi.",
    sections: &[
        (
            "Acceptance",
            &[
                "By installing or using Mimi (“the Software”), you agree to these Terms of Service. If you do not agree, do not use the Software.",
            ],
        ),
        (
            "Use of the Software",
            &[
                "Mimi is a local application for storing and managing passwords, notes and API keys on your device. You are responsible for:",
                "• Keeping your master password secure and not sharing it.",
                "• Using the Software in compliance with applicable laws.",
                "• Ensuring that any data you store (including backups and exports) is handled in a secure and lawful manner.",
                "• Not storing backups, exports, or printouts where they can be accessed by others, or where they are automatically backed up to the cloud (for example, in cloud-synced or shared folders).",
            ],
        ),
        (
            "No warranty",
            &[
                "The Software is provided “as is” without warranty of any kind. The authors and copyright holders do not guarantee that the Software will be error-free, secure, or suitable for any particular purpose. Use at your own risk.",
            ],
        ),
        (
            "Limitation of liability",
            &[
                "To the fullest extent permitted by law, the authors and copyright holders shall not be liable for any direct, indirect, incidental, special, or consequential damages arising from your use or inability to use the Software, including loss of data or passwords.",
            ],
        ),
        (
            "Changes",
            &[
                "These terms may be updated from time to time. Continued use of the Software after changes constitutes acceptance of the revised terms. The “Last updated” date at the top of this page indicates the latest revision.",
            ],
        ),
        (
            "Contact",
            &[
                "For questions about these terms, please refer to the application’s About window or the publisher’s website.",
            ],
        ),
    ],
};

pub(crate) const PRIVACY: Page = Page {
    title: "Privacy",
    intro: "Mimi is designed to keep your data on your device. This page describes how the application handles your information.",
    sections: &[
        (
            "Data storage",
            &[
                "All data you store in Mimi, including your master-password-derived keys, logins, notes and API keys, is kept only on your computer. It is stored in an encrypted vault file (and a small local settings file) in a location you can choose in Options.",
                "Nothing is uploaded to the developer’s servers or any third-party service. No account or internet connection is required to use the app for storing and accessing your data.",
                "The one use of the internet is Help > Check for updates, which you start yourself. It asks GitHub for the latest release of Mimi, sending only the name “Mimi” (GitHub also sees your IP address, as any website does). Nothing about you or your vault is sent. If you choose to update, Mimi downloads the installer from GitHub.",
            ],
        ),
        (
            "No collection of personal data",
            &[
                "The application does not collect, transmit, or share your personal data, usage analytics, or any information about the contents of your vault. There is no telemetry, no tracking, and no data sent to the cloud.",
            ],
        ),
        (
            "Backups, exports and printouts",
            &[
                "If you use Backup or Export, files are created on your machine (or a location you choose). Print does not create a file: the page is handed once to your web browser, which keeps it only as long as you leave it open. Those files remain under your control. We do not have access to them. You are responsible for securing and disposing of them appropriately.",
            ],
        ),
        (
            "Your responsibility",
            &[
                "You are responsible for protecting your device, master password, and any backup or export files. If someone gains access to your computer or your master password, they may be able to access your vault. Use a strong master password and keep your system secure.",
            ],
        ),
        (
            "Changes to this policy",
            &[
                "This privacy page may be updated occasionally. Any changes will be reflected in the text shown in the application. Continued use of Mimi after updates constitutes acceptance of the revised policy.",
            ],
        ),
    ],
};

/// Draws a page in a window of its own while `open`.
pub(crate) fn show(ctx: &Context, page: &Page, open: &mut bool) {
    if !*open {
        return;
    }
    let mut window_open = true;
    egui::Window::new(page.title)
        .open(&mut window_open)
        .collapsible(false)
        .default_size([560.0, 560.0])
        .min_size([380.0, 300.0])
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(RichText::new(page.title).size(22.0).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new(page.intro).color(ui.visuals().weak_text_color()));
                    for (heading, paragraphs) in page.sections {
                        ui.add_space(12.0);
                        ui.label(RichText::new(*heading).size(16.5).strong());
                        ui.add_space(2.0);
                        for p in *paragraphs {
                            ui.label(*p);
                        }
                    }
                });
        });
    if !window_open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
}

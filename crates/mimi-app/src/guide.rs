//! Help > User guide: a window with the contents at the left and the guide beside it. It is built
//! into the program and is to be kept in step with it (see CONTRIBUTING.md).

use egui::{Context, RichText, ScrollArea, Ui};

/// What a paragraph starts with if it is a subheading within a section. (A point in a list
/// starts with "• ", which is simply part of its text.)
const SUBHEADING: &str = "## ";
/// The width of the list of contents (points).
const CONTENTS: f32 = 190.0;
/// The height of the window (points).
const HEIGHT: f32 = 560.0;

struct Section {
    title: &'static str,
    /// Paragraphs; one may start with [`ITEM`] or [`SUBHEADING`].
    text: &'static [&'static str],
}

const GUIDE: &[Section] = &[
    Section {
        title: "Getting started",
        text: &[
            "Mimi keeps your passwords, secure notes and API keys in one encrypted file on your \
             own computer. Nothing is sent anywhere, and there is no account. Press F1 at any \
             time to open this guide.",
            "The first time you start Mimi it asks you to create a master password. This one \
             password protects everything in the vault. Type it twice and choose Create password.",
            "A new master password must be at least 12 characters long and not easy to guess. \
             Choose the ? button beside the field to see the exact rules. Generate makes a strong \
             one for you: write it down somewhere safe before you continue.",
            "Mimi cannot recover a forgotten master password. Nobody can: the password is what \
             the vault is locked with, and no copy of it is kept anywhere. See If you forget your \
             master password.",
        ],
    },
    Section {
        title: "Locking and unlocking",
        text: &[
            "The vault is locked when Mimi starts. Type your master password and choose Unlock. \
             Use the eye to show what you typed. Typing the password is better than pasting it: \
             Mimi warns you if you paste.",
            "• Lock now: File > Lock, or Ctrl+Shift+L.",
            "• Unlock: File > Unlock, or Ctrl+Shift+U, brings the window forward and puts the \
             cursor in the password field.",
            "• Automatic lock: Options > Inactivity chooses how long Mimi can sit untouched \
             before it locks itself.",
            "After five wrong passwords in a row, Mimi refuses further tries for five minutes. \
             Only one copy of Mimi can run at a time, so that two copies cannot overwrite each \
             other's changes. Starting it again brings the open window forward.",
            "Locking wipes the decrypted secrets from the window, cancels anything waiting to be \
             printed and clears a password you copied.",
        ],
    },
    Section {
        title: "Logins, notes and API keys",
        text: &[
            "The vault has three lists, one on each tab: Notes (a name and some text), Logins (a \
             name, address, user name, password and comments) and API keys (a title, the key, \
             comments and an optional expiration date).",
            "## Adding and changing",
            "• New opens an empty form. Choose Save to keep it, or Cancel to throw it away.",
            "• Click a row, or choose Edit, to change it. Delete asks before it removes anything.",
            "• On a login with a web address, Open the website opens it in your browser (only \
             http and https addresses; an address with no scheme opens as https). Mimi minimizes \
             itself, without locking the vault, so the browser is in front, and sends nothing itself.",
            "• Copy puts a password or key on the clipboard. Mimi keeps it out of Windows' \
             clipboard history and cloud clipboard, and clears it again after 30 seconds, when \
             you lock the vault and when you quit. If you have copied something else in the \
             meantime, that is left alone.",
            "## Finding things",
            "• The search box looks at names and fields, but never at passwords or keys.",
            "• Sort changes the order. Select all and Unselect all tick every row, or none.",
            "• With many items, choose how many to show on a page and use Previous and Next.",
            "## Expiration dates",
            "An API key can have an expiration date, written YYYY-MM-DD. Keys that expire within \
             30 days are marked as expiring soon, and keys past their date are marked as expired.",
        ],
    },
    Section {
        title: "Making a password",
        text: &[
            "In a login's form, Generate opens the password generator. Choose the length and \
             which kinds of character to use. The new password is shown before you accept it, and \
             Regenerate makes another. Mimi picks characters without bias, using the system's \
             random numbers.",
            "The strength line under a password field is only a guide to its length and variety.",
        ],
    },
    Section {
        title: "Password health",
        text: &[
            "The Health tab lists logins that share a password, logins with a weak password \
             (short, or a common word), logins not saved for a year or more, and API keys that \
             have expired or end within 30 days, each with a count. Click a name to open it.",
            "It is worked out on your computer from what is open now. Nothing is sent anywhere \
             and no password is shown. \"Old\" counts from the last time the login was saved, so \
             any edit resets it.",
        ],
    },
    Section {
        title: "Browser autofill",
        text: &[
            "Mimi can fill a login in Chrome or Edge. It is off until you turn on Options > \
             Browser autofill. Then add the Mimi extension to the browser: choose Open the \
             extension folder, open chrome://extensions (Chrome) or edge://extensions (Edge), \
             turn on Developer mode, choose Load unpacked and pick that folder. (The extension is \
             not in a browser's store yet, so the browser will remind you at start-up that it is a \
             developer extension. After Mimi is updated, choose Reload on the extension.)",
            "Then pair it: choose Pair a browser, and type the six-digit code Mimi shows into the \
             extension's popup. Each browser is paired on its own, and Revoke removes one.",
            "To fill a page, click into its user name or password field: a small red Mimi \
             button appears inside the field. (Sites that ask for the user name first and the password on the next page \
             need the button on each page.) Click it (or use the Mimi button in the browser's \
             toolbar and choose Fill). Mimi comes forward and asks which login to give. Nothing is \
             sent to the browser until you press Fill in Mimi, and Enter does not press it. If you \
             do nothing for 30 seconds, or the vault is locked, nothing is filled. The extension \
             can see where login fields are on https pages so it can show its button, which is why \
             the browser says it can read all sites; it reads no values and sends nothing until \
             you click.",
            "A login is offered only for the site it was saved for: the same host name, with or \
             without a leading www, and whether the saved address says http or https. Another \
             subdomain or a lookalike does not match. Pages that are not https are refused \
             (except on localhost).",
            "Revoke removes a paired browser. A program running as you could read what the \
             extension keeps, but it still could not get a login without your answer in Mimi.",
        ],
    },
    Section {
        title: "Import and export",
        text: &[
            "## Export",
            "Tick the items you want, then choose Export selected. Because an export holds your \
             secrets outside Mimi's protection, Mimi first asks for your master password again.",
            "You can give the export a password of its own, which encrypts the file. Without \
             one the file is plain text: delete it as soon as you have used it.",
            "## Import",
            "Choose Import and pick a file that Mimi or MimiDesktop exported. If it is encrypted, \
             Mimi asks for its password. Items that match ones you already have are listed so you \
             can choose which to merge. Merging replaces what is there where the file has a \
             value, and keeps what is there where the file has none. Comments and notes that \
             differ are added after the ones you have.",
            "## LastPass",
            "Options > Convert imports logins from a LastPass CSV export. LastPass secure notes \
             are not imported. Delete the CSV afterwards: it is not encrypted.",
        ],
    },
    Section {
        title: "Printing",
        text: &[
            "Tick the items and choose Print selected. Mimi asks for your master password, then \
             lays the items out as a page in a print window of its own, which shows the Windows \
             print dialog. Printing to a PDF works too.",
            "The page is never saved as a file, and your web browser never sees it: the window \
             is part of Mimi and gets the page from memory. After printing, or cancelling the \
             print dialog, the window closes and the page is dropped. Locking the vault closes \
             it too.",
            "A printout is plain text on paper. Keep it somewhere safe, and destroy it when you \
             no longer need it.",
        ],
    },
    Section {
        title: "Backup and restore",
        text: &[
            "Options > Backup / Restore. Backup data makes a zip holding your encrypted vault \
             and your settings. It is encrypted by your master password, so it is safe to keep \
             but should still be kept somewhere you control.",
            "Restore from backup replaces your vault with the one in a zip. Mimi shows which \
             vault will be replaced, tells you that anything saved since the backup is lost, and \
             asks for your master password. After a restore, unlock with the master password the \
             backup was made with.",
            "A backup can name a different data folder. Mimi shows both folders and lets you \
             choose. Choose the backup's folder only if you recognise it. Restore only backups \
             you made yourself.",
        ],
    },
    Section {
        title: "Options",
        text: &[
            "• Theme: Light or Dark. It is remembered.",
            "• Inactivity: how long before the vault locks itself.",
            "• Welcome tour: a short walk through the window, shown once, the first time a vault \
             is made. It only points at things and never touches your entries. Show the welcome \
             tour now starts it again. Tick the box to have it shown the next time you unlock; \
             untick it to turn it off. Esc leaves the tour at any time.",
            "• Password: changes the master password. You must give the current one. The vault \
             is re-encrypted with a new key and the old password stops working.",
            "• Data location: shows the folder holding the vault. Change storage folder moves \
             it. The vault is copied to the new folder unless a vault is already there, in \
             which case that one is used and yours is left where it was. Pick a folder outside \
             Mimi's own program folder. Mimi warns if the folder is on a network or in a cloud \
             sync folder.",
            "• Delete Data: removes the vault for good, after you type the confirming words. \
             The vault file is overwritten before it is deleted, as far as the disk allows. \
             Backup zips and settings you made are not touched.",
            "The Password, Data location and Delete Data cards are drawn in red because what \
             they do cannot be undone.",
        ],
    },
    Section {
        title: "Updates",
        text: &[
            "Help > Check for updates asks GitHub whether a newer version of Mimi has been \
             published. It happens only when you choose it: Mimi never checks by itself. The \
             only thing sent is the name \"Mimi\"; nothing about you or your vault.",
            "If there is a newer version, the window shows what is new. A copy of Mimi that was \
             installed with the installer can choose Update now. Mimi locks the vault, downloads \
             the installer, checks it against the checksum published with the release, closes, \
             runs the installer (Windows asks for your permission) and starts again. Your vault \
             is not touched. Any other copy, such as the portable zip, can only open the \
             download page.",
            "Every release's checksum file is signed with a key that only Mimi's maintainer holds, \
             and Mimi has the matching public key built in. Mimi installs an update only if that \
             signature is valid and the installer matches the signed checksum. The installer \
             itself is not signed with a Windows certificate, so Windows and your browser may \
             still warn about it if you download it yourself. If you would rather not update this \
             way, download the new version yourself, or stay on the one you have.",
        ],
    },
    Section {
        title: "How Mimi protects you",
        text: &[
            "• The vault is encrypted with AES-256-GCM. The key comes from your master password \
             with scrypt, which is deliberately slow so that guessing is slow.",
            "• Secrets are decrypted only while the vault is unlocked, and are overwritten in \
             memory when no longer needed.",
            "• Anything that puts secrets outside Mimi in plain text (export, print) asks for \
             the master password first.",
            "• Before saving, Mimi checks that the vault file is still the one it opened. If \
             another program changed it, Mimi refuses to overwrite it and tells you to lock and \
             unlock.",
            "## What it cannot do",
            "Your vault is a file on your computer, and anyone who gets a copy can try to guess \
             its password at their leisure. A long, unusual master password is the real \
             protection: Mimi refuses the most obvious ones but cannot make a weak choice \
             strong. Mimi also cannot defend against malware running as you, which can watch \
             you type, and pieces of memory can reach the disk through Windows' paging file.",
            "Mimi cannot tell if someone replaced your vault with an older copy while Mimi was \
             closed.",
        ],
    },
    Section {
        title: "If you forget your master password",
        text: &[
            "There is no way to get the vault back. Mimi keeps no copy of your password, and \
             there is no back door, because a back door would work for anyone holding your file.",
            "If you have an older backup whose password you remember, restoring it gets back what \
             was in it. Otherwise, Delete Data in Options clears the vault so that you can start \
             again with a new password.",
            "To avoid the problem, keep the master password somewhere safe that is not your \
             computer, such as a sealed note in a safe place.",
        ],
    },
    Section {
        title: "Where Mimi keeps things",
        text: &[
            "• Mimi's own folder is %APPDATA%\\Mimi. It holds the settings (config.json). The \
             vault, vault.enc, is there too unless you chose another data location.",
            "• Backup zips are made where you choose.",
            "• Mimi's files are compatible with MimiDesktop: its vault, export files, backup \
             zips and settings open in either program. Mimi does not look for MimiDesktop's \
             files or move anything for you: copy your vault, or restore a backup, to bring it \
             across.",
            "• A vault from an older format is upgraded the first time it opens. Mimi keeps one \
             copy of the old file, vault.enc.v1.bak, which still opens with the old password. \
             Changing your master password removes it.",
        ],
    },
    Section {
        title: "Keyboard",
        text: &[
            "• F1: open this guide.",
            "• Ctrl+Shift+L: lock the vault.",
            "• Ctrl+Shift+U: bring Mimi forward and focus the password field.",
            "• Enter: accept the default button of a dialog, or submit a field.",
            "• Esc: close a dialog or help window.",
        ],
    },
];

/// The guide window's state.
#[derive(Default)]
pub(crate) struct Guide {
    pub open: bool,
    /// The section to scroll to on the next frame.
    target: Option<usize>,
}

impl Guide {
    pub(crate) fn show(&mut self, ctx: &Context) {
        if !self.open {
            return;
        }
        let mut window_open = true;
        egui::Window::new("Mimi user guide")
            .open(&mut window_open)
            .collapsible(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_size([780.0, HEIGHT])
            .min_size([480.0, 300.0])
            .show(ctx, |ui| {
                let height = ui.available_height().max(300.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(CONTENTS, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("guide_contents")
                                .max_height(height)
                                .show(ui, |ui| {
                                    for (i, s) in GUIDE.iter().enumerate() {
                                        if ui.selectable_label(false, s.title).clicked() {
                                            self.target = Some(i);
                                        }
                                    }
                                });
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        ScrollArea::vertical()
                            .id_salt("guide_text")
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (i, section) in GUIDE.iter().enumerate() {
                                    let heading =
                                        ui.label(RichText::new(section.title).size(18.0).strong());
                                    if self.target == Some(i) {
                                        heading.scroll_to_me(Some(egui::Align::TOP));
                                        self.target = None;
                                    }
                                    ui.add_space(2.0);
                                    for p in section.text {
                                        paragraph(ui, p);
                                    }
                                    ui.add_space(14.0);
                                }
                            });
                    });
                });
            });
        if !window_open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
    }
}

fn paragraph(ui: &mut Ui, text: &str) {
    if let Some(sub) = text.strip_prefix(SUBHEADING) {
        ui.add_space(4.0);
        ui.label(RichText::new(sub).size(15.0).strong());
    } else {
        ui.label(text);
        ui.add_space(3.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_has_text_and_a_title_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for s in GUIDE {
            assert!(!s.text.is_empty(), "{} has no text", s.title);
            assert!(seen.insert(s.title), "{} appears twice", s.title);
        }
    }

    #[test]
    fn no_paragraph_has_stray_spaces() {
        for s in GUIDE {
            for p in s.text {
                assert!(!p.contains("  "), "double space in: {p}");
                assert_eq!(p.trim(), *p, "stray edge space in: {p}");
            }
        }
    }

    #[test]
    fn the_guide_states_the_numbers_the_program_uses() {
        let all: String = GUIDE.iter().flat_map(|s| s.text.iter().copied()).collect();
        assert!(all.contains(&format!(
            "{} characters",
            mimi_core::vault::MIN_MASTER_PASSWORD_LENGTH
        )));
        assert!(all.contains(&format!("{} days", mimi_core::query::EXPIRING_SOON_DAYS)));
        assert!(
            all.contains("five minutes"),
            "{}",
            mimi_core::lockout::LOCKED_OUT_MESSAGE
        );
        assert_eq!(mimi_core::lockout::MAX_FAILED_ATTEMPTS, 5);
        assert_eq!(mimi_core::lockout::LOCKOUT.as_secs(), 300);
        assert_eq!(crate::clipboard::KEEP.as_secs(), 30);
    }
}

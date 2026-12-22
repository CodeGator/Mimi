//! Mimi: an encrypted vault for logins, notes and API keys, on your own computer.
//!
//! Usage: `mimi [--data <folder>]`. The folder holds the settings and, unless the settings name
//! another place, the vault. It is `%APPDATA%\Mimi` when not given.

// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod autofill;
mod clipboard;
mod dialog;
mod docs;
mod editor;
mod flows;
mod fonts;
mod guide;
mod health;
mod instance;
mod job;
mod lists;
mod options;
mod print;
mod reauth;
mod screenshot;
mod splash;
mod style;
mod tour;
mod unlock;
mod updates;
mod widgets;

fn main() -> eframe::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // An update in progress runs as a copy of this program in the temporary files.
    if let [flag, job] = args.as_slice()
        && flag == updates::install::INSTALL
    {
        updates::install::run_helper(std::path::Path::new(job));
        return Ok(());
    }
    // After an update the helper starts Mimi with the report of how it went.
    let mut after_update = None;
    if let Some(at) = args.iter().position(|a| a == updates::install::AFTER) {
        let mut taken: Vec<String> = args.drain(at..).collect();
        if taken.len() >= 2 {
            after_update = updates::install::take_report(std::path::Path::new(&taken[1]));
            taken.drain(..2);
        }
        args.extend(taken);
    }
    // Step 1 of browser autofill (docs/autofill.md): off unless asked for.
    let autofill = args
        .iter()
        .position(|a| a == "--autofill-prototype")
        .map(|at| args.remove(at));
    std::thread::spawn(updates::install::tidy);
    let (shot, args) = screenshot::Shot::take(&args);
    let Some(folder) = (match &shot {
        Some(s) => Some(mimi_core::config::AppFolder::at(&s.scratch)),
        None => app::data_folder(&args),
    }) else {
        eprintln!("Mimi could not find a folder for its files. Give one with --data <folder>.");
        std::process::exit(2);
    };
    // A second copy would write to the same vault; it asks the first to show itself and stops
    // here. (A screenshot run uses a scratch folder of its own and may run beside a real one.)
    let only_copy = if shot.is_some() {
        None
    } else {
        instance::claim(folder.path())
    };
    if shot.is_none() && only_copy.is_none() {
        if let Err(e) = instance::ask_to_show(folder.path()) {
            eprintln!("Mimi is already running, and could not be asked to show itself: {e}");
        }
        return Ok(());
    }
    let autofill = autofill.is_some() && only_copy.is_some();
    let size = shot.as_ref().map_or([900.0, 800.0], screenshot::Shot::size);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("Mimi - {}", env!("CARGO_PKG_VERSION")))
            .with_inner_size(size)
            .with_min_inner_size([600.0, 400.0])
            // Hidden until the splash screen, which has a window of its own, is over. (A
            // screenshot run has no splash.)
            .with_visible(shot.is_some())
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/mimi.png"))
                    .unwrap_or_default(),
            )),
        ..Default::default()
    };
    eframe::run_native(
        "Mimi",
        options,
        Box::new(move |cc| {
            Ok(Box::new(match shot {
                Some(s) => app::MimiApp::for_screenshot(cc, s),
                None => {
                    let mut app = app::MimiApp::new(&cc.egui_ctx, folder);
                    app.splash = splash::Splash::new();
                    if autofill {
                        let ctx = cc.egui_ctx.clone();
                        match autofill::start(move || {
                            ctx.request_repaint_of(egui::ViewportId::ROOT);
                        }) {
                            Ok(link) => app.autofill = Some(link),
                            Err(e) => eprintln!("The autofill pipe could not be opened: {e}"),
                        }
                    }
                    let ctx = cc.egui_ctx.clone();
                    app.show_requests = Some(instance::ShowRequests::watch(
                        app.folder.path(),
                        move || ctx.request_repaint_of(egui::ViewportId::ROOT),
                    ));
                    if let Some(report) = &after_update {
                        app.report_update(report);
                    }
                    app
                }
            }))
        }),
    )
}

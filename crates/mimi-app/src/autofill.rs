//! Browser autofill, Mimi's side. See `docs/autofill.md`.
//!
//! The browser extension's helper (`mimi-host`) connects to a pipe that only this user can open
//! and proves that the server is Mimi (see `mimi_core::autofill`). A `find` request comes here, to
//! the window, and is answered only for a browser that was paired, and only after the vault is
//! unlocked, a login matches the site's host, and the user has pressed Fill in a dialog for that
//! request. Pairing is by a code that Mimi shows (Options > Browser autofill).
//!
//! Autofill is off until it is turned on in Options. Turning it on opens the pipe and tells Chrome
//! and Edge (the same extension works in both) where the helper is; turning it off closes the pipe and takes that away.

use std::io::{BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Context, RichText, ViewportCommand};
use interprocess::local_socket::traits::Listener as _;
use interprocess::local_socket::{
    GenericNamespaced, ListenerNonblockingMode, ListenerOptions, ToNsName,
};
use mimi_core::autofill::{
    Found, Handler, Key, Login, PairError, answer, key_dir, login_matches, pipe_name, read_line,
};
use mimi_core::pairing::Pairings;
use mimi_core::secret::{Kind, keys};
use zeroize::Zeroizing;

use crate::app::MimiApp;
use crate::dialog::{self, Dialog, paragraph};

/// Connections handled at once; more are dropped.
const MAX_CONNECTIONS: usize = 4;
/// How long the user has to answer the dialog.
const DECIDE_TIME: Duration = Duration::from_secs(30);
/// A little longer: how long the pipe thread waits for the window before giving up on it.
const WAIT_TIME: Duration = Duration::from_secs(40);
/// How often the pipe's thread looks for a connection, and for the order to stop.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// The name the browsers know the helper by.
const HOST_NAME: &str = "com.codegator.mimi";
/// The extensions that may start the helper. (The development extension's ID follows from the `key`
/// in `extension/manifest.json`; a published one will have its own.)
const EXTENSION_IDS: &[&str] = &["jjgmjfajnccfgpbjancpfoflmpapkfia"];

/// What the pipe's threads tell the window.
enum Msg {
    /// A request for a login.
    Ask(Ask),
    /// A browser has paired: the list is to be saved.
    Paired,
}

/// A request for a login, passed from the pipe's thread to the window.
pub(crate) struct Ask {
    origin: String,
    reply: Sender<Found>,
}

/// The window's end of the pipe. Dropping it closes the pipe.
pub(crate) struct Link {
    from_pipe: Receiver<Msg>,
    stop: Arc<AtomicBool>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A login that could be given, as the dialog lists it. No password.
pub(crate) struct Candidate {
    id: String,
    name: String,
    username: String,
}

/// A request waiting for the user's answer.
pub(crate) struct Prompt {
    origin: String,
    candidates: Vec<Candidate>,
    chosen: usize,
    deadline: Instant,
    reply: Sender<Found>,
}

impl Prompt {
    fn answer(self, found: Found) {
        // The pipe's thread may have given up and gone: then the login is dropped here.
        let _ = self.reply.send(found);
    }
}

/// What the pipe's threads answer with: the window for logins, the pairings for who may ask.
struct Bridge {
    to_window: Sender<Msg>,
    wake: Arc<dyn Fn() + Send + Sync>,
    pairings: Arc<Mutex<Pairings>>,
}

impl Handler for Bridge {
    fn find(&self, origin: &str) -> Found {
        let (reply, answered) = mpsc::channel();
        let ask = Ask {
            origin: origin.to_owned(),
            reply,
        };
        if self.to_window.send(Msg::Ask(ask)).is_err() {
            return Found::Busy;
        }
        (self.wake)();
        // Waiting for the user: the answer comes when they press a button, or the time is up.
        answered.recv_timeout(WAIT_TIME).unwrap_or(Found::Declined)
    }

    fn paired(&self, secret: &str) -> bool {
        self.pairings.lock().is_ok_and(|p| p.knows(secret))
    }

    fn pair(&self, code: &str, name: &str) -> Result<Zeroizing<String>, PairError> {
        let now_ms = mimi_core::secret::now_ms();
        let secret = self
            .pairings
            .lock()
            .map_err(|_| PairError::NotOpen)?
            .complete(code, name, Instant::now(), now_ms)?;
        let _ = self.to_window.send(Msg::Paired);
        (self.wake)();
        Ok(secret)
    }
}

/// Who may open the pipe: its owner, and nobody else (the default also lets everyone read).
#[cfg(windows)]
fn only_me() -> std::io::Result<interprocess::os::windows::security_descriptor::SecurityDescriptor>
{
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)"))
}

/// Starts to listen. `wake` is called when a request needs the window. Fails if the pipe could not
/// be made (for instance, another program has the name).
pub(crate) fn start(
    pairings: Arc<Mutex<Pairings>>,
    wake: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<Link> {
    let dir = key_dir().ok_or_else(|| std::io::Error::other("no folder for the key"))?;
    start_named(&pipe_name(), Key::load_or_create(&dir)?, pairings, wake)
}

/// Listens on the pipe `name`, proving itself with `key`.
fn start_named(
    name: &str,
    key: Key,
    pairings: Arc<Mutex<Pairings>>,
    wake: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<Link> {
    let key = Arc::new(key);
    let (to_window, from_pipe) = mpsc::channel::<Msg>();
    let bridge = Arc::new(Bridge {
        to_window,
        wake: Arc::new(wake),
        pairings,
    });
    let name = name.to_ns_name::<GenericNamespaced>()?;
    let options = ListenerOptions::new()
        .name(name)
        .nonblocking(ListenerNonblockingMode::Accept);
    #[cfg(windows)]
    let options = {
        use interprocess::os::windows::local_socket::ListenerOptionsExt;
        options.security_descriptor(only_me()?)
    };
    let listener = options.create_sync()?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("mimi-autofill".into())
        .spawn(move || {
            let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            while !stopped.load(Ordering::Relaxed) {
                let Ok(stream) = listener.accept() else {
                    std::thread::sleep(LOOK_EVERY);
                    continue;
                };
                if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let (active, key, bridge) = (active.clone(), key.clone(), bridge.clone());
                std::thread::spawn(move || {
                    serve(stream, &key, &*bridge);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
            }
            // The listener ends here, and with it the pipe.
        })?;
    Ok(Link { from_pipe, stop })
}

/// Answers the requests of one connection, a line each, until it ends.
fn serve(stream: interprocess::local_socket::Stream, key: &Key, handler: &dyn Handler) {
    let mut reader = BufReader::new(stream);
    while let Ok(Some(request)) = read_line(&mut reader) {
        let mut reply = answer(&request, key, handler);
        reply.push(b'\n');
        if reader.get_mut().write_all(&reply).is_err() || reader.get_mut().flush().is_err() {
            break;
        }
    }
}

/// The folder of the browser extension: `extension` beside the program.
fn extension_folder() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("extension")))
        .filter(|d| d.join("manifest.json").is_file())
}

/// Shows the extension folder in Explorer, for "Load unpacked" in Chrome or Edge.
fn open_extension_folder() -> Result<(), String> {
    let folder = extension_folder().ok_or("The extension folder was not found next to Mimi.")?;
    std::process::Command::new("explorer")
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the folder: {e}"))
}

/// Tells Chrome and Edge where the helper is, for this user: a manifest in `folder`, and the registry value
/// that points to it. The helper is `mimi-host.exe` beside Mimi.
#[cfg(windows)]
pub(crate) fn register(folder: &std::path::Path) -> Result<(), String> {
    if dev_run() {
        return Ok(());
    }
    let host = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("mimi-host.exe")))
        .filter(|p| p.is_file())
        .ok_or("mimi-host.exe was not found next to Mimi.")?;
    let dir = folder.join("autofill");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let origins: Vec<String> = EXTENSION_IDS
        .iter()
        .map(|id| format!("chrome-extension://{id}/"))
        .collect();
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "Mimi: gives the browser extension a login you confirm in Mimi",
        "path": host,
        "type": "stdio",
        "allowed_origins": origins,
    });
    let path = dir.join(format!("{HOST_NAME}.json"));
    mimi_core::atomic::write(
        &path,
        serde_json::to_string_pretty(&manifest)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    // Both browsers read the same manifest. A browser that is not installed ignores its value.
    for key in host_keys() {
        windows_registry::CURRENT_USER
            .create(key)
            .and_then(|key| key.set_string("", path.to_string_lossy()))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Takes that away again.
#[cfg(windows)]
pub(crate) fn unregister() {
    if dev_run() {
        return;
    }
    for key in host_keys() {
        let _ = windows_registry::CURRENT_USER.remove_tree(key);
    }
}

/// A run with its own key folder (`tools/autofill-try.cmd`, tests) leaves the browsers' registration to the
/// script that made it: Mimi would point it at a key folder the helper does not look in.
#[cfg(windows)]
fn dev_run() -> bool {
    std::env::var_os(mimi_core::autofill::KEY_DIR_VAR).is_some_and(|v| !v.is_empty())
}

/// Where Chrome and Edge look for a native messaging host called [`HOST_NAME`].
#[cfg(windows)]
fn host_keys() -> [String; 2] {
    [
        format!(r"Software\Google\Chrome\NativeMessagingHosts\{HOST_NAME}"),
        format!(r"Software\Microsoft\Edge\NativeMessagingHosts\{HOST_NAME}"),
    ]
}

#[cfg(not(windows))]
pub(crate) fn register(_folder: &std::path::Path) -> Result<(), String> {
    Err("Browser autofill is only available on Windows.".to_owned())
}

#[cfg(not(windows))]
pub(crate) fn unregister() {}

impl MimiApp {
    /// Opens the pipe if autofill is on, as at start. A problem is shown at the top of the window.
    pub(crate) fn start_autofill(&mut self, ctx: &Context) {
        if self.autofill.is_some() || !self.config.autofill_on() {
            return;
        }
        let ctx = ctx.clone();
        match start(self.pairings.clone(), move || {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }) {
            Ok(link) => {
                self.autofill = Some(link);
                if let Err(e) = register(self.folder.path()) {
                    self.fail(format!("Browser autofill could not be set up: {e}"));
                }
            }
            Err(e) => self.fail(format!(
                "Browser autofill could not start (is another copy of Mimi, or another program, using its pipe?): {e}"
            )),
        }
    }

    /// Turns autofill on or off, as Options says.
    pub(crate) fn set_autofill(&mut self, ctx: &Context, on: bool) {
        self.config.set_autofill_on(on);
        self.save_config();
        if on {
            self.start_autofill(ctx);
            if self.autofill.is_none() {
                // It could not start: leave it off, so that Options tells the truth.
                self.config.set_autofill_on(false);
                self.save_config();
            }
        } else {
            self.autofill = None;
            self.drop_autofill_prompt(Found::Declined);
            if let Ok(mut p) = self.pairings.lock() {
                p.close();
            }
            unregister();
        }
    }

    /// Writes the paired browsers to the settings.
    pub(crate) fn save_pairings(&mut self) {
        let clients = self
            .pairings
            .lock()
            .map(|p| p.clients().to_vec())
            .unwrap_or_default();
        self.config.set_autofill_clients(&clients);
        self.save_config();
    }

    /// Takes what the pipe has sent: answers the requests that need no question, shows the dialog
    /// for one, and saves a new pairing.
    pub(crate) fn poll_autofill(&mut self, ctx: &Context) {
        if let Some(prompt) = &self.autofill_prompt {
            if Instant::now() >= prompt.deadline {
                if let Some(p) = self.autofill_prompt.take() {
                    p.answer(Found::Declined);
                }
            } else {
                ctx.request_repaint_after(
                    prompt
                        .deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(1)),
                );
            }
        }
        let msgs: Vec<Msg> = self
            .autofill
            .as_ref()
            .map(|link| link.from_pipe.try_iter().collect())
            .unwrap_or_default();
        for msg in msgs {
            let ask = match msg {
                Msg::Paired => {
                    self.save_pairings();
                    ctx.request_repaint();
                    continue;
                }
                Msg::Ask(ask) => ask,
            };
            if self.autofill_prompt.is_some() || self.job.is_some() {
                let _ = ask.reply.send(Found::Busy);
            } else if !self.is_unlocked() {
                let _ = ask.reply.send(Found::Locked);
            } else {
                let candidates = self.autofill_candidates(&ask.origin);
                if candidates.is_empty() {
                    let _ = ask.reply.send(Found::NoMatch);
                } else {
                    self.autofill_prompt = Some(Prompt {
                        origin: ask.origin,
                        candidates,
                        chosen: 0,
                        deadline: Instant::now() + DECIDE_TIME,
                        reply: ask.reply,
                    });
                    // Without this, the dialog could wait behind the browser. A minimized window
                    // cannot take the focus: restore it first. If Mimi was out of the way, it steps
                    // back again once the question is answered.
                    self.autofill_step_back = ctx.input(|i| i.viewport().focused) != Some(true);
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }
        }
        if self.autofill_step_back && self.autofill_prompt.is_none() {
            self.autofill_step_back = false;
            if self.is_unlocked() {
                self.minimize_quietly(ctx);
            }
        }
        // The window that shows the pairing code counts the time down.
        if self.pairing_open
            && let Ok(p) = self.pairings.lock()
        {
            if p.code(Instant::now()).is_some() {
                ctx.request_repaint_after(Duration::from_secs(1));
            } else {
                self.pairing_open = false;
            }
        }
    }

    /// The logins whose address is for this origin.
    fn autofill_candidates(&self, origin: &str) -> Vec<Candidate> {
        let mut found: Vec<Candidate> = self
            .secrets()
            .iter()
            .filter(|s| s.kind == Kind::Login && login_matches(origin, s.text(keys::URL)))
            .map(|s| Candidate {
                id: s.id.clone(),
                name: s.name.clone(),
                username: s.text(keys::USERNAME).to_owned(),
            })
            .collect();
        found.sort_by_cached_key(|c| c.name.to_lowercase());
        found
    }

    /// Answers a request waiting on the user, as if it had been declined. For when the vault locks.
    pub(crate) fn drop_autofill_prompt(&mut self, found: Found) {
        if let Some(p) = self.autofill_prompt.take() {
            p.answer(found);
        }
    }

    /// The question: which login to give the site, if any. Enter does not answer it, so that a
    /// key pressed for something else cannot.
    pub(crate) fn autofill_dialog(&mut self, ctx: &Context) {
        let Some(prompt) = &mut self.autofill_prompt else {
            return;
        };
        let mut d = Dialog::new(
            "autofill",
            dialog::Kind::Plain,
            "Fill a login in the browser?",
            &["Don't fill", "Fill"],
        );
        d.default = None;
        let chosen = &mut prompt.chosen;
        let answered = d.show(ctx, |ui| {
            paragraph(
                ui,
                &format!("The browser asks for a login for {}.", prompt.origin),
            );
            ui.add_space(8.0);
            for (i, c) in prompt.candidates.iter().enumerate() {
                let name = if c.name.trim().is_empty() {
                    "—"
                } else {
                    &c.name
                };
                let text = if c.username.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}  ({})", c.username)
                };
                ui.radio_value(chosen, i, RichText::new(text).size(14.5));
            }
            ui.add_space(8.0);
            ui.label("Only fill it if you just asked the browser to. It answers for 30 seconds.");
        });
        match answered {
            Some(1) => self.give_autofill_login(),
            Some(_) => self.drop_autofill_prompt(Found::Declined),
            None => {}
        }
    }

    /// The Options card for browser autofill: on or off, the paired browsers, and pairing another.
    pub(crate) fn autofill_card(&mut self, ui: &mut egui::Ui) {
        use crate::widgets::{card, note, section_title};
        let ctx = ui.ctx().clone();
        card(ui, |ui| {
            section_title(ui, "Browser autofill");
            note(
                ui,
                "Fill logins in Chrome or Edge through the Mimi extension. Each time, Mimi asks you to \
                 confirm in this window before anything is sent to the browser. Only browsers \
                 you pair can ask.",
            );
            let mut on = self.config.autofill_on();
            if ui.checkbox(&mut on, "Allow browser autofill").changed() {
                self.set_autofill(&ctx, on);
            }
            if !self.config.autofill_on() {
                return;
            }
            ui.add_space(6.0);
            let clients = self
                .pairings
                .lock()
                .map(|p| p.clients().to_vec())
                .unwrap_or_default();
            if clients.is_empty() {
                note(ui, "No browser is paired yet.");
            }
            let mut revoke = None;
            for c in &clients {
                ui.horizontal(|ui| {
                    ui.label(&c.name);
                    if ui.small_button("Revoke").clicked() {
                        revoke = Some(c.id.clone());
                    }
                });
            }
            if let Some(id) = revoke {
                if let Ok(mut p) = self.pairings.lock() {
                    p.revoke(&id);
                }
                self.save_pairings();
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Pair a browser…").clicked() {
                    if let Ok(mut p) = self.pairings.lock() {
                        p.open(Instant::now());
                    }
                    self.pairing_open = true;
                }
                if ui.button("Open the extension folder").clicked()
                    && let Err(e) = open_extension_folder()
                {
                    self.error = e;
                }
            });
            ui.add_space(4.0);
            note(
                ui,
                "To add the extension: open chrome://extensions in Chrome, or edge://extensions in \
                 Edge, turn on Developer mode, choose Load unpacked, and pick the extension folder. \
                 Do this once in each browser; after Mimi is updated, choose Reload on the extension.",
            );
            ui.add_space(4.0);
            note(
                ui,
                "A program running as you could read the extension's saved pairing, but it still \
                 could not get a login without your confirmation here.",
            );
        });
    }

    /// Shows the pairing code until it is typed into the extension, or runs out.
    pub(crate) fn pairing_dialog(&mut self, ctx: &Context) {
        if !self.pairing_open {
            return;
        }
        let shown = self
            .pairings
            .lock()
            .ok()
            .and_then(|p| p.code(Instant::now()).map(|(c, left)| (c.to_owned(), left)));
        let Some((code, left)) = shown else {
            // Used, or run out.
            self.pairing_open = false;
            return;
        };
        let clients = self.pairings.lock().map_or(0, |p| p.clients().len());
        let d = Dialog::new(
            "pairing",
            dialog::Kind::Plain,
            "Pair a browser",
            &["Cancel"],
        );
        let answered = d.show(ctx, |ui| {
            paragraph(
                ui,
                "In the Mimi extension in your browser, choose Pair and type this code:",
            );
            ui.add_space(8.0);
            ui.label(RichText::new(&code).size(34.0).strong().monospace());
            ui.add_space(8.0);
            paragraph(
                ui,
                &format!("It works once, for {} more seconds.", left.as_secs()),
            );
        });
        let _ = clients;
        if answered.is_some() {
            if let Ok(mut p) = self.pairings.lock() {
                p.close();
            }
            self.pairing_open = false;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// Sends the chosen login to the browser.
    fn give_autofill_login(&mut self) {
        let Some(prompt) = self.autofill_prompt.take() else {
            return;
        };
        let login = prompt
            .candidates
            .get(prompt.chosen)
            .and_then(|c| self.secrets().iter().find(|s| s.id == c.id))
            .map(|s| Login {
                username: Zeroizing::new(s.text(keys::USERNAME).to_owned()),
                password: Zeroizing::new(s.text(keys::PASSWORD).to_owned()),
            });
        prompt.answer(login.map_or(Found::NoMatch, Found::Login));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::{locked_app, unlocked_app};
    use interprocess::local_socket::Stream;
    use interprocess::local_socket::traits::Stream as _;
    use mimi_core::autofill::ask_verified;

    fn unique() -> String {
        format!("mimi-autofill-test-{}", uuid::Uuid::new_v4().simple())
    }

    fn connect(name: &str) -> Stream {
        Stream::connect(name.to_ns_name::<GenericNamespaced>().unwrap()).unwrap()
    }

    fn scratch_key() -> (std::path::PathBuf, Key) {
        let dir = std::env::temp_dir().join(format!("mimi-afkey-{}", uuid::Uuid::new_v4()));
        let key = Key::load_or_create(&dir).unwrap();
        (dir, key)
    }

    fn pairings() -> Arc<Mutex<Pairings>> {
        Arc::new(Mutex::new(Pairings::default()))
    }

    const PING: &[u8] = br#"{"v":1,"id":"1","type":"ping"}"#;

    #[test]
    fn the_real_server_is_trusted_and_answers() {
        let (dir, key) = scratch_key();
        let name = unique();
        let _link = start_named(&name, Key::load(&dir).unwrap(), pairings(), || {}).unwrap();
        let got = ask_verified(connect(&name), &key, PING).unwrap();
        assert!(
            String::from_utf8(got.to_vec())
                .unwrap()
                .contains("\"status\":\"ok\"")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_program_that_made_the_pipe_first_is_not_trusted() {
        // The impostor holds the name with a key of its own: the helper's key is the real one.
        let (dir_real, real) = scratch_key();
        let (dir_fake, fake) = scratch_key();
        let name = unique();
        let _link = start_named(&name, fake, pairings(), || {}).unwrap();
        assert!(ask_verified(connect(&name), &real, PING).is_none());
        // And Mimi, starting second, finds the name taken instead of sharing it.
        assert!(start_named(&name, Key::load(&dir_real).unwrap(), pairings(), || {}).is_err());
        let _ = (
            std::fs::remove_dir_all(dir_real),
            std::fs::remove_dir_all(dir_fake),
        );
    }

    /// Sends a `find` as the pipe's thread would, and returns where the answer will come.
    fn find(app: &mut MimiApp, origin: &str) -> Receiver<Found> {
        let (to_window, from_pipe) = mpsc::channel();
        app.autofill = Some(Link {
            from_pipe,
            stop: Arc::new(AtomicBool::new(false)),
        });
        let (reply, answered) = mpsc::channel();
        to_window
            .send(Msg::Ask(Ask {
                origin: origin.to_owned(),
                reply,
            }))
            .unwrap();
        answered
    }

    #[test]
    fn a_locked_vault_gives_nothing_and_asks_nothing() {
        let ctx = Context::default();
        let mut app = locked_app("af-locked", &ctx);
        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        assert!(matches!(answered.try_recv(), Ok(Found::Locked)));
        assert!(app.autofill_prompt.is_none());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn a_site_with_no_login_is_answered_without_a_question() {
        let ctx = Context::default();
        let mut app = unlocked_app("af-nomatch", &ctx);
        // The demo vault has a login for bank.example, not for its subdomain or a lookalike.
        for origin in [
            "https://login.bank.example",
            "https://bank.example.evil.test",
        ] {
            let answered = find(&mut app, origin);
            app.poll_autofill(&ctx);
            assert!(
                matches!(answered.try_recv(), Ok(Found::NoMatch)),
                "{origin}"
            );
            assert!(app.autofill_prompt.is_none());
        }
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn nothing_is_given_until_the_user_says_so() {
        let ctx = Context::default();
        let mut app = unlocked_app("af-confirm", &ctx);
        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        let prompt = app.autofill_prompt.as_ref().expect("the user is asked");
        assert_eq!(prompt.candidates.len(), 1);
        assert_eq!(prompt.candidates[0].username, "marty@example.com");
        assert!(answered.try_recv().is_err(), "nothing yet");

        // A second request while one is being decided is turned away.
        let second = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        assert!(matches!(second.try_recv(), Ok(Found::Busy)));

        app.give_autofill_login();
        match answered.try_recv() {
            Ok(Found::Login(l)) => {
                assert_eq!(l.username.as_str(), "marty@example.com");
                assert_eq!(l.password.as_str(), "correct-horse-battery");
            }
            _ => panic!("the confirmed login"),
        }
        assert!(app.autofill_prompt.is_none());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn mimi_steps_back_once_a_question_from_behind_the_browser_is_answered() {
        let ctx = Context::default();
        let mut app = unlocked_app("af-stepback", &ctx);
        let _answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        // The window was not in front (a default context has no focus), so it steps back after.
        assert!(app.autofill_step_back);
        assert!(app.quiet_minimize.is_none());
        app.give_autofill_login();
        app.poll_autofill(&ctx);
        assert!(!app.autofill_step_back);
        assert!(app.quiet_minimize.is_some(), "minimized without locking");
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn declining_locking_and_waiting_too_long_all_say_no() {
        let ctx = Context::default();
        let mut app = unlocked_app("af-no", &ctx);

        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        app.drop_autofill_prompt(Found::Declined);
        assert!(matches!(answered.try_recv(), Ok(Found::Declined)));

        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        app.lock();
        assert!(
            matches!(answered.try_recv(), Ok(Found::Locked)),
            "locking answers it"
        );

        app.unlock.password = String::new();
        let _ = std::fs::remove_dir_all(app.folder.path());
        let mut app = unlocked_app("af-late", &ctx);
        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        app.autofill_prompt.as_mut().unwrap().deadline = Instant::now();
        app.poll_autofill(&ctx);
        assert!(matches!(answered.try_recv(), Ok(Found::Declined)));
        assert!(app.autofill_prompt.is_none());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn closing_the_link_closes_the_pipe() {
        let (dir, key) = scratch_key();
        let name = unique();
        let link = start_named(&name, Key::load(&dir).unwrap(), pairings(), || {}).unwrap();
        assert!(ask_verified(connect(&name), &key, PING).is_some());
        drop(link);
        // The listener goes within a moment of the order.
        let mut closed = false;
        for _ in 0..100 {
            if Stream::connect(name.as_str().to_ns_name::<GenericNamespaced>().unwrap()).is_err() {
                closed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(closed, "the pipe is gone");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pairing_over_the_pipe_then_asking_with_the_secret() {
        let (dir, key) = scratch_key();
        let name = unique();
        let shared = pairings();
        let link = start_named(&name, Key::load(&dir).unwrap(), shared.clone(), || {}).unwrap();
        let say = |request: String| {
            let got = ask_verified(connect(&name), &key, request.as_bytes()).unwrap();
            String::from_utf8(got.to_vec()).unwrap()
        };
        let find = |secret: &str| {
            format!(
                r#"{{"v":1,"id":"f","type":"find","origin":"https://bank.example","secret":"{secret}"}}"#
            )
        };
        // Nobody is paired, and no pairing is open.
        assert!(say(find("x")).contains("not_paired"));
        let pair = |code: &str| {
            format!(r#"{{"v":1,"id":"p","type":"pair","code":"{code}","name":"Chrome"}}"#)
        };
        assert!(say(pair("123456")).contains("pairing_closed"));

        let code = shared.lock().unwrap().open(Instant::now());
        let wrong = if code == "000000" { "000001" } else { "000000" };
        assert!(say(pair(wrong)).contains("wrong_code"));
        let reply = say(pair(&code));
        let secret = reply
            .split("\"secret\":\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .expect("a secret")
            .to_owned();
        assert_eq!(secret.len(), 64);
        assert!(matches!(
            link.from_pipe.recv_timeout(Duration::from_secs(2)),
            Ok(Msg::Paired)
        ));
        assert_eq!(shared.lock().unwrap().clients().len(), 1);

        // Now the browser may ask: the window is told, and the user's answer comes back.
        let asker = std::thread::spawn({
            let request = find(&secret);
            let name = name.clone();
            let key = Key::load(&dir).unwrap();
            move || {
                let got = ask_verified(connect(&name), &key, request.as_bytes()).unwrap();
                String::from_utf8(got.to_vec()).unwrap()
            }
        });
        match link.from_pipe.recv_timeout(Duration::from_secs(2)) {
            Ok(Msg::Ask(ask)) => {
                assert_eq!(ask.origin, "https://bank.example");
                ask.reply.send(Found::Declined).unwrap();
            }
            _ => panic!("the window was asked"),
        }
        assert!(asker.join().unwrap().contains("declined"));

        // Revoked, it is turned away.
        let id = shared.lock().unwrap().clients()[0].id.clone();
        shared.lock().unwrap().revoke(&id);
        assert!(say(find(&secret)).contains("not_paired"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_pairing_is_saved_in_the_settings() {
        let ctx = Context::default();
        let mut app = unlocked_app("af-save", &ctx);
        assert!(app.config.autofill_clients().is_empty());
        let (to_window, from_pipe) = mpsc::channel();
        app.autofill = Some(Link {
            from_pipe,
            stop: Arc::new(AtomicBool::new(false)),
        });
        let code = app.pairings.lock().unwrap().open(Instant::now());
        app.pairings
            .lock()
            .unwrap()
            .complete(&code, "Chrome", Instant::now(), 5)
            .unwrap();
        to_window.send(Msg::Paired).unwrap();
        app.poll_autofill(&ctx);
        let saved = app.config.autofill_clients();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Chrome");
        let on_disk = std::fs::read_to_string(app.folder.config_path()).unwrap();
        assert!(on_disk.contains("autofillClients") && on_disk.contains("addedAt"));
        let _ = std::fs::remove_dir_all(app.folder.path());
    }

    #[test]
    fn every_file_of_the_extension_is_in_the_installer() {
        fn files(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
                if entry.path().is_dir() {
                    files(&entry.path(), &format!("{name}\\"), out);
                } else {
                    out.push(name);
                }
            }
        }
        let installer = include_str!("../../../installer/mimi.wxs");
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extension");
        let mut found = Vec::new();
        files(&folder, "", &mut found);
        for name in &found {
            assert!(
                installer.contains(&format!("extension\\{name}\"")),
                "{name} is not listed in installer/mimi.wxs"
            );
        }
        assert!(
            found.len() >= 7,
            "the extension's files were found: {found:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_helper_is_registered_for_both_browsers() {
        let keys = host_keys();
        assert!(
            keys[0].contains(r"Google\Chrome\NativeMessagingHosts") && keys[0].ends_with(HOST_NAME)
        );
        assert!(
            keys[1].contains(r"Microsoft\Edge\NativeMessagingHosts")
                && keys[1].ends_with(HOST_NAME)
        );
    }
}

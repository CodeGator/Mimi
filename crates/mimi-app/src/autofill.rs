//! Browser autofill, Mimi's side. See `docs/autofill.md`.
//!
//! The browser extension's helper (`mimi-host`) connects to a pipe that only this user can open
//! and proves that the server is Mimi (see `mimi_core::autofill`). A `find` request for a site
//! comes here, to the window: nothing goes back to the browser until the vault is unlocked, a
//! login matches the site exactly, and the user has pressed Fill in a dialog for that request.
//!
//! This is a prototype: it starts only with `--autofill-prototype`.

use std::io::{BufReader, Write};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Context, RichText, ViewportCommand};
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName, prelude::*};
use mimi_core::autofill::{
    Found, Key, Login, answer, key_dir, login_matches, pipe_name, read_line,
};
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

/// A request for a login, passed from the pipe's thread to the window.
pub(crate) struct Ask {
    origin: String,
    reply: Sender<Found>,
}

/// The window's end of the pipe.
pub(crate) struct Link(Receiver<Ask>);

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

/// Who may open the pipe: its owner, and nobody else (the default also lets everyone read).
#[cfg(windows)]
fn only_me() -> std::io::Result<interprocess::os::windows::security_descriptor::SecurityDescriptor>
{
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)"))
}

/// Starts to listen. `wake` is called when a request needs the window. Fails if the pipe could not
/// be made (for instance, another program has the name).
pub(crate) fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Link> {
    let dir = key_dir().ok_or_else(|| std::io::Error::other("no folder for the key"))?;
    start_named(&pipe_name(), Key::load_or_create(&dir)?, wake)
}

/// Listens on the pipe `name`, proving itself with `key`.
fn start_named(
    name: &str,
    key: Key,
    wake: impl Fn() + Send + Sync + 'static,
) -> std::io::Result<Link> {
    let key = std::sync::Arc::new(key);
    let wake = std::sync::Arc::new(wake);
    let (to_window, from_pipe) = mpsc::channel::<Ask>();
    let name = name.to_ns_name::<GenericNamespaced>()?;
    let options = ListenerOptions::new().name(name);
    #[cfg(windows)]
    let options = {
        use interprocess::os::windows::local_socket::ListenerOptionsExt;
        options.security_descriptor(only_me()?)
    };
    let listener = options.create_sync()?;
    std::thread::Builder::new()
        .name("mimi-autofill".into())
        .spawn(move || {
            let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            for stream in listener.incoming().flatten() {
                use std::sync::atomic::Ordering::Relaxed;
                if active.load(Relaxed) >= MAX_CONNECTIONS {
                    continue;
                }
                active.fetch_add(1, Relaxed);
                let (active, key) = (active.clone(), key.clone());
                let (to_window, wake) = (to_window.clone(), wake.clone());
                std::thread::spawn(move || {
                    serve(stream, &key, &to_window, &*wake);
                    active.fetch_sub(1, Relaxed);
                });
            }
        })?;
    Ok(Link(from_pipe))
}

/// Answers the requests of one connection, a line each, until it ends.
fn serve(
    stream: interprocess::local_socket::Stream,
    key: &Key,
    to_window: &Sender<Ask>,
    wake: &dyn Fn(),
) {
    // Asks the window, and waits for the user.
    let find = |origin: &str| {
        let (reply, answered) = mpsc::channel();
        let ask = Ask {
            origin: origin.to_owned(),
            reply,
        };
        if to_window.send(ask).is_err() {
            return Found::Busy;
        }
        wake();
        answered.recv_timeout(WAIT_TIME).unwrap_or(Found::Declined)
    };
    let mut reader = BufReader::new(stream);
    while let Ok(Some(request)) = read_line(&mut reader) {
        let mut reply = answer(&request, key, &find);
        reply.push(b'\n');
        if reader.get_mut().write_all(&reply).is_err() || reader.get_mut().flush().is_err() {
            break;
        }
    }
}

impl MimiApp {
    /// Takes the requests that have come in: answers those that need no question, and shows the
    /// dialog for one.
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
        let asks: Vec<Ask> = self
            .autofill
            .as_ref()
            .map(|link| link.0.try_iter().collect())
            .unwrap_or_default();
        for ask in asks {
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
                    // Without this, the dialog could wait behind the browser.
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    ctx.request_repaint();
                }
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

    const PING: &[u8] = br#"{"v":1,"id":"1","type":"ping"}"#;

    #[test]
    fn the_real_server_is_trusted_and_answers() {
        let (dir, key) = scratch_key();
        let name = unique();
        let _link = start_named(&name, Key::load(&dir).unwrap(), || {}).unwrap();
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
        let _link = start_named(&name, fake, || {}).unwrap();
        assert!(ask_verified(connect(&name), &real, PING).is_none());
        // And Mimi, starting second, finds the name taken instead of sharing it.
        assert!(start_named(&name, Key::load(&dir_real).unwrap(), || {}).is_err());
        let _ = (
            std::fs::remove_dir_all(dir_real),
            std::fs::remove_dir_all(dir_fake),
        );
    }

    /// Sends a `find` as the pipe's thread would, and returns where the answer will come.
    fn find(app: &mut MimiApp, origin: &str) -> Receiver<Found> {
        let (to_window, from_pipe) = mpsc::channel();
        app.autofill = Some(Link(from_pipe));
        let (reply, answered) = mpsc::channel();
        to_window
            .send(Ask {
                origin: origin.to_owned(),
                reply,
            })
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
        for origin in ["https://www.bank.example", "https://bank.example.evil.test"] {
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
        let mut app = unlocked_app("af-late", &ctx);
        let answered = find(&mut app, "https://bank.example");
        app.poll_autofill(&ctx);
        app.autofill_prompt.as_mut().unwrap().deadline = Instant::now();
        app.poll_autofill(&ctx);
        assert!(matches!(answered.try_recv(), Ok(Found::Declined)));
        assert!(app.autofill_prompt.is_none());
        let _ = std::fs::remove_dir_all(app.folder.path());
    }
}

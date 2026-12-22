//! Printing: the selected secrets are laid out as a web page, which a print window inside Mimi
//! shows and prints (a printer, "Microsoft Print to PDF", ...).
//!
//! The page holds the secrets in plain text, so it is never written to a file or sent to a
//! browser. The window is a WebView2 (the engine Windows has for Edge) that gets the page from
//! memory through a private address that exists only inside the window. Its profile is private
//! and deleted when the window closes, and nothing listens on the network. The window closes after
//! printing, or when the vault is locked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mimi_core::query::{self, Expiry};
use mimi_core::secret::{Kind, Secret, keys};

/// Appends `s` to `out`, as text that cannot be taken for HTML. The page is built in one buffer, so
/// that no copy of a password is left in a piece that is dropped without being wiped.
fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

fn field_into(out: &mut String, label: &str, raw: &str) {
    let text = if raw.trim().is_empty() { "—" } else { raw };
    out.push_str("<div class=\"field\"><span class=\"label\">");
    escape_into(out, label);
    out.push_str("</span><span class=\"value\">");
    escape_into(out, text);
    out.push_str("</span></div>");
}

fn card_into(out: &mut String, title: &str, fields: &[(&str, &str)]) {
    let title = if title.trim().is_empty() {
        "—"
    } else {
        title
    };
    out.push_str("<article class=\"card\"><h2>");
    escape_into(out, title);
    out.push_str("</h2>");
    for (label, value) in fields {
        field_into(out, label, value);
    }
    out.push_str("</article>");
}

const STYLES: &str = "
@page { margin: 12mm; }
html { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
*, *::before, *::after { box-sizing: border-box; }
html, body { margin: 0; padding: 0; width: 100%; background: #fff; }
body { font-family: 'Segoe UI', system-ui, sans-serif; font-size: 11pt; line-height: 1.45; color: #111; }
.cover { text-align: center; padding: 2rem 1rem; page-break-after: always; }
.cover h1 { margin: 0 0 .5rem; font-size: 1.5rem; }
.cover .date { margin: 0 0 1rem; font-size: .9rem; color: #666; }
.cover .warn { margin: 0 auto; font-size: .875rem; color: #c00; font-weight: 600; max-width: 28em; }
.card { border: 1px solid #888; padding: .65rem .85rem; margin: 0 0 1rem; break-inside: avoid; page-break-inside: avoid; }
.card h2 { margin: 0 0 .55rem; padding-bottom: .35rem; border-bottom: 1px solid #ccc; font-size: 1.05rem; word-break: break-word; }
.field { margin: .5rem 0 0; }
.label { display: block; font-size: .68rem; font-weight: 700; text-transform: uppercase; letter-spacing: .04em; color: #444; margin-bottom: .12rem; }
.value { display: block; word-break: break-word; overflow-wrap: break-word; white-space: pre-wrap; }
table { width: 100%; table-layout: fixed; border-collapse: collapse; font-size: .9rem; }
thead { display: table-header-group; }
th, td { border: 1px solid #ccc; padding: .5rem .75rem; text-align: left; vertical-align: top; word-break: break-word; white-space: pre-wrap; }
th:nth-child(1), td:nth-child(1) { width: 26%; }
th { background: #f0f0f0; font-weight: 600; }
";

/// A date of expiry as the page shows it.
fn expiry_text(s: &Secret) -> String {
    match query::expiry(s) {
        Expiry::None => String::new(),
        Expiry::Unreadable => s.text(keys::EXPIRES_ON).to_owned(),
        Expiry::Expired(d) | Expiry::Soon(d) | Expiry::Later(d) => query::medium_date(d),
    }
}

/// The page for these secrets, all of one kind.
pub(crate) fn page(kind: &Kind, secrets: &[&Secret]) -> String {
    let (title, noun) = match kind {
        Kind::Login => ("Logins", "login information"),
        Kind::Note => ("Notes", "notes"),
        Kind::ApiKey => ("API keys", "API keys"),
        Kind::Other(_) => ("Secrets", "secrets"),
    };
    let mut body = String::new();
    match kind {
        Kind::Note => {
            body.push_str("<table><thead><tr><th>Name</th><th>Note</th></tr></thead><tbody>");
            for s in secrets {
                let note = if s.text(keys::NOTE).is_empty() {
                    "—"
                } else {
                    s.text(keys::NOTE)
                };
                body.push_str("<tr><td>");
                escape_into(&mut body, &s.name);
                body.push_str("</td><td>");
                escape_into(&mut body, note);
                body.push_str("</td></tr>");
            }
            body.push_str("</tbody></table>");
        }
        Kind::ApiKey => {
            for s in secrets {
                let expiry = expiry_text(s);
                card_into(
                    &mut body,
                    &s.name,
                    &[
                        ("API key", s.text(keys::KEY)),
                        ("Expiration", &expiry),
                        ("Comments", s.text(keys::COMMENTS)),
                    ],
                );
            }
        }
        _ => {
            for s in secrets {
                card_into(
                    &mut body,
                    &s.name,
                    &[
                        ("URL", s.text(keys::URL)),
                        ("Username", s.text(keys::USERNAME)),
                        ("Password", s.text(keys::PASSWORD)),
                        ("Comments", s.text(keys::COMMENTS)),
                    ],
                );
            }
        }
    }
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><title>Mimi - {title}</title><style>{STYLES}</style></head>\
         <body><div class=\"cover\"><h1>Mimi</h1><p class=\"date\">{}</p>\
         <p class=\"warn\">This document contains confidential {noun}. Do not share it with anyone. \
         Store or destroy it securely.</p></div>{body}\
         <script>window.addEventListener('afterprint', function () {{ document.body.innerHTML = ''; if (window.ipc) {{ window.ipc.postMessage('done'); }} }});window.addEventListener('load', function () {{ setTimeout(function () {{ window.print(); }}, 300); }});</script>\
         </body></html>",
        jiff::ZonedDateTime::now().strftime("%x %X"),
    );
    zeroize::Zeroize::zeroize(&mut body);
    html
}

/// A page being shown in a print window, or finished.
pub(crate) struct Handoff {
    done: Arc<AtomicBool>,
    #[cfg(windows)]
    close: tao::event_loop::EventLoopProxy<()>,
}

#[cfg(windows)]
impl Handoff {
    /// Closes the print window, which drops the page.
    pub(crate) fn cancel(&self) {
        let _ = self.close.send_event(());
    }

    /// Whether the window has closed and the page is gone.
    pub(crate) fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}

/// How long to wait for the print window to come up.
#[cfg(windows)]
const START_TIME: std::time::Duration = std::time::Duration::from_secs(20);

/// Shows the page in a window of its own, which prints it. The window is a WebView2 (the engine
/// Windows already has for Edge) inside Mimi: the page goes to it from memory, with no address
/// and no browser, and its profile is private and deleted when the window closes.
#[cfg(windows)]
pub(crate) fn open(html: String) -> Result<Handoff, String> {
    use std::sync::mpsc;

    let page = Arc::new(Mutex::new(Some(html.into_bytes())));
    let done = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (thread_page, thread_done) = (page, done.clone());
    std::thread::Builder::new()
        .name("mimi-print".into())
        .spawn(move || {
            let result = window::run(&thread_page, &tx);
            // Whatever was not handed over is wiped.
            if let Ok(mut p) = thread_page.lock()
                && let Some(mut text) = p.take()
            {
                zeroize::Zeroize::zeroize(&mut text);
            }
            if let Err(e) = result {
                let _ = tx.send(Err(e));
            }
            thread_done.store(true, Ordering::Relaxed);
        })
        .map_err(|e| e.to_string())?;
    match rx.recv_timeout(START_TIME) {
        Ok(Ok(close)) => Ok(Handoff { done, close }),
        Ok(Err(e)) => Err(format!("Could not open the print window: {e}")),
        Err(_) => Err("The print window did not start.".to_owned()),
    }
}

#[cfg(not(windows))]
impl Handoff {
    pub(crate) fn cancel(&self) {}

    pub(crate) fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}

#[cfg(not(windows))]
pub(crate) fn open(mut html: String) -> Result<Handoff, String> {
    zeroize::Zeroize::zeroize(&mut html);
    Err("Printing is only available on Windows.".to_owned())
}

#[cfg(windows)]
mod window {
    use std::borrow::Cow;
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};

    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::platform::windows::EventLoopBuilderExtWindows;
    use tao::window::WindowBuilder;
    use wry::WebContext;
    use wry::WebViewBuilder;
    use wry::http::{Response, header::CONTENT_TYPE};

    /// The one address the window may show (answered from memory, never from the network).
    const ADDRESS: &str = "http://mimi.localhost/page";

    /// Runs the print window until it closes. Sends the way to close it once it is up.
    pub(super) fn run(
        page: &Arc<Mutex<Option<Vec<u8>>>>,
        started: &Sender<Result<EventLoopProxy<()>, String>>,
    ) -> Result<(), String> {
        let mut events = EventLoopBuilder::<()>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new()
            .with_title("Mimi - Print")
            .with_inner_size(LogicalSize::new(900.0, 700.0))
            .build(&events)
            .map_err(|e| e.to_string())?;
        let proxy = events.create_proxy();
        let profile = std::env::temp_dir().join(format!("mimi-print-{}", uuid::Uuid::new_v4()));
        let mut context = WebContext::new(Some(profile.clone()));
        let served = page.clone();
        let closer = proxy.clone();
        let built = WebViewBuilder::new_with_web_context(&mut context)
            .with_incognito(true)
            .with_custom_protocol("mimi".into(), move |_, _| {
                // The page is given once.
                let body = served.lock().ok().and_then(|mut p| p.take());
                let status = if body.is_some() { 200 } else { 404 };
                Response::builder()
                    .status(status)
                    .header(CONTENT_TYPE, "text/html; charset=utf-8")
                    .body(Cow::Owned(body.unwrap_or_default()))
                    .unwrap_or_default()
            })
            .with_navigation_handler(|url| url == ADDRESS)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |_| {
                let _ = closer.send_event(());
            })
            .with_url(ADDRESS)
            .build(&window);
        let webview = match built {
            Ok(w) => w,
            Err(e) => {
                drop(context);
                let _ = std::fs::remove_dir_all(&profile);
                return Err(e.to_string());
            }
        };
        let _ = started.send(Ok(proxy));
        events.run_return(move |event, _, flow| {
            *flow = ControlFlow::Wait;
            let _keep = (&window, &webview);
            if matches!(
                event,
                Event::UserEvent(())
                    | Event::WindowEvent {
                        event: WindowEvent::CloseRequested,
                        ..
                    }
            ) {
                *flow = ControlFlow::Exit;
            }
        });
        drop(context);
        // The engine lets go of its folder a moment after the window closes.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&profile).is_ok() || !profile.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mimi_core::secret::Fields;

    #[test]
    fn what_is_printed_is_escaped() {
        let s = Secret::new(
            Kind::Login,
            "<b>Bank</b>",
            &Fields {
                password: "a&b<script>".into(),
                ..Fields::default()
            },
        );
        let html = page(&Kind::Login, &[&s]);
        assert!(html.contains("&lt;b&gt;Bank&lt;/b&gt;"));
        assert!(html.contains("a&amp;b&lt;script&gt;"));
        assert!(!html.contains("<b>Bank"));
        assert!(html.contains("confidential login information"));
    }

    #[test]
    fn empty_fields_print_as_a_dash() {
        let s = Secret::new(Kind::Note, "N", &Fields::default());
        assert!(page(&Kind::Note, &[&s]).contains("<td>—</td>"));
    }

    #[test]
    fn the_page_markup_is_what_it_always_was() {
        let login = Secret::new(
            Kind::Login,
            "Bank <1>",
            &Fields {
                url: "https://x".into(),
                username: "me".into(),
                password: "p&q".into(),
                comments: String::new(),
                ..Fields::default()
            },
        );
        let html = page(&Kind::Login, &[&login]);
        assert!(html.contains(
            "<article class=\"card\"><h2>Bank &lt;1&gt;</h2>\
             <div class=\"field\"><span class=\"label\">URL</span><span class=\"value\">https://x</span></div>\
             <div class=\"field\"><span class=\"label\">Username</span><span class=\"value\">me</span></div>\
             <div class=\"field\"><span class=\"label\">Password</span><span class=\"value\">p&amp;q</span></div>\
             <div class=\"field\"><span class=\"label\">Comments</span><span class=\"value\">—</span></div>\
             </article>"
        ));

        let note = Secret::new(
            Kind::Note,
            "Wifi",
            &Fields {
                note: "a\"b".into(),
                ..Fields::default()
            },
        );
        let empty = Secret::new(Kind::Note, "Empty", &Fields::default());
        let html = page(&Kind::Note, &[&note, &empty]);
        assert!(html.contains(
            "<table><thead><tr><th>Name</th><th>Note</th></tr></thead><tbody>\
             <tr><td>Wifi</td><td>a&quot;b</td></tr>\
             <tr><td>Empty</td><td>—</td></tr></tbody></table>"
        ));

        let key = Secret::new(
            Kind::ApiKey,
            "",
            &Fields {
                key: "k-1".into(),
                expires_on: "not a date".into(),
                ..Fields::default()
            },
        );
        let html = page(&Kind::ApiKey, &[&key]);
        assert!(html.contains(
            "<article class=\"card\"><h2>—</h2>\
             <div class=\"field\"><span class=\"label\">API key</span><span class=\"value\">k-1</span></div>\
             <div class=\"field\"><span class=\"label\">Expiration</span><span class=\"value\">not a date</span></div>\
             <div class=\"field\"><span class=\"label\">Comments</span><span class=\"value\">—</span></div>\
             </article>"
        ));
    }

    /// Opens the print window with a page that closes it from its own script, which shows that the
    /// page arrived from memory and could talk back. Run by hand:
    /// `cargo test -p mimi-app -- --ignored print_window`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs WebView2 and opens a window"]
    fn print_window_gets_the_page_and_closes() {
        let job = open(
            "<html><body><script>window.ipc.postMessage('done');</script></body></html>".to_owned(),
        )
        .unwrap();
        for _ in 0..200 {
            if job.finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(job.finished(), "the page ran and closed the window");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "needs WebView2 and opens a window"]
    fn print_window_closes_when_cancelled() {
        let job = open("<p>secret</p>".to_owned()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert!(!job.finished());
        job.cancel();
        for _ in 0..200 {
            if job.finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(job.finished());
    }
}

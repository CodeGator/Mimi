//! Printing: the selected secrets are laid out as a web page, which the default browser shows and
//! prints (a printer, "Microsoft Print to PDF", ...).
//!
//! The page holds the secrets in plain text, so it is never written to a file. Mimi serves it
//! once, from a throwaway address that only this computer can reach and that has a long random
//! name, and then stops: nothing is left on disk for anything to find, and a second request, or a
//! wrong name, gets nothing. If the browser has not asked within a minute, or the vault is locked
//! first, the page is dropped.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
         <script>window.addEventListener('afterprint', function () {{ document.body.innerHTML = '<p style=\"font:16px sans-serif;padding:2em\">Printed. The secrets have been removed from this page: you can close this tab.</p>'; }});window.addEventListener('load', function () {{ setTimeout(function () {{ window.print(); }}, 300); }});</script>\
         </body></html>",
        jiff::ZonedDateTime::now().strftime("%x %X"),
    );
    zeroize::Zeroize::zeroize(&mut body);
    html
}

/// How long the page waits for the browser to ask for it.
const WAIT: Duration = Duration::from_secs(60);

/// A page waiting for the browser, or already handed over.
pub(crate) struct Handoff {
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Handoff {
    /// Drops the page if it has not been handed over yet.
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Whether the page was handed over, or given up.
    pub(crate) fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }
}

/// Wrong requests allowed before the page is dropped: only someone probing makes them.
const MAX_BAD_REQUESTS: usize = 5;
/// Connections handled at once.
const MAX_CONNECTIONS: usize = 16;
/// How long a connection has to send its whole request, however it spaces the bytes.
const REQUEST_TIME: Duration = Duration::from_secs(5);

/// What the threads that answer share.
struct Shared {
    /// The page, until it is handed over or dropped.
    page: Mutex<Option<String>>,
    /// The path that gets it, and the host name it must be asked for under.
    path: String,
    host: String,
    /// The time a request may take to arrive.
    request_time: Duration,
    /// Requests for anything else, and connections being handled.
    bad: AtomicUsize,
    active: AtomicUsize,
    /// Set to drop the page.
    cancel: Arc<AtomicBool>,
}

/// Whether two texts are equal, in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Serves `html` once, and returns the address to open and the handle to the wait.
fn serve(html: String) -> Result<(String, Handoff), String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let name = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let url = format!("http://127.0.0.1:{port}/{name}");
    let (cancel, done) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let handoff = Handoff {
        cancel: cancel.clone(),
        done: done.clone(),
    };
    let shared = Arc::new(Shared {
        page: Mutex::new(Some(html)),
        path: format!("/{name}"),
        host: format!("127.0.0.1:{port}"),
        request_time: REQUEST_TIME,
        bad: AtomicUsize::new(0),
        active: AtomicUsize::new(0),
        cancel,
    });
    std::thread::Builder::new()
        .name("mimi-print".into())
        .spawn(move || {
            let deadline = Instant::now() + WAIT;
            while Instant::now() < deadline && !shared.cancel.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) if shared.active.load(Ordering::Relaxed) < MAX_CONNECTIONS => {
                        shared.active.fetch_add(1, Ordering::Relaxed);
                        let shared = shared.clone();
                        // A browser may open a connection it never uses: each gets a thread.
                        std::thread::spawn(move || {
                            answer(stream, &shared);
                            shared.active.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    // Too many at once: this one is dropped unanswered.
                    Ok(_) => {}
                    Err(_) => std::thread::sleep(Duration::from_millis(25)),
                }
                if shared.page.lock().map_or(true, |p| p.is_none()) {
                    break;
                }
            }
            // Whatever was not handed over is wiped.
            if let Ok(mut p) = shared.page.lock()
                && let Some(mut text) = p.take()
            {
                zeroize::Zeroize::zeroize(&mut text);
            }
            done.store(true, Ordering::Relaxed);
        })
        .map_err(|e| e.to_string())?;
    Ok((url, handoff))
}

/// Answers one request: the page for its name, once; nothing for anything else.
fn answer(mut stream: TcpStream, shared: &Shared) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(shared.request_time));
    // The whole request must arrive in this time, however slowly it is dripped.
    let end = Instant::now() + shared.request_time;
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while head.len() < 8192 && !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    // A connection that sent nothing (a browser warming up) is not a request.
    if head.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let right_host = lines.any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("host") && same(v.trim().as_bytes(), shared.host.as_bytes())
        })
    });
    let asked = first
        .strip_prefix("GET ")
        .and_then(|r| r.split(' ').next())
        .unwrap_or_default();
    let wanted = same(asked.as_bytes(), shared.path.as_bytes()) && right_host;
    let body = if wanted {
        shared.page.lock().ok().and_then(|mut p| p.take())
    } else {
        None
    };
    let Some(mut body) = body else {
        // Asking for anything else, or twice, is what a prober does: a few tries and the page is
        // dropped.
        if shared.bad.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_BAD_REQUESTS {
            shared.cancel.store(true, Ordering::Relaxed);
        }
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
         X-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
    zeroize::Zeroize::zeroize(&mut body);
}

/// Hands the page to the default browser, through a one-time local address.
pub(crate) fn open(html: String) -> Result<Handoff, String> {
    let (url, handoff) = serve(html)?;
    if let Err(e) = webbrowser::open(&url) {
        handoff.cancel();
        return Err(format!("Could not open the browser to print: {e}"));
    }
    Ok(handoff)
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

    fn get(url: &str, host_override: Option<&str>) -> (String, String) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut stream = TcpStream::connect(host).unwrap();
        let host = host_override.unwrap_or(host);
        write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        let (head, body) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
        (
            head.lines().next().unwrap_or_default().to_owned(),
            body.to_owned(),
        )
    }

    #[test]
    fn the_page_is_served_once_and_only_to_its_own_address() {
        let (url, handoff) = serve("<p>secret</p>".to_owned()).unwrap();
        let wrong = url.rsplit_once('/').unwrap().0.to_owned() + "/nope";
        assert!(get(&wrong, None).0.contains("404"));
        assert!(
            get(&url, Some("evil.example")).0.contains("404"),
            "another host name is refused"
        );
        let (status, body) = get(&url, None);
        assert!(status.contains("200"));
        assert_eq!(body, "<p>secret</p>");
        // Handed over: the server stops, and nothing more is given.
        for _ in 0..100 {
            if handoff.finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(handoff.finished());
        assert!(
            TcpStream::connect(
                url.rsplit_once('/')
                    .unwrap()
                    .0
                    .trim_start_matches("http://")
            )
            .is_err()
        );
    }

    #[test]
    fn a_request_dripped_slowly_is_cut_off() {
        let (a, b) = {
            let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
            (c, l.accept().unwrap().0)
        };
        let shared = Shared {
            page: Mutex::new(Some("<p>secret</p>".to_owned())),
            path: "/x".into(),
            host: "h".into(),
            request_time: Duration::from_millis(300),
            bad: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            cancel: Arc::new(AtomicBool::new(false)),
        };
        // A client that sends a byte every 100 ms and never finishes the request.
        let dripper = std::thread::spawn(move || {
            let mut a = a;
            for _ in 0..40 {
                if a.write_all(b"G").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let started = Instant::now();
        answer(b, &shared);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "it kept waiting"
        );
        assert!(
            shared.page.lock().unwrap().is_some(),
            "nothing was handed over"
        );
        dripper.join().unwrap();
    }

    #[test]
    fn a_cancelled_page_is_dropped() {
        let (_url, handoff) = serve("<p>secret</p>".to_owned()).unwrap();
        handoff.cancel();
        for _ in 0..100 {
            if handoff.finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(handoff.finished());
    }

    #[test]
    fn probing_drops_the_page() {
        let (url, handoff) = serve("<p>secret</p>".to_owned()).unwrap();
        let wrong = url.rsplit_once('/').unwrap().0.to_owned() + "/guess";
        for _ in 0..MAX_BAD_REQUESTS {
            assert!(get(&wrong, None).0.contains("404"));
        }
        for _ in 0..100 {
            if handoff.finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(handoff.finished(), "the page was dropped");
    }

    /// Fetches the page with a real browser (Edge, headless) and checks that it arrives whole and
    /// only once. Run by hand: `cargo test -p mimi-app -- --ignored real_browser`.
    #[test]
    #[ignore = "needs Microsoft Edge"]
    fn real_browser_gets_the_page_once() {
        let edge =
            std::path::Path::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        if !edge.exists() {
            return;
        }
        let secret = Secret::new(
            Kind::Login,
            "Bank <b>",
            &mimi_core::secret::Fields {
                password: "hunter2-real-browser".into(),
                ..Default::default()
            },
        );
        let (url, handoff) = serve(page(&Kind::Login, &[&secret])).unwrap();
        let profile = std::env::temp_dir().join(format!("mimi-edge-test-{}", uuid::Uuid::new_v4()));
        let out = std::process::Command::new(edge)
            .arg("--headless=new")
            .arg("--disable-gpu")
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("--dump-dom")
            .arg(&url)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&profile);
        let dom = String::from_utf8_lossy(&out.stdout);
        assert!(
            dom.contains("hunter2-real-browser"),
            "the page reached the browser"
        );
        assert!(dom.contains("Bank &lt;b&gt;"), "and was escaped");
        for _ in 0..100 {
            if handoff.finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            handoff.finished(),
            "the server stopped once it had served the page"
        );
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
}

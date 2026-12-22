//! What the browser extension, its helper (`mimi-host`) and Mimi say to each other.
//!
//! The browser speaks "native messaging" to the helper: each message is a 4-byte length (in the
//! machine's byte order) followed by that many bytes of JSON. The helper passes each message to Mimi
//! over a named pipe as one line of JSON, and gives Mimi's one-line answer back to the browser. This
//! module holds the framing and the messages, so that both ends agree and both can be tested.
//!
//! The messages are `ping`, `hello` and `find` (see `docs/autofill.md`). `find` is the only one that
//! can carry a secret, and what answers it is the caller's: [`answer`] is given a function that
//! decides, so that the vault, the matching and the user's confirmation stay in the app.
//!
//! Pipe names are shared by the whole computer, and anyone can list them, so another program could
//! make Mimi's pipe first and answer the helper itself. Mimi therefore keeps a random key in a file
//! only this user can read, and the helper starts each connection with `hello`: it sends a fresh
//! nonce and the server must answer with the HMAC of it under that key. A server that cannot is
//! not Mimi, and the helper tells it nothing. (A program running as this same user can read the key;
//! that is outside what this protects against.)

use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub use crate::pairing::PairError;

/// The longest message accepted either way. Anything longer is refused, not read.
pub const MAX_MESSAGE: usize = 64 * 1024;

/// The file holding the key, in [`key_dir`].
pub const KEY_FILE: &str = "autofill.key";
/// A variable that overrides [`key_dir`] (for tests, and a scratch run).
pub const KEY_DIR_VAR: &str = "MIMI_AUTOFILL_KEY_DIR";
/// What the server's proof covers, so that the key is not used for anything else.
const PROOF_LABEL: &[u8] = b"mimi-autofill server proof v1";
/// Bytes in the key and in a nonce.
const KEY_LEN: usize = 32;

/// The name of Mimi's pipe for this user. Pipe names are shared by the whole computer, so the user
/// is part of it.
pub fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(40)
        .collect();
    format!("mimi-autofill-{user}")
}

/// The folder for the key: the one named by [`KEY_DIR_VAR`], or Mimi's own folder
/// (`%APPDATA%\Mimi`), which both Mimi and the helper find the same way whatever `--data` says.
pub fn key_dir() -> Option<PathBuf> {
    match std::env::var_os(KEY_DIR_VAR) {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => crate::config::AppFolder::standard().map(|f| f.path().to_path_buf()),
    }
}

/// The secret that shows a server is Mimi.
pub struct Key(Zeroizing<[u8; KEY_LEN]>);

impl Key {
    /// The key in `dir`, or `None` if there is none (or it is not a key).
    pub fn load(dir: &Path) -> Option<Key> {
        let bytes = Zeroizing::new(std::fs::read(dir.join(KEY_FILE)).ok()?);
        let key: [u8; KEY_LEN] = bytes.as_slice().try_into().ok()?;
        Some(Key(Zeroizing::new(key)))
    }

    /// The key in `dir`, made (and written) if there is none.
    ///
    /// # Errors
    ///
    /// If the folder or file cannot be written.
    pub fn load_or_create(dir: &Path) -> io::Result<Key> {
        if let Some(key) = Key::load(dir) {
            return Ok(key);
        }
        std::fs::create_dir_all(dir)?;
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        rand::rng().fill_bytes(key.as_mut_slice());
        crate::atomic::write(&dir.join(KEY_FILE), key.as_slice())?;
        Ok(Key(key))
    }

    /// A key from bytes, for tests.
    #[cfg(test)]
    fn from_bytes(bytes: [u8; KEY_LEN]) -> Key {
        Key(Zeroizing::new(bytes))
    }

    /// The proof that the holder of this key saw `nonce`.
    fn proof(&self, nonce: &[u8]) -> Vec<u8> {
        // HMAC accepts a key of any length, so this cannot fail.
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(self.0.as_slice())
            .expect("HMAC takes any key length");
        mac.update(PROOF_LABEL);
        mac.update(nonce);
        mac.finalize().into_bytes().to_vec()
    }

    /// Whether `proof` is the right one for `nonce`, in a time that does not depend on where it
    /// differs.
    pub fn accepts(&self, nonce: &[u8], proof: &[u8]) -> bool {
        bool::from(self.proof(nonce).ct_eq(proof))
    }
}

/// A fresh nonce: its text, to send in `hello`, and its bytes, to check the proof against.
pub fn new_nonce() -> (String, [u8; KEY_LEN]) {
    let mut nonce = [0u8; KEY_LEN];
    rand::rng().fill_bytes(&mut nonce);
    (hex(&nonce), nonce)
}

/// The `hello` request for a nonce's text.
pub fn hello_request(nonce_text: &str) -> Vec<u8> {
    format!(r#"{{"v":1,"id":"hello","type":"hello","nonce":"{nonce_text}"}}"#).into_bytes()
}

/// The proof in a server's answer to `hello`, if that is what the answer is.
pub fn proof_in(answer: &[u8]) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Reply {
        status: String,
        proof: Option<String>,
    }
    let reply: Reply = serde_json::from_slice(answer).ok()?;
    if reply.status != "ok" {
        return None;
    }
    unhex(&reply.proof?)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// Reads one native-messaging frame, or `None` at the end of the input.
///
/// # Errors
///
/// If the input fails, ends in the middle of a frame, or the frame is longer than [`MAX_MESSAGE`].
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read(&mut len[..1])? {
        0 => return Ok(None),
        _ => r.read_exact(&mut len[1..])?,
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Writes one native-messaging frame.
///
/// # Errors
///
/// If the output fails or the message is longer than [`MAX_MESSAGE`].
pub fn write_frame(w: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len())
        .ok()
        .filter(|&n| n as usize <= MAX_MESSAGE)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "message too long"))?;
    w.write_all(&len.to_ne_bytes())?;
    w.write_all(body)?;
    w.flush()
}

/// Reads one line (without its end), or `None` at the end of the input. A line longer than
/// [`MAX_MESSAGE`] is an error: it is not read to its end.
///
/// # Errors
///
/// If the input fails or the line is too long.
pub fn read_line(r: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = r
        .by_ref()
        .take(MAX_MESSAGE as u64 + 1)
        .read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    } else if line.len() > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    Ok(Some(line))
}

/// Asks a server one question over `stream`, but only after it has shown that it holds `key`.
///
/// This is the helper's side. The request is not sent to a server that cannot prove it is Mimi, so
/// a program that made the pipe first learns nothing. `None` if the proof fails or anything else
/// goes wrong.
pub fn ask_verified<S: Read + Write>(
    stream: S,
    key: &Key,
    request: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let mut stream = io::BufReader::new(stream);
    let (text, nonce) = new_nonce();
    send_line(stream.get_mut(), &hello_request(&text))?;
    let proof = proof_in(&read_line(&mut stream).ok()??)?;
    if !key.accepts(&nonce, &proof) {
        return None;
    }
    send_line(stream.get_mut(), request)?;
    read_line(&mut stream).ok()?.map(Zeroizing::new)
}

/// Sends one line, taking out any line breaks the message holds.
fn send_line(w: &mut impl Write, message: &[u8]) -> Option<()> {
    let mut line: Vec<u8> = message
        .iter()
        .copied()
        .filter(|&b| b != b'\n' && b != b'\r')
        .collect();
    line.push(b'\n');
    w.write_all(&line).ok()?;
    w.flush().ok()
}

/// What the extension asks.
#[derive(Debug, Deserialize)]
struct Request {
    /// The protocol version; only 1 exists.
    v: u32,
    /// Echoed back, so that the extension can match answers to requests.
    id: String,
    #[serde(rename = "type")]
    kind: String,
    /// For `hello`: the helper's nonce, in hex.
    nonce: Option<String>,
    /// For `find`: the origin of the page, such as `https://example.com`.
    origin: Option<String>,
    /// For `find`: the secret the browser was given when it paired.
    secret: Option<String>,
    /// For `pair`: the code Mimi shows, and a name for the browser.
    code: Option<String>,
    name: Option<String>,
}

/// A login to give the browser.
pub struct Login {
    /// The user name.
    pub username: Zeroizing<String>,
    /// The password.
    pub password: Zeroizing<String>,
}

/// What decides the requests that [`answer`] cannot: the app's side of the protocol.
pub trait Handler {
    /// A login for the origin (already checked with [`valid_origin`]), asking the user.
    fn find(&self, origin: &str) -> Found;
    /// Whether `secret` belongs to a browser that has been paired.
    fn paired(&self, secret: &str) -> bool;
    /// Pairs a browser that shows the code on Mimi's screen: the secret it is to keep, or why not.
    ///
    /// # Errors
    ///
    /// [`PairError`] if no pairing is open, or the code is wrong.
    fn pair(&self, code: &str, name: &str) -> Result<Zeroizing<String>, PairError>;
}

/// What a `find` found out.
pub enum Found {
    /// The login to give, which the user has confirmed.
    Login(Login),
    /// Nothing in the vault is for this site.
    NoMatch,
    /// The vault is locked.
    Locked,
    /// The user said no, or did not answer in time.
    Declined,
    /// Another request is being decided.
    Busy,
    /// The browser is not paired (or its pairing was revoked).
    NotPaired,
}

/// The `scheme` and host (lower case, no port) of an address or an origin. A saved login's address
/// may have no scheme (`example.com/login`), which counts as `https`. `None` for anything with a
/// user name, or with characters a host name does not have.
fn scheme_and_host(address: &str) -> Option<(&'static str, String)> {
    let address = address.trim();
    let (scheme, rest) = match address.split_once("://") {
        Some((s, r)) if s.eq_ignore_ascii_case("https") => ("https", r),
        Some((s, r)) if s.eq_ignore_ascii_case("http") => ("http", r),
        Some(_) => return None,
        None => ("https", address),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return None,
        None => authority,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let ok = !host.is_empty()
        && !host.starts_with(['.', '-'])
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    ok.then_some((scheme, host))
}

/// A host without a leading `www.` (when something with a dot is left), so `www.example.com` and
/// `example.com` count as one site.
fn without_www(host: &str) -> &str {
    match host.strip_prefix("www.") {
        Some(rest) if rest.contains('.') => rest,
        _ => host,
    }
}

/// Whether a saved login's address is for the page at `origin`: the same host, apart from a leading
/// `www.`. Any other subdomain, a parent domain or a lookalike is a different site. The scheme of the
/// saved address is not compared (an old `http://` address still fits the site's `https` page); the
/// page itself must be `https`, or `http` on `localhost` / `127.0.0.1` (see [`valid_origin`]). (No
/// public-suffix list.)
pub fn login_matches(origin: &str, login_url: &str) -> bool {
    if !valid_origin(origin) {
        return false;
    }
    let (Some((_, host)), Some((_, login_host))) =
        (scheme_and_host(origin), scheme_and_host(login_url))
    else {
        return false;
    };
    without_www(&host) == without_www(&login_host)
}

/// Whether `origin` is one a login may be asked for: `https://host[:port]`, or `http://localhost` (or
/// `127.0.0.1`) while developing. Only the origin: no path, user name or query, so that nothing the
/// page puts in an address can pass for a different site.
pub fn valid_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let port_ok =
        port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    let local = matches!(host, "localhost" | "127.0.0.1");
    host_ok && port_ok && (scheme == "https" || (scheme == "http" && local))
}

/// What Mimi answers.
#[derive(Debug, Serialize)]
struct Answer<'a> {
    v: u32,
    id: &'a str,
    status: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    mimi: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proof: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    username: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    password: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret: Option<&'a str>,
}

impl<'a> Answer<'a> {
    fn new(id: &'a str, status: &'a str) -> Self {
        Answer {
            v: 1,
            id,
            status,
            mimi: None,
            proof: None,
            username: None,
            password: None,
            secret: None,
        }
    }
}

/// Mimi's answer to one request, as JSON (which holds a password, so it is wiped when dropped).
/// The handler is asked for a login (`find`) only for a paired browser and an origin that is
/// [`valid_origin`]; and to pair a browser with the code it was shown. Never fails: a request that cannot be understood gets an `error`
/// answer, which says nothing about why.
pub fn answer(request: &[u8], key: &Key, handler: &dyn Handler) -> Zeroizing<Vec<u8>> {
    let parsed: Option<Request> = serde_json::from_slice(request).ok();
    let found: Found;
    let paired_secret: Option<Zeroizing<String>>;
    let answer = match &parsed {
        Some(r) if r.v == 1 && r.id.len() <= 64 => match r.kind.as_str() {
            "ping" => Answer {
                mimi: Some(env!("CARGO_PKG_VERSION")),
                ..Answer::new(&r.id, "ok")
            },
            "hello" => match r.nonce.as_deref().and_then(unhex) {
                Some(nonce) if nonce.len() == KEY_LEN => Answer {
                    proof: Some(hex(&key.proof(&nonce))),
                    ..Answer::new(&r.id, "ok")
                },
                _ => Answer::new("", "error"),
            },
            "pair" => match (r.code.as_deref(), r.name.as_deref()) {
                (Some(code), Some(name)) if code.len() <= 16 && name.len() <= 200 => {
                    match handler.pair(code, name) {
                        Ok(secret) => {
                            paired_secret = Some(secret);
                            Answer {
                                secret: paired_secret.as_ref().map(|s| s.as_str()),
                                ..Answer::new(&r.id, "ok")
                            }
                        }
                        Err(PairError::NotOpen) => Answer::new(&r.id, "pairing_closed"),
                        Err(PairError::Wrong) => Answer::new(&r.id, "wrong_code"),
                    }
                }
                _ => Answer::new("", "error"),
            },
            "find" => match r.origin.as_deref().filter(|o| valid_origin(o)) {
                None => Answer::new(&r.id, "error"),
                Some(_)
                    if !r
                        .secret
                        .as_deref()
                        .is_some_and(|s| s.len() <= 128 && handler.paired(s)) =>
                {
                    Answer::new(&r.id, "not_paired")
                }
                Some(origin) => {
                    found = handler.find(origin);
                    match &found {
                        Found::Login(login) => Answer {
                            username: Some(login.username.as_str()),
                            password: Some(login.password.as_str()),
                            ..Answer::new(&r.id, "ok")
                        },
                        Found::NoMatch => Answer::new(&r.id, "no_match"),
                        Found::Locked => Answer::new(&r.id, "locked"),
                        Found::Declined => Answer::new(&r.id, "declined"),
                        Found::Busy => Answer::new(&r.id, "busy"),
                        Found::NotPaired => Answer::new(&r.id, "not_paired"),
                    }
                }
            },
            _ => Answer::new("", "error"),
        },
        _ => Answer::new("", "error"),
    };
    // Room for the whole answer at once, so that the buffer is not grown by copying a password.
    let mut out = Zeroizing::new(Vec::with_capacity(1024));
    if serde_json::to_writer(&mut *out, &answer).is_err() {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_login(_: &str) -> Found {
        Found::NoMatch
    }

    /// A handler for the tests: `find` is the given function; a browser is paired if `paired`; the
    /// pairing code is `123456`.
    struct Fake<'a> {
        find: &'a dyn Fn(&str) -> Found,
        paired: bool,
    }

    impl<'a> Fake<'a> {
        fn new(find: &'a dyn Fn(&str) -> Found, paired: bool) -> Self {
            Self { find, paired }
        }
    }

    impl Handler for Fake<'_> {
        fn find(&self, origin: &str) -> Found {
            (self.find)(origin)
        }

        fn paired(&self, secret: &str) -> bool {
            self.paired && secret == "the-secret"
        }

        fn pair(&self, code: &str, _name: &str) -> Result<Zeroizing<String>, PairError> {
            if code == "123456" {
                Ok(Zeroizing::new("the-secret".into()))
            } else {
                Err(PairError::Wrong)
            }
        }
    }

    #[test]
    fn frames_round_trip_and_end_cleanly() {
        let mut wire = Vec::new();
        write_frame(&mut wire, b"{\"a\":1}").unwrap();
        write_frame(&mut wire, b"").unwrap();
        let mut r = wire.as_slice();
        assert_eq!(read_frame(&mut r).unwrap().unwrap(), b"{\"a\":1}");
        assert_eq!(read_frame(&mut r).unwrap().unwrap(), b"");
        assert!(read_frame(&mut r).unwrap().is_none());
    }

    #[test]
    fn a_long_or_cut_frame_is_refused() {
        let long = ((MAX_MESSAGE + 1) as u32).to_ne_bytes();
        assert!(read_frame(&mut long.as_slice()).is_err());
        let mut cut = 10u32.to_ne_bytes().to_vec();
        cut.extend_from_slice(b"abc");
        assert!(read_frame(&mut cut.as_slice()).is_err());
        assert!(write_frame(&mut Vec::new(), &vec![0; MAX_MESSAGE + 1]).is_err());
    }

    #[test]
    fn lines_are_read_one_at_a_time_and_capped() {
        let mut r = io::BufReader::new(&b"one\r\ntwo\n"[..]);
        assert_eq!(read_line(&mut r).unwrap().unwrap(), b"one");
        assert_eq!(read_line(&mut r).unwrap().unwrap(), b"two");
        assert!(read_line(&mut r).unwrap().is_none());
        let long = vec![b'x'; MAX_MESSAGE + 10];
        assert!(read_line(&mut io::BufReader::new(long.as_slice())).is_err());
    }

    #[test]
    fn ping_is_answered_and_nothing_else() {
        let key = Key::from_bytes([7; KEY_LEN]);
        let ok = String::from_utf8(
            answer(
                br#"{"v":1,"id":"7","type":"ping"}"#,
                &key,
                &Fake::new(&no_login, true),
            )
            .to_vec(),
        )
        .unwrap();
        assert!(ok.contains("\"status\":\"ok\"") && ok.contains("\"id\":\"7\""));
        for bad in [
            &br#"{"v":2,"id":"7","type":"ping"}"#[..],
            br#"{"v":1,"id":"7","type":"find"}"#,
            b"not json",
            b"",
        ] {
            let a =
                String::from_utf8(answer(bad, &key, &Fake::new(&no_login, true)).to_vec()).unwrap();
            assert!(a.contains("\"status\":\"error\""), "{a}");
        }
    }

    #[test]
    fn only_the_holder_of_the_key_can_answer_hello() {
        let real = Key::from_bytes([1; KEY_LEN]);
        let impostor = Key::from_bytes([2; KEY_LEN]);
        let (text, nonce) = new_nonce();
        let ask = hello_request(&text);
        let right = proof_in(&answer(&ask, &real, &Fake::new(&no_login, true))).unwrap();
        assert!(real.accepts(&nonce, &right));
        let wrong = proof_in(&answer(&ask, &impostor, &Fake::new(&no_login, true))).unwrap();
        assert!(!real.accepts(&nonce, &wrong), "another key is refused");
        // A proof for one nonce does not do for another, so an old answer cannot be replayed.
        let (_, other) = new_nonce();
        assert!(!real.accepts(&other, &right));
        // An answer that is not a proof is not one.
        assert!(proof_in(br#"{"status":"error"}"#).is_none());
        assert!(proof_in(br#"{"status":"ok","proof":"zz"}"#).is_none());
        assert!(proof_in(b"junk").is_none());
        assert!(!real.accepts(&nonce, b""));
        // A malformed nonce is an error, not a proof.
        let bad = br#"{"v":1,"id":"h","type":"hello","nonce":"abcd"}"#;
        assert!(proof_in(&answer(bad, &real, &Fake::new(&no_login, true))).is_none());
    }

    #[test]
    fn the_key_is_made_once_and_read_back() {
        let dir = std::env::temp_dir().join(format!("mimi-key-{}", uuid::Uuid::new_v4()));
        assert!(Key::load(&dir).is_none());
        let a = Key::load_or_create(&dir).unwrap();
        let b = Key::load_or_create(&dir).unwrap();
        assert_eq!(a.0.as_slice(), b.0.as_slice());
        std::fs::write(dir.join(KEY_FILE), b"short").unwrap();
        assert!(
            Key::load(&dir).is_none(),
            "a file that is not a key is not one"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server that answers from a script, one line each, and keeps what it was sent.
    struct Script {
        replies: io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.replies.read(buf)
        }
    }

    impl Write for Script {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_server_that_cannot_prove_itself_is_told_nothing() {
        let key = Key::from_bytes([1; KEY_LEN]);
        // Whatever the nonce, this server answers `ok` with a made-up proof.
        let fake = Script {
            replies: io::Cursor::new(
                format!("{{\"status\":\"ok\",\"proof\":\"{}\"}}\n", "ab".repeat(32)).into_bytes(),
            ),
            sent: Vec::new(),
        };
        let mut seen = Vec::new();
        struct Spy<'a>(Script, &'a mut Vec<u8>);
        impl Read for Spy<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0.read(buf)
            }
        }
        impl Write for Spy<'_> {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.1.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let got = ask_verified(
            Spy(fake, &mut seen),
            &key,
            br#"{"v":1,"id":"1","type":"find","origin":"https://secret.example"}"#,
        );
        assert!(got.is_none());
        let seen = String::from_utf8(seen).unwrap();
        assert!(seen.contains("\"type\":\"hello\""));
        assert!(
            !seen.contains("secret.example"),
            "the request was never sent"
        );
    }

    #[test]
    fn only_plain_origins_are_valid() {
        for good in [
            "https://example.com",
            "https://a-b.example.co.uk:8443",
            "http://localhost:8765",
            "http://127.0.0.1",
        ] {
            assert!(valid_origin(good), "{good}");
        }
        for bad in [
            "http://example.com",
            "https://example.com/",
            "https://example.com/login",
            "https://user@example.com",
            "https://example.com?x=1",
            "https://example.com#a",
            "https://exa mple.com",
            "https://example.com:",
            "https://example.com:99999x",
            "https://.example.com",
            "https://example..com",
            "https://",
            "javascript://localhost",
            "file://localhost",
            "example.com",
            "",
        ] {
            assert!(!valid_origin(bad), "{bad}");
        }
    }

    #[test]
    fn find_gives_a_login_only_for_a_valid_origin() {
        let key = Key::from_bytes([3; KEY_LEN]);
        let asked = std::cell::RefCell::new(Vec::new());
        let find = |origin: &str| {
            asked.borrow_mut().push(origin.to_owned());
            Found::Login(Login {
                username: Zeroizing::new("u".into()),
                password: Zeroizing::new("p".into()),
            })
        };
        let ok = answer(
            br#"{"v":1,"id":"1","type":"find","origin":"https://a.example","secret":"the-secret"}"#,
            &key,
            &Fake::new(&find, true),
        );
        let ok = String::from_utf8(ok.to_vec()).unwrap();
        assert!(ok.contains("\"status\":\"ok\"") && ok.contains("\"password\":\"p\""));
        let bad = answer(
            br#"{"v":1,"id":"2","type":"find","origin":"https://a.example/x","secret":"the-secret"}"#,
            &key,
            &Fake::new(&find, true),
        );
        assert!(
            String::from_utf8(bad.to_vec())
                .unwrap()
                .contains("\"error\"")
        );
        let none = answer(
            br#"{"v":1,"id":"3","type":"find","secret":"the-secret"}"#,
            &key,
            &Fake::new(&find, true),
        );
        assert!(
            String::from_utf8(none.to_vec())
                .unwrap()
                .contains("\"error\"")
        );
        assert_eq!(
            *asked.borrow(),
            ["https://a.example"],
            "the finder saw the valid one only"
        );
        let nothing = answer(
            br#"{"v":1,"id":"4","type":"find","origin":"https://b.example","secret":"the-secret"}"#,
            &key,
            &Fake::new(&no_login, true),
        );
        assert!(
            String::from_utf8(nothing.to_vec())
                .unwrap()
                .contains("no_match")
        );
    }

    #[test]
    fn a_login_is_for_its_own_host_and_no_other() {
        let yes = [
            ("https://example.com", "https://example.com"),
            ("https://example.com", "example.com"),
            ("https://example.com", "https://example.com/login?next=/"),
            ("https://example.com", "HTTPS://Example.COM:443/x"),
            ("https://example.com:8443", "https://example.com"),
            ("https://example.com", " https://example.com. "),
            ("http://localhost:8765", "http://localhost:8765/login"),
            ("http://localhost:8765", "localhost"),
            ("https://example.com", "http://example.com"),
            ("https://500px.com", "http://www.500px.com"),
            ("https://example.com", "https://www.example.com"),
            ("https://www.example.com", "https://example.com"),
            ("https://www.example.com", "example.com/login"),
        ];
        for (origin, url) in yes {
            assert!(login_matches(origin, url), "{origin} vs {url}");
        }
        let no = [
            ("https://example.com", "https://login.example.com"),
            ("https://login.example.com", "https://example.com"),
            ("https://www.example.com", "https://login.example.com"),
            (
                "https://www.example.com",
                "https://www.example.com.evil.example",
            ),
            ("https://www.com", "https://com"),
            ("https://example.com", "https://example.com.evil.example"),
            ("https://example.com", "https://evil.example/example.com"),
            ("https://example.com", "https://evil.example?x=example.com"),
            ("https://example.com", "https://example.com@evil.example"),
            ("https://example.com", "https://exampIe.com"),
            ("https://example.com", "https://example.co"),
            ("https://example.com", "ftp://example.com"),
            ("https://example.com", ""),
            ("https://example.com", "https://"),
            ("http://example.com", "http://example.com"),
            ("https://example.com", "https://example.com:port"),
            ("http://localhost", "http://example.com"),
            ("javascript://localhost", "localhost"),
        ];
        for (origin, url) in no {
            assert!(!login_matches(origin, url), "{origin} vs {url}");
        }
    }

    #[test]
    fn an_unpaired_browser_is_never_asked_about_and_pairing_needs_the_code() {
        let key = Key::from_bytes([4; KEY_LEN]);
        let asked = std::cell::Cell::new(0);
        let find = |_: &str| {
            asked.set(asked.get() + 1);
            Found::NoMatch
        };
        let text = |v: Zeroizing<Vec<u8>>| String::from_utf8(v.to_vec()).unwrap();
        for request in [
            &br#"{"v":1,"id":"1","type":"find","origin":"https://a.example"}"#[..],
            br#"{"v":1,"id":"1","type":"find","origin":"https://a.example","secret":"wrong"}"#,
        ] {
            let a = text(answer(request, &key, &Fake::new(&find, true)));
            assert!(a.contains("not_paired"), "{a}");
        }
        let revoked = answer(
            br#"{"v":1,"id":"1","type":"find","origin":"https://a.example","secret":"the-secret"}"#,
            &key,
            &Fake::new(&find, false),
        );
        assert!(text(revoked).contains("not_paired"));
        assert_eq!(asked.get(), 0, "the vault was never consulted");

        let handler = Fake::new(&find, true);
        let wrong = text(answer(
            br#"{"v":1,"id":"2","type":"pair","code":"000000","name":"Chrome"}"#,
            &key,
            &handler,
        ));
        assert!(wrong.contains("wrong_code") && !wrong.contains("secret"));
        let right = text(answer(
            br#"{"v":1,"id":"3","type":"pair","code":"123456","name":"Chrome"}"#,
            &key,
            &handler,
        ));
        assert!(right.contains("\"secret\":\"the-secret\""), "{right}");
        let no_name = text(answer(
            br#"{"v":1,"id":"4","type":"pair","code":"123456"}"#,
            &key,
            &handler,
        ));
        assert!(no_name.contains("\"error\""));
    }
}

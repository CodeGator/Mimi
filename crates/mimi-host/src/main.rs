//! The helper the browser starts for the Mimi extension (native messaging).
//!
//! It reads the browser's messages on standard input, passes each to the running Mimi over its pipe
//! and writes Mimi's answer on standard output. It holds no vault and no key, keeps nothing, and
//! writes nothing anywhere else: standard output belongs to the browser, so errors are answered as
//! messages, never printed.

use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName, prelude::*};
use mimi_core::autofill::{Key, ask_verified, key_dir, pipe_name, read_frame, write_frame};

/// What the browser gets when Mimi cannot be reached (not running, or autofill is off).
const UNAVAILABLE: &[u8] = br#"{"v":1,"id":"","status":"unavailable"}"#;

/// Asks Mimi one question, over a connection of its own, once Mimi has proved who it is.
fn ask(request: &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let key = Key::load(&key_dir()?)?;
    let name = pipe_name().to_ns_name::<GenericNamespaced>().ok()?;
    ask_verified(Stream::connect(name).ok()?, &key, request)
}

fn main() {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    while let Ok(Some(request)) = read_frame(&mut input) {
        let answer = ask(&request);
        let body: &[u8] = answer.as_deref().map_or(UNAVAILABLE, Vec::as_slice);
        if write_frame(&mut output, body).is_err() {
            break;
        }
    }
}

//! The helper the browser starts for the Mimi extension (native messaging).
//!
//! It reads the browser's messages on standard input, passes each to the running Mimi over its pipe
//! and writes Mimi's answer on standard output. It holds no vault and no key, keeps nothing, and
//! writes nothing anywhere else: standard output belongs to the browser, so errors are answered as
//! messages, never printed.

use std::io::{BufReader, Write};

use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName, prelude::*};
use mimi_core::autofill::{read_frame, read_line, write_frame};

/// What the browser gets when Mimi cannot be reached (not running, or autofill is off).
const UNAVAILABLE: &[u8] = br#"{"v":1,"id":"","status":"unavailable"}"#;

/// Asks Mimi one question, over a connection of its own.
fn ask(request: &[u8]) -> Option<Vec<u8>> {
    let name = mimi_core::autofill::pipe_name()
        .to_ns_name::<GenericNamespaced>()
        .ok()?;
    let stream = Stream::connect(name).ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = request.to_vec();
    line.retain(|&b| b != b'\n' && b != b'\r');
    line.push(b'\n');
    reader.get_mut().write_all(&line).ok()?;
    reader.get_mut().flush().ok()?;
    read_line(&mut reader).ok().flatten()
}

fn main() {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    while let Ok(Some(request)) = read_frame(&mut input) {
        let answer = ask(&request);
        let body = answer.as_deref().unwrap_or(UNAVAILABLE);
        if write_frame(&mut output, body).is_err() {
            break;
        }
    }
}

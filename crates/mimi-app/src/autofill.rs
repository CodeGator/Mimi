//! The pipe the browser extension's helper (`mimi-host`) talks to. See `docs/autofill.md`.
//!
//! Step 1, a prototype: it starts only with `--autofill-prototype`, only answers `ping`, and sends
//! nothing secret. The pipe is open to this Windows user alone.

use std::io::{BufReader, Write};

use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName, prelude::*};
use mimi_core::autofill::{answer, pipe_name, read_line};

/// Connections handled at once; more are dropped.
const MAX_CONNECTIONS: usize = 4;

/// Who may open the pipe: its owner, and nobody else (the default also lets everyone read).
#[cfg(windows)]
fn only_me() -> std::io::Result<interprocess::os::windows::security_descriptor::SecurityDescriptor>
{
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)"))
}

/// Starts to listen. Returns why it could not, if it could not (for instance, another Mimi of
/// this user has the pipe).
pub(crate) fn start() -> std::io::Result<()> {
    let name = pipe_name().to_ns_name::<GenericNamespaced>()?;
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
                let active = active.clone();
                std::thread::spawn(move || {
                    serve(stream);
                    active.fetch_sub(1, Relaxed);
                });
            }
        })?;
    Ok(())
}

/// Answers the requests of one connection, a line each, until it ends.
fn serve(stream: interprocess::local_socket::Stream) {
    let mut reader = BufReader::new(stream);
    while let Ok(Some(request)) = read_line(&mut reader) {
        let mut reply = answer(&request);
        reply.push(b'\n');
        if reader.get_mut().write_all(&reply).is_err() || reader.get_mut().flush().is_err() {
            break;
        }
    }
}

//! The pipe the browser extension's helper (`mimi-host`) talks to. See `docs/autofill.md`.
//!
//! A prototype (steps 1 and 2): it starts only with `--autofill-prototype`, and `find` answers with a
//! made-up login, never one from the vault. The pipe is open to this Windows user alone.

use std::io::{BufReader, Write};

use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName, prelude::*};
use mimi_core::autofill::{Key, Login, answer, key_dir, pipe_name, read_line};
use zeroize::Zeroizing;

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
    let dir = key_dir().ok_or_else(|| std::io::Error::other("no folder for the key"))?;
    start_named(&pipe_name(), Key::load_or_create(&dir)?)
}

/// Listens on the pipe `name`, proving itself with `key`.
fn start_named(name: &str, key: Key) -> std::io::Result<()> {
    let key = std::sync::Arc::new(key);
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
                let active = active.clone();
                let key = key.clone();
                std::thread::spawn(move || {
                    serve(stream, &key);
                    active.fetch_sub(1, Relaxed);
                });
            }
        })?;
    Ok(())
}

/// PROTOTYPE (step 2): a made-up login for any site. Step 3 replaces this with the vault, matching
/// and the user's confirmation; nothing from a vault is ever given here.
fn find(_origin: &str) -> Option<Login> {
    Some(Login {
        username: Zeroizing::new("mimi-test-user".into()),
        password: Zeroizing::new("mimi-test-password".into()),
    })
}

/// Answers the requests of one connection, a line each, until it ends.
fn serve(stream: interprocess::local_socket::Stream, key: &Key) {
    let mut reader = BufReader::new(stream);
    while let Ok(Some(request)) = read_line(&mut reader) {
        let mut reply = answer(&request, key, &find);
        reply.push(b'\n');
        if reader.get_mut().write_all(&reply).is_err() || reader.get_mut().flush().is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn the_real_server_is_trusted_and_answers() {
        let (dir, key) = scratch_key();
        let name = unique();
        start_named(&name, Key::load(&dir).unwrap()).unwrap();
        let got = ask_verified(connect(&name), &key, br#"{"v":1,"id":"1","type":"ping"}"#).unwrap();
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
        start_named(&name, fake).unwrap();
        let got = ask_verified(connect(&name), &real, br#"{"v":1,"id":"1","type":"ping"}"#);
        assert!(got.is_none(), "an answer from a server without the key");
        // And Mimi, starting second, finds the name taken instead of sharing it.
        assert!(start_named(&name, Key::load(&dir_real).unwrap()).is_err());
        let _ = (
            std::fs::remove_dir_all(dir_real),
            std::fs::remove_dir_all(dir_fake),
        );
    }
}

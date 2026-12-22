//! What the browser extension, its helper (`mimi-host`) and Mimi say to each other.
//!
//! The browser speaks "native messaging" to the helper: each message is a 4-byte length (in the
//! machine's byte order) followed by that many bytes of JSON. The helper passes each message to Mimi
//! over a named pipe as one line of JSON, and gives Mimi's one-line answer back to the browser. This
//! module holds the framing and the messages, so that both ends agree and both can be tested.
//!
//! Step 1 of the design (`docs/autofill.md`): the only message is `ping`, and nothing secret is sent.

use std::io::{self, BufRead, Read, Write};

use serde::{Deserialize, Serialize};

/// The longest message accepted either way. Anything longer is refused, not read.
pub const MAX_MESSAGE: usize = 64 * 1024;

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

/// What the extension asks.
#[derive(Debug, Deserialize)]
struct Request {
    /// The protocol version; only 1 exists.
    v: u32,
    /// Echoed back, so that the extension can match answers to requests.
    id: String,
    #[serde(rename = "type")]
    kind: String,
}

/// What Mimi answers.
#[derive(Debug, Serialize)]
struct Answer<'a> {
    v: u32,
    id: &'a str,
    status: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    mimi: Option<&'a str>,
}

/// Mimi's answer to one request, as JSON. Never fails: a request that cannot be understood gets an
/// `error` answer, which says nothing about why.
pub fn answer(request: &[u8]) -> Vec<u8> {
    let parsed: Option<Request> = serde_json::from_slice(request).ok();
    let answer = match &parsed {
        Some(r) if r.v == 1 && r.kind == "ping" && r.id.len() <= 64 => Answer {
            v: 1,
            id: &r.id,
            status: "ok",
            mimi: Some(env!("CARGO_PKG_VERSION")),
        },
        _ => Answer {
            v: 1,
            id: "",
            status: "error",
            mimi: None,
        },
    };
    serde_json::to_vec(&answer).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let ok = answer(br#"{"v":1,"id":"7","type":"ping"}"#);
        let ok = String::from_utf8(ok).unwrap();
        assert!(ok.contains("\"status\":\"ok\"") && ok.contains("\"id\":\"7\""));
        for bad in [
            &br#"{"v":2,"id":"7","type":"ping"}"#[..],
            br#"{"v":1,"id":"7","type":"find"}"#,
            b"not json",
            b"",
        ] {
            let a = String::from_utf8(answer(bad)).unwrap();
            assert!(a.contains("\"status\":\"error\""), "{a}");
        }
    }
}

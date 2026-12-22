//! Which browsers may ask Mimi for logins (see `docs/autofill.md`).
//!
//! A browser is paired once: Mimi shows a short code on its screen, the person types it into the
//! extension, and Mimi gives the extension a long random secret to keep. Mimi keeps only a hash of
//! the secret (`config.json`), so the file cannot be used to pretend to be the browser. A pairing
//! lasts until the person revokes it.

use std::time::{Duration, Instant};

use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// How long a code can be used.
pub const CODE_LIFETIME: Duration = Duration::from_secs(120);
/// Wrong codes allowed before the code is dropped.
pub const MAX_WRONG_CODES: u32 = 5;
/// The longest name a browser may give itself.
const MAX_NAME: usize = 40;

/// Why a pairing did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairError {
    /// The person has not asked to pair a browser, or the code has run out.
    NotOpen,
    /// The code was wrong.
    Wrong,
}

/// A paired browser, as kept in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    /// Names it in the list, and in revoking it.
    pub id: String,
    /// What the browser called itself ("Chrome").
    pub name: String,
    /// SHA-256 of the secret, in hex.
    pub hash: String,
    /// When it was paired, in milliseconds since 1970.
    #[serde(rename = "addedAt")]
    pub added_at: i64,
}

/// A code that is waiting to be typed in.
struct Open {
    code: Zeroizing<String>,
    until: Instant,
    wrong: u32,
}

/// The paired browsers, and the code that would pair another.
#[derive(Default)]
pub struct Pairings {
    clients: Vec<Client>,
    open: Option<Open>,
}

fn hash(secret: &str) -> String {
    use std::fmt::Write as _;
    Sha256::digest(secret.as_bytes())
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

impl Pairings {
    /// The browsers already paired.
    pub fn new(clients: Vec<Client>) -> Self {
        Self {
            clients,
            open: None,
        }
    }

    /// The paired browsers.
    pub fn clients(&self) -> &[Client] {
        &self.clients
    }

    /// Opens a pairing: a new six-digit code, replacing any earlier one. Returns the code to show.
    pub fn open(&mut self, now: Instant) -> String {
        let code = format!("{:06}", rand::rng().random_range(0..1_000_000u32));
        self.open = Some(Open {
            code: Zeroizing::new(code.clone()),
            until: now + CODE_LIFETIME,
            wrong: 0,
        });
        code
    }

    /// Closes the pairing, if one is open.
    pub fn close(&mut self) {
        self.open = None;
    }

    /// The code to show, and the time left, while a pairing is open.
    pub fn code(&self, now: Instant) -> Option<(&str, Duration)> {
        let open = self.open.as_ref()?;
        let left = open
            .until
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())?;
        Some((open.code.as_str(), left))
    }

    /// Completes a pairing with the code typed into the browser. On success the browser is added
    /// and the secret it is to keep is returned (it is not kept here, only its hash). Any wrong code
    /// counts, and after [`MAX_WRONG_CODES`] of them the code is dropped.
    ///
    /// # Errors
    ///
    /// [`PairError::NotOpen`] if no code is open or it has run out, and [`PairError::Wrong`] if
    /// the code is not the one shown.
    pub fn complete(
        &mut self,
        typed: &str,
        name: &str,
        now: Instant,
        now_ms: i64,
    ) -> Result<Zeroizing<String>, PairError> {
        let Some(open) = &mut self.open else {
            return Err(PairError::NotOpen);
        };
        if now >= open.until {
            self.open = None;
            return Err(PairError::NotOpen);
        }
        if !bool::from(open.code.as_bytes().ct_eq(typed.trim().as_bytes())) {
            open.wrong += 1;
            if open.wrong >= MAX_WRONG_CODES {
                self.open = None;
            }
            return Err(PairError::Wrong);
        }
        self.open = None;
        let mut bytes = Zeroizing::new([0u8; 32]);
        rand::rng().fill_bytes(bytes.as_mut_slice());
        let secret: Zeroizing<String> = Zeroizing::new({
            use std::fmt::Write as _;
            bytes.iter().fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            })
        });
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME)
            .collect();
        self.clients.push(Client {
            id: uuid::Uuid::new_v4().to_string(),
            name: if name.trim().is_empty() {
                "Browser".to_owned()
            } else {
                name
            },
            hash: hash(&secret),
            added_at: now_ms,
        });
        Ok(secret)
    }

    /// Whether `secret` is that of a paired browser.
    pub fn knows(&self, secret: &str) -> bool {
        let wanted = hash(secret);
        // Every hash is compared, so the time does not say which one matched.
        self.clients.iter().fold(false, |found, c| {
            found | bool::from(c.hash.as_bytes().ct_eq(wanted.as_bytes()))
        })
    }

    /// Removes a paired browser.
    pub fn revoke(&mut self, id: &str) {
        self.clients.retain(|c| c.id != id);
    }

    /// Removes them all.
    pub fn revoke_all(&mut self) {
        self.clients.clear();
        self.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_pairs_with_the_code_and_is_known_by_its_secret() {
        let mut p = Pairings::default();
        let now = Instant::now();
        assert_eq!(
            p.complete("000000", "Chrome", now, 1),
            Err(PairError::NotOpen)
        );
        let code = p.open(now);
        assert_eq!(code.len(), 6);
        assert!(p.code(now).is_some());
        let secret = p.complete(&format!(" {code} "), "Chrome", now, 5).unwrap();
        assert_eq!(secret.len(), 64);
        assert!(p.knows(&secret));
        assert!(!p.knows("0".repeat(64).as_str()) && !p.knows(""));
        assert_eq!(p.clients().len(), 1);
        assert_eq!(p.clients()[0].name, "Chrome");
        assert!(
            !p.clients()[0].hash.contains(secret.as_str()),
            "only a hash is kept"
        );
        // The code is for one pairing.
        assert_eq!(p.complete(&code, "Again", now, 6), Err(PairError::NotOpen));
        p.revoke(&p.clients()[0].id.clone());
        assert!(!p.knows(&secret), "revoked");
    }

    #[test]
    fn a_wrong_code_costs_an_attempt_and_five_drop_the_code() {
        let mut p = Pairings::default();
        let now = Instant::now();
        let code = p.open(now);
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..MAX_WRONG_CODES {
            assert_eq!(p.complete(wrong, "x", now, 1), Err(PairError::Wrong));
        }
        // The right code is no good now: the pairing was closed.
        assert_eq!(p.complete(&code, "x", now, 1), Err(PairError::NotOpen));
        assert!(p.clients().is_empty());
    }

    #[test]
    fn a_code_runs_out() {
        let mut p = Pairings::default();
        let now = Instant::now();
        let code = p.open(now);
        let late = now + CODE_LIFETIME;
        assert!(p.code(late).is_none());
        assert_eq!(p.complete(&code, "x", late, 1), Err(PairError::NotOpen));
    }

    #[test]
    fn names_are_cleaned_and_clients_survive_a_round_trip() {
        let mut p = Pairings::default();
        let now = Instant::now();
        let code = p.open(now);
        let secret = p
            .complete(&code, &format!("Chr\u{7}ome{}", "x".repeat(100)), now, 9)
            .unwrap();
        assert!(p.clients()[0].name.starts_with("Chrome") && p.clients()[0].name.len() <= 40);
        let json = serde_json::to_string(p.clients()).unwrap();
        assert!(json.contains("addedAt") && !json.contains(secret.as_str()));
        let back: Vec<Client> = serde_json::from_str(&json).unwrap();
        assert!(Pairings::new(back).knows(&secret));
        let code = p.open(now);
        let _ = p.complete(&code, "  ", now, 1).unwrap();
        assert_eq!(p.clients()[1].name, "Browser");
    }
}

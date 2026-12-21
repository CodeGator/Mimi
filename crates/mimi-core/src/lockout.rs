//! The limit on wrong master passwords: five in a row lock the vault's door for five minutes.
//! As in MimiDesktop, trying again during the lockout starts the five minutes over.
//!
//! This only slows someone typing into the running program. It is forgotten when Mimi restarts and
//! does nothing for a copy of `vault.enc`: what protects the file is the cost of the key derivation.

use std::time::{Duration, Instant};

/// Wrong passwords allowed before a lockout.
pub const MAX_FAILED_ATTEMPTS: u32 = 5;
/// How long a lockout lasts.
pub const LOCKOUT: Duration = Duration::from_secs(5 * 60);

/// The words shown while locked out.
pub const LOCKED_OUT_MESSAGE: &str = "Too many failed attempts. Locked out for 5 minutes.";

/// Counts wrong passwords.
#[derive(Debug, Default)]
pub struct Lockout {
    failed: u32,
    until: Option<Instant>,
}

impl Lockout {
    /// Whether an attempt may be made now. During a lockout it may not, and the lockout starts
    /// over.
    pub fn check(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|u| u > now) {
            self.until = Some(now + LOCKOUT);
            return false;
        }
        true
    }

    /// Notes a wrong password. True if this one starts a lockout.
    pub fn failed(&mut self, now: Instant) -> bool {
        self.failed += 1;
        if self.failed >= MAX_FAILED_ATTEMPTS {
            self.until = Some(now + LOCKOUT);
            return true;
        }
        false
    }

    /// Notes a right password.
    pub fn succeeded(&mut self) {
        self.failed = 0;
        self.until = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_failures_lock_out_and_a_success_clears() {
        let t = Instant::now();
        let mut l = Lockout::default();
        for _ in 0..4 {
            assert!(l.check(t));
            assert!(!l.failed(t));
        }
        assert!(l.check(t));
        assert!(l.failed(t), "the fifth starts it");
        assert!(!l.check(t + Duration::from_secs(10)));
        assert!(
            !l.check(t + Duration::from_secs(250)),
            "the earlier try started it over"
        );
        assert!(l.check(t + Duration::from_secs(250) + LOCKOUT + Duration::from_secs(1)));
        l.succeeded();
        assert!(l.check(t));
    }
}

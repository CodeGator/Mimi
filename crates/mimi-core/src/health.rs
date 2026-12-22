//! The password health report: which logins share a password, which are weak, which have not been
//! changed for a long time, and which API keys have expired or soon will.
//!
//! It works on the secrets already in memory and sends nothing anywhere. The report holds ids and
//! names only, never a password.

use std::collections::HashMap;

use jiff::ZonedDateTime;
use jiff::civil::Date;

use crate::password::{self, Level};
use crate::query::{self, Expiry};
use crate::secret::{Kind, Secret, keys};

/// Days after which an unchanged login password counts as old.
pub const OLD_DAYS: i64 = 365;

/// A secret named in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The secret's id.
    pub id: String,
    /// The secret's name.
    pub name: String,
}

/// An API key that has expired or will soon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expiring {
    /// The key.
    pub item: Item,
    /// Its last day.
    pub date: Date,
    /// Whether that day has passed.
    pub expired: bool,
}

/// What the report found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Logins checked: those with a password.
    pub checked: usize,
    /// Groups of two or more logins with the same password.
    pub reused: Vec<Vec<Item>>,
    /// Logins whose password is short or easy to guess.
    pub weak: Vec<Item>,
    /// Logins not changed for [`OLD_DAYS`] days, with how many days it has been.
    pub old: Vec<(Item, i64)>,
    /// API keys that have expired or expire soon.
    pub expiring: Vec<Expiring>,
}

impl Report {
    /// Logins in a reused group.
    pub fn reused_count(&self) -> usize {
        self.reused.iter().map(Vec::len).sum()
    }

    /// Whether nothing was found.
    pub fn is_clean(&self) -> bool {
        self.reused.is_empty()
            && self.weak.is_empty()
            && self.old.is_empty()
            && self.expiring.is_empty()
    }
}

fn item(s: &Secret) -> Item {
    Item {
        id: s.id.clone(),
        name: s.name.clone(),
    }
}

/// The report as of `now_ms` (milliseconds since 1970) and `today`.
///
/// Reuse, weakness and age look at logins that have a password; "old" counts from the last time the
/// login was saved, which is also when its password was last changed unless something else was
/// edited since. Expiry looks at API keys.
pub fn report_on(secrets: &[Secret], now_ms: i64, today: Date) -> Report {
    let mut r = Report::default();
    let mut by_password: HashMap<&str, Vec<&Secret>> = HashMap::new();
    for s in secrets.iter().filter(|s| s.kind == Kind::Login) {
        let pw = s.text(keys::PASSWORD);
        if pw.is_empty() {
            continue;
        }
        r.checked += 1;
        by_password.entry(pw).or_default().push(s);
        if password::strength(pw).level == Level::Weak || password::guessable(pw).is_some() {
            r.weak.push(item(s));
        }
        let days = (now_ms - s.updated_at) / 86_400_000;
        if days >= OLD_DAYS {
            r.old.push((item(s), days));
        }
    }
    r.reused = by_password
        .into_values()
        .filter(|g| g.len() > 1)
        .map(|g| {
            let mut g: Vec<Item> = g.into_iter().map(item).collect();
            g.sort_by_cached_key(|i| i.name.to_lowercase());
            g
        })
        .collect();
    r.reused
        .sort_by_cached_key(|g| (std::cmp::Reverse(g.len()), g[0].name.to_lowercase()));
    r.weak.sort_by_cached_key(|i| i.name.to_lowercase());
    // The oldest first.
    r.old
        .sort_by_key(|(i, d)| (std::cmp::Reverse(*d), i.name.to_lowercase()));
    for s in secrets {
        match query::expiry_on(s, today) {
            Expiry::Expired(date) => r.expiring.push(Expiring {
                item: item(s),
                date,
                expired: true,
            }),
            Expiry::Soon(date) => r.expiring.push(Expiring {
                item: item(s),
                date,
                expired: false,
            }),
            _ => {}
        }
    }
    r.expiring.sort_by_key(|e| e.date);
    r
}

/// The report as of now.
pub fn report(secrets: &[Secret]) -> Report {
    let now = ZonedDateTime::now();
    report_on(secrets, now.timestamp().as_millisecond(), now.date())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Fields;

    const DAY: i64 = 86_400_000;

    fn login(name: &str, pw: &str, updated: i64) -> Secret {
        let mut s = Secret::new(
            Kind::Login,
            name,
            &Fields {
                password: pw.into(),
                ..Fields::default()
            },
        );
        s.updated_at = updated;
        s
    }

    fn key(name: &str, expires: &str) -> Secret {
        Secret::new(
            Kind::ApiKey,
            name,
            &Fields {
                key: "k".into(),
                expires_on: expires.into(),
                ..Fields::default()
            },
        )
    }

    #[test]
    fn finds_reused_weak_old_and_expiring() {
        let now = 1_000 * DAY;
        let today = jiff::civil::date(2026, 12, 22);
        let secrets = [
            login("B", "Str0ng&Unique#1", now),
            login("A", "Sh4red&Pass#Word9", now),
            login("C", "Sh4red&Pass#Word9", now),
            login("Weak", "abc", now),
            login("Guess", "Password1234!", now),
            login("Old", "Zq9$long-enough-one", now - 400 * DAY),
            login("None", "", now - 900 * DAY),
            key("Gone", "2026-12-01"),
            key("Soon", "2026-12-30"),
            key("Fine", "2027-12-30"),
        ];
        let r = report_on(&secrets, now, today);
        assert_eq!(r.checked, 6);
        assert_eq!(r.reused.len(), 1);
        let names: Vec<_> = r.reused[0].iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["A", "C"]);
        assert_eq!(r.reused_count(), 2);
        let weak: Vec<_> = r.weak.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(weak, ["Guess", "Weak"]);
        assert_eq!(r.old.len(), 1);
        assert_eq!((r.old[0].0.name.as_str(), r.old[0].1), ("Old", 400));
        assert_eq!(r.expiring.len(), 2);
        assert!(r.expiring[0].expired && !r.expiring[1].expired);
        assert!(!r.is_clean());
    }

    #[test]
    fn a_tidy_vault_is_clean() {
        let now = 1_000 * DAY;
        let r = report_on(
            &[login("A", "Zq9$long-enough-one", now)],
            now,
            jiff::civil::date(2026, 12, 22),
        );
        assert!(r.is_clean());
        assert_eq!(r.checked, 1);
    }
}

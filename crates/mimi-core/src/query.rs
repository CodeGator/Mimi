//! Searching, sorting and paging a list of secrets, and API key expiry.

use jiff::civil::Date;
use jiff::{Span, ZonedDateTime};

use crate::secret::{Kind, Secret, keys};

/// The days ahead that an API key counts as expiring soon.
pub const EXPIRING_SOON_DAYS: i64 = 30;
/// The page sizes that can be chosen.
pub const PAGE_SIZES: [usize; 4] = [10, 25, 50, 100];

/// How a list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    /// A to Z.
    #[default]
    NameAsc,
    /// Z to A.
    NameDesc,
    /// Most recently changed first.
    UpdatedDesc,
    /// Least recently changed first.
    UpdatedAsc,
}

impl Sort {
    /// Every choice, in the order they are offered.
    pub const ALL: [Sort; 4] = [
        Sort::NameAsc,
        Sort::NameDesc,
        Sort::UpdatedDesc,
        Sort::UpdatedAsc,
    ];

    /// The words offered.
    pub fn label(self) -> &'static str {
        match self {
            Sort::NameAsc => "Name (A–Z)",
            Sort::NameDesc => "Name (Z–A)",
            Sort::UpdatedDesc => "Newest first",
            Sort::UpdatedAsc => "Oldest first",
        }
    }
}

/// The secrets of a kind that match a search (name, and the fields that belong to the kind;
/// never the password or key), in order.
pub fn list<'a>(secrets: &'a [Secret], kind: &Kind, query: &str, sort: Sort) -> Vec<&'a Secret> {
    let q = query.trim().to_lowercase();
    let has = |s: &Secret, key: &str| s.text(key).to_lowercase().contains(&q);
    let mut out: Vec<&Secret> = secrets
        .iter()
        .filter(|s| &s.kind == kind)
        .filter(|s| {
            q.is_empty()
                || s.name.to_lowercase().contains(&q)
                || match s.kind {
                    Kind::Login => {
                        has(s, keys::USERNAME) || has(s, keys::URL) || has(s, keys::COMMENTS)
                    }
                    Kind::Note => has(s, keys::NOTE),
                    Kind::ApiKey => has(s, keys::COMMENTS) || has(s, keys::EXPIRES_ON),
                    Kind::Other(_) => false,
                }
        })
        .collect();
    // The lower-case name is made once per secret, not once per comparison.
    match sort {
        Sort::NameAsc => out.sort_by_cached_key(|s| s.name.to_lowercase()),
        Sort::NameDesc => out.sort_by_cached_key(|s| std::cmp::Reverse(s.name.to_lowercase())),
        Sort::UpdatedDesc => out.sort_by_key(|s| std::cmp::Reverse(s.updated_at)),
        Sort::UpdatedAsc => out.sort_by_key(|s| s.updated_at),
    }
    out
}

/// One page of a list: the items, the page (counted from 1, held within range) and how many pages
/// there are.
pub fn page<T>(items: &[T], page: usize, size: usize) -> (&[T], usize, usize) {
    let size = size.max(1);
    let pages = items.len().div_ceil(size).max(1);
    let page = page.clamp(1, pages);
    let start = (page - 1) * size;
    let end = (start + size).min(items.len());
    (&items[start..end], page, pages)
}

/// Where an API key stands against its expiry date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expiry {
    /// No date, or not an API key.
    None,
    /// A date that is not `YYYY-MM-DD`, shown as written.
    Unreadable,
    /// The day has passed.
    Expired(Date),
    /// Within [`EXPIRING_SOON_DAYS`] days.
    Soon(Date),
    /// Later than that.
    Later(Date),
}

/// The date `YYYY-MM-DD` as written, if it is one.
pub fn parse_date(text: &str) -> Option<Date> {
    let t = text.trim();
    let b = t.as_bytes();
    let shaped = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if shaped {
        Date::strptime("%Y-%m-%d", t).ok()
    } else {
        None
    }
}

/// An API key's expiry as of `today`: expired once its whole day has passed.
pub fn expiry_on(secret: &Secret, today: Date) -> Expiry {
    if secret.kind != Kind::ApiKey {
        return Expiry::None;
    }
    let raw = secret.text(keys::EXPIRES_ON).trim();
    if raw.is_empty() {
        return Expiry::None;
    }
    let Some(date) = parse_date(raw) else {
        return Expiry::Unreadable;
    };
    if today > date {
        Expiry::Expired(date)
    } else if today
        .checked_add(Span::new().days(EXPIRING_SOON_DAYS))
        .is_ok_and(|limit| date <= limit)
    {
        Expiry::Soon(date)
    } else {
        Expiry::Later(date)
    }
}

/// An API key's expiry as of today.
pub fn expiry(secret: &Secret) -> Expiry {
    expiry_on(secret, ZonedDateTime::now().date())
}

/// A date the way lists show it: `Dec 21, 2026`.
pub fn medium_date(d: Date) -> String {
    format!("{} {}, {}", d.strftime("%b"), d.day(), d.year())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Fields;

    fn login(name: &str, user: &str) -> Secret {
        Secret::new(
            Kind::Login,
            name,
            &Fields {
                username: user.into(),
                password: "needle".into(),
                ..Fields::default()
            },
        )
    }

    #[test]
    fn search_finds_names_and_fields_but_not_passwords() {
        let all = vec![
            login("Gmail", "me@x.com"),
            login("Bank", "other"),
            Secret::new(Kind::Note, "Gmail note", &Fields::default()),
        ];
        assert_eq!(list(&all, &Kind::Login, "GMAIL", Sort::NameAsc).len(), 1);
        assert_eq!(list(&all, &Kind::Login, "me@x", Sort::NameAsc).len(), 1);
        assert_eq!(list(&all, &Kind::Login, "needle", Sort::NameAsc).len(), 0);
        assert_eq!(
            list(&all, &Kind::Login, "", Sort::NameDesc)[0].name,
            "Gmail"
        );
    }

    #[test]
    fn paging_clamps() {
        let v: Vec<u32> = (0..25).collect();
        let (items, p, pages) = page(&v, 9, 10);
        assert_eq!((items.len(), p, pages), (5, 3, 3));
        let (items, p, pages) = page::<u32>(&[], 1, 10);
        assert_eq!((items.len(), p, pages), (0, 1, 1));
    }

    #[test]
    fn expiry_is_by_whole_days() {
        let k = |d: &str| {
            Secret::new(
                Kind::ApiKey,
                "k",
                &Fields {
                    expires_on: d.into(),
                    ..Fields::default()
                },
            )
        };
        let today = jiff::civil::date(2026, 12, 21);
        assert!(
            matches!(expiry_on(&k("2026-12-21"), today), Expiry::Soon(_)),
            "today is not yet expired"
        );
        assert!(matches!(
            expiry_on(&k("2026-12-20"), today),
            Expiry::Expired(_)
        ));
        assert!(
            matches!(expiry_on(&k("2027-01-20"), today), Expiry::Soon(_)),
            "30 days ahead"
        );
        assert!(matches!(
            expiry_on(&k("2027-01-21"), today),
            Expiry::Later(_)
        ));
        assert_eq!(expiry_on(&k("soon"), today), Expiry::Unreadable);
        assert_eq!(expiry_on(&k(""), today), Expiry::None);
        assert_eq!(medium_date(today), "Dec 21, 2026");
    }
}

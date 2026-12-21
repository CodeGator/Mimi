//! Reading a LastPass CSV export. Only logins are taken; secure notes are skipped.
//!
//! This follows MimiDesktop's reader, which reads line by line: a field that holds a line break
//! is not supported, and a doubled quote inside quotes is dropped.

use crate::exchange::Imported;
use crate::secret::Fields;
use zeroize::Zeroize;

/// Splits one CSV line. A quote turns "inside quotes" on and off; commas inside quotes stay.
fn parse_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in line.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                out.push(cur.trim().to_owned());
                cur.zeroize();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_owned());
    cur.zeroize();
    out
}

/// The logins in a LastPass CSV.
pub fn parse(content: &str) -> Vec<Imported> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return Vec::new();
    }
    let header: Vec<String> = parse_line(lines[0])
        .iter()
        .map(|h| h.to_lowercase())
        .collect();
    let index_of = |name: &str| header.iter().position(|h| h == name);
    let totp_at = index_of("totp");
    let extra_col = index_of("extra")
        .or_else(|| index_of("notes"))
        .unwrap_or(if totp_at == Some(3) { 4 } else { 3 });
    let name_col = index_of("name")
        .or_else(|| index_of("title"))
        .unwrap_or(if totp_at == Some(3) { 5 } else { 4 });
    let get =
        |row: &[String], i: usize| row.get(i).map(|s| s.trim().to_owned()).unwrap_or_default();
    let mut logins = Vec::new();
    for line in &lines[1..] {
        let mut row = parse_line(line);
        let login = (row.len() >= 3)
            .then(|| get(&row, 0))
            .filter(|url| !url.is_empty() && !url.eq_ignore_ascii_case("http://sn"))
            .map(|url| {
                let name = get(&row, name_col);
                Imported {
                    name: if name.is_empty() { url.clone() } else { name },
                    fields: Fields {
                        username: get(&row, 1),
                        password: get(&row, 2),
                        comments: get(&row, extra_col),
                        url,
                        ..Fields::default()
                    },
                }
            });
        // The line's pieces were copies of the passwords.
        row.zeroize();
        logins.extend(login);
    }
    logins
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_logins_and_skips_secure_notes() {
        let csv = "\u{feff}url,username,password,extra,name,grouping,fav\n\
                   https://a.com,me,\"p,w\",some note,Site A,,0\n\
                   http://sn,,,secret note,A note,,0\n\
                   ,,,,Empty url,,0\n\
                   https://b.com,you,pw2,,,,0\n";
        let l = parse(csv);
        assert_eq!(l.len(), 2);
        assert_eq!(
            (
                l[0].name.as_str(),
                l[0].fields.password.as_str(),
                l[0].fields.comments.as_str()
            ),
            ("Site A", "p,w", "some note")
        );
        assert_eq!(
            l[1].name, "https://b.com",
            "the URL stands in for a missing name"
        );
    }

    #[test]
    fn the_totp_layout_moves_the_columns() {
        let csv = "url,username,password,totp,extra,name\nhttps://a.com,me,pw,123,note,Name A\n";
        let l = parse(csv);
        assert_eq!(
            (l[0].name.as_str(), l[0].fields.comments.as_str()),
            ("Name A", "note")
        );
    }

    #[test]
    fn nothing_but_a_header_gives_nothing() {
        assert!(parse("url,username,password\n").is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn a_short_row_a_missing_url_and_the_sn_marker_are_skipped() {
        let csv = "url,username,password,extra,name,grouping,fav\n\
                   ,nobody,pw,,No url,,\n\
                   http://sn,x,y,note,Secure note,,\n\
                   https://a,short\n\
                   https://b,me,pw,c,Bee,,\n";
        let logins = parse(csv);
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].name, "Bee");
        assert_eq!(logins[0].fields.password, "pw");
    }
}

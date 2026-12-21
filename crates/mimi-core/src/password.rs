//! Password strength, and the password generator.

use rand::RngExt;

use crate::vault::MIN_MASTER_PASSWORD_LENGTH;

/// How good a password is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Weak.
    Weak,
    /// Fair.
    Fair,
    /// Strong.
    Strong,
}

/// A judgement of a password, as MimiDesktop words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strength {
    /// How good it is.
    pub level: Level,
    /// What to tell the person.
    pub label: String,
    /// Whether it has the length a master password needs.
    pub min_length_met: bool,
}

/// Every rule for a new master password, in words for the person (shown by the "?" button).
pub fn rules() -> String {
    format!(
        "A new master password must:\n\
         • be at least {MIN_MASTER_PASSWORD_LENGTH} characters long\n\
         • have at least 5 different characters\n\
         \n\
         It must not be:\n\
         • a short piece repeated, such as abcabcabcabc\n\
         • a run in order, such as abcdefghijkl or 987654321098\n\
         • keys in a row on the keyboard, such as qwertyuiopas\n\
         • a common word such as \"password\", even with digits or symbols around it, such as Password1234!\n\
         \n\
         Capital letters make no difference to these rules, and there are no others."
    )
}

/// Judges a password by length and variety of characters.
pub fn strength(password: &str) -> Strength {
    let len = password.chars().count();
    let min_length_met = len >= MIN_MASTER_PASSWORD_LENGTH;
    let variety = [
        password.chars().any(|c| c.is_ascii_lowercase()),
        password.chars().any(|c| c.is_ascii_uppercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_ascii_alphanumeric()),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let level = if len >= 12 && variety >= 3 {
        Level::Strong
    } else if len >= 8 {
        Level::Fair
    } else {
        Level::Weak
    };
    let label = match level {
        Level::Weak if min_length_met => {
            "Weak. Add more characters and mix letters, numbers, and symbols.".to_owned()
        }
        Level::Weak => {
            format!(
                "Use at least {MIN_MASTER_PASSWORD_LENGTH} characters. Mix letters, numbers, and symbols."
            )
        }
        Level::Fair => {
            "Fair. Add more length or character variety for stronger security.".to_owned()
        }
        Level::Strong => "Strong password.".to_owned(),
    };
    Strength {
        level,
        label,
        min_length_met,
    }
}

/// The shortest generated password.
pub const MIN_GENERATED: usize = 4;
/// The longest generated password.
pub const MAX_GENERATED: usize = 30;

const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const NUMBERS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()_+-=[]{}|;:,.<>?";

/// Which kinds of character a generated password may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charset {
    /// A–Z.
    pub upper: bool,
    /// a–z.
    pub lower: bool,
    /// 0–9.
    pub numbers: bool,
    /// Punctuation.
    pub symbols: bool,
}

impl Default for Charset {
    fn default() -> Self {
        Self {
            upper: true,
            lower: true,
            numbers: true,
            symbols: true,
        }
    }
}

/// A random password. Each character is chosen evenly from the allowed ones. Empty if none is
/// allowed.
pub fn generate(length: usize, set: Charset) -> String {
    let mut pool: Vec<char> = Vec::new();
    for (on, chars) in [
        (set.upper, UPPER),
        (set.lower, LOWER),
        (set.numbers, NUMBERS),
        (set.symbols, SYMBOLS),
    ] {
        if on {
            pool.extend(chars.chars());
        }
    }
    if pool.is_empty() {
        return String::new();
    }
    let mut rng = rand::rng();
    (0..length.clamp(MIN_GENERATED, MAX_GENERATED))
        .map(|_| pool[rng.random_range(0..pool.len())])
        .collect()
}

/// Passwords that are on every list of the most common ones, and the words they are made from.
/// Short on purpose: this stops the plainly guessable, it does not judge a password.
const COMMON: &[&str] = &[
    "password",
    "passw0rd",
    "p4ssword",
    "pass",
    "passphrase",
    "letmein",
    "welcome",
    "admin",
    "administrator",
    "root",
    "login",
    "qwerty",
    "qwertyuiop",
    "qwertz",
    "azerty",
    "asdfgh",
    "asdfghjkl",
    "zxcvbn",
    "zxcvbnm",
    "iloveyou",
    "monkey",
    "dragon",
    "football",
    "baseball",
    "basketball",
    "soccer",
    "hockey",
    "master",
    "sunshine",
    "princess",
    "shadow",
    "superman",
    "batman",
    "trustno",
    "abc123",
    "abcdef",
    "abcd1234",
    "starwars",
    "whatever",
    "freedom",
    "michael",
    "jennifer",
    "jessica",
    "ashley",
    "charlie",
    "mustang",
    "access",
    "flower",
    "hello",
    "hunter",
    "secret",
    "summer",
    "winter",
    "spring",
    "autumn",
    "changeme",
    "default",
    "guest",
    "user",
    "test",
    "testing",
    "temp",
    "temporary",
    "computer",
    "internet",
    "google",
    "facebook",
    "microsoft",
    "windows",
    "apple",
    "samsung",
    "killer",
    "ninja",
    "cookie",
    "chocolate",
    "pepper",
    "ginger",
    "buster",
    "tigger",
    "jordan",
    "harley",
    "ranger",
    "daniel",
    "thomas",
    "robert",
    "andrew",
    "joshua",
    "matthew",
    "hannah",
    "nicole",
    "yankees",
    "cowboys",
    "liverpool",
    "arsenal",
    "chelsea",
    "londres",
    "mypassword",
    "mymasterpassword",
    "masterpassword",
    "vault",
    "mimi",
    "secure",
    "security",
    "private",
    "lovely",
    "blessed",
];

const KEYBOARD_ROWS: [&str; 4] = [
    "qwertyuiopasdfghjklzxcvbnm",
    "1234567890",
    "qazwsxedcrfvtgbyhnujmikolp",
    "1q2w3e4r5t6y7u8i9o0p",
];

/// Why a password is plainly guessable, if it is. A password that passes is not thereby good:
/// this only catches the passwords an attacker tries first.
pub fn guessable(password: &str) -> Option<&'static str> {
    let chars: Vec<char> = password.chars().flat_map(char::to_lowercase).collect();
    let lower: String = chars.iter().collect();
    let distinct = {
        let mut c = chars.clone();
        c.sort_unstable();
        c.dedup();
        c.len()
    };
    if distinct < 5 {
        return Some("it uses only a few different characters");
    }
    // The same short piece over and over: "abcabcabcabc", "12341234".
    for unit in 1..=chars.len() / 2 {
        if unit <= 4
            && chars.len().is_multiple_of(unit)
            && chars.chunks(unit).all(|c| c == &chars[..unit])
        {
            return Some("it is a short piece repeated");
        }
    }
    // A run up or down: "abcdefghijkl", "987654321098" (the codes rise or fall by one).
    let step = |w: &[char], d: i64| {
        w.windows(2)
            .all(|p| i64::from(p[1] as u32) - i64::from(p[0] as u32) == d)
    };
    if step(&chars, 1) || step(&chars, -1) {
        return Some("it is a run of letters or digits in order");
    }
    let reversed: String = lower.chars().rev().collect();
    if KEYBOARD_ROWS
        .iter()
        .any(|row| row.contains(&lower) || row.contains(&reversed))
    {
        return Some("it is keys in a row on the keyboard");
    }
    // A common word with digits or symbols on its ends: "Password1234!", "123letmein".
    let core = lower.trim_matches(|c: char| !c.is_alphabetic());
    if COMMON.contains(&lower.as_str()) || (!core.is_empty() && COMMON.contains(&core)) {
        return Some("it is one of the most common passwords");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plainly_guessable_passwords_are_caught() {
        for bad in [
            "aaaaaaaaaaaa",
            "abcabcabcabc",
            "123412341234",
            "abcdefghijkl",
            "qwertyuiopas",
            "Password1234!",
            "123letmein456",
            "MyMasterPassword",
            "111111111111",
        ] {
            assert!(guessable(bad).is_some(), "{bad} should be refused");
        }
        for good in [
            "correct horse battery",
            "tr0ub4dor&3xyz",
            "Compat master pw 1",
            "k3#vQ9z!mWp2",
        ] {
            assert_eq!(guessable(good), None, "{good} should be accepted");
        }
    }

    #[test]
    fn strength_levels() {
        assert_eq!(strength("abc").level, Level::Weak);
        assert!(!strength("abc").min_length_met);
        assert_eq!(strength("abcdefgh").level, Level::Fair);
        assert_eq!(strength("Abcdefgh1234").level, Level::Strong);
        assert_eq!(
            strength("abcdefghijklmnop").level,
            Level::Fair,
            "long but one kind of character"
        );
    }

    #[test]
    fn generated_passwords_follow_the_choices() {
        let digits = Charset {
            upper: false,
            lower: false,
            numbers: true,
            symbols: false,
        };
        let p = generate(30, digits);
        assert_eq!(p.len(), 30);
        assert!(p.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(generate(1, digits).len(), MIN_GENERATED);
        assert_eq!(generate(99, digits).len(), MAX_GENERATED);
        let none = Charset {
            upper: false,
            lower: false,
            numbers: false,
            symbols: false,
        };
        assert_eq!(generate(10, none), "");
    }
}

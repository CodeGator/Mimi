//! Makes a vault full of made-up entries, for trying the app by hand.
//!
//! `cargo run -p mimi-core --example seed_demo -- <folder>` writes `<folder>/vault.enc`, opened
//! with the master password `demo master password`. An existing vault there is refused, never
//! replaced.

use std::path::PathBuf;

use mimi_core::secret::{Fields, Kind};
use mimi_core::vault::Vault;

const PASSWORD: &str = "demo master password";

fn main() {
    let Some(folder) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("Usage: seed_demo <folder>");
        std::process::exit(2);
    };
    let path = folder.join("vault.enc");
    if path.exists() {
        eprintln!("{} already exists; not touching it.", path.display());
        std::process::exit(1);
    }
    let mut vault = Vault::new(&path);
    vault.unlock(PASSWORD).expect("make the vault");

    let sites = [
        (
            "Bank of Example",
            "https://bank.example",
            "marty@example.com",
        ),
        ("Gmail", "https://mail.example", "marty.cook@example.com"),
        // For trying browser autofill on tools/autofill-testpage (two accounts: the dialog lists both).
        ("Autofill test page", "http://localhost:8765", "test-user"),
        (
            "Autofill test page (second)",
            "localhost:8765",
            "second-user",
        ),
        ("GitHub", "https://github.com", "martycook"),
        ("Netflix", "https://netflix.example", "family@example.com"),
        ("Router admin", "http://192.168.1.1", "admin"),
        ("Library", "https://library.example", "card-4471"),
        ("Amazon", "https://amazon.example", "marty@example.com"),
        ("Electric company", "https://power.example", "acct-88213"),
        ("Water utility", "https://water.example", "acct-1930"),
        ("Insurance", "https://insure.example", "policy-5521"),
        ("Dentist portal", "https://dental.example", "marty.c"),
        ("Doctor portal", "https://clinic.example", "mcook"),
        ("Pharmacy", "https://rx.example", "marty@example.com"),
        ("Credit union", "https://cu.example", "member-30417"),
        ("Brokerage", "https://invest.example", "mcook64"),
        ("Tax software", "https://tax.example", "marty@example.com"),
        ("Airline miles", "https://fly.example", "FF-220918"),
        ("Hotel rewards", "https://stay.example", "marty@example.com"),
        ("Streaming music", "https://music.example", "marty"),
        (
            "Cloud storage",
            "https://drive.example",
            "marty@example.com",
        ),
        ("Password forum", "https://forum.example", "mimi_fan"),
        ("Café Münster", "https://cafe-muenster.example", "märtin"),
        ("東京ホテル", "https://tokyo-hotel.example", "マーティ"),
        ("Gmail", "https://mail.other.example", "work.account"),
        ("No URL login", "", "someone"),
        (
            "Domain registrar",
            "https://domains.example",
            "marty@example.com",
        ),
        ("Home alarm", "https://alarm.example", "home-1138"),
        ("School portal", "https://school.example", "parent-4407"),
    ];
    for (i, (name, url, user)) in sites.iter().enumerate() {
        let comments = match i % 4 {
            0 => "Made up for testing.",
            1 => "Security question: first pet.\nRecovery email is the backup one.",
            2 => "",
            _ => "Renew every year.",
        };
        let fields = Fields {
            url: (*url).into(),
            username: (*user).into(),
            password: format!("Demo-{i:02}-correct-horse-battery"),
            comments: comments.into(),
            ..Fields::default()
        };
        vault
            .create_secret(Kind::Login, name, &fields)
            .expect("add a login");
    }

    let notes = [
        (
            "Wi-Fi at the cabin",
            "Network: Pinecone\nPassword: sunrise-on-the-lake",
        ),
        ("Safe combination", "Left 12, right 31, left 7."),
        (
            "Recipe: the good bread",
            "500 g flour\n350 g water\n10 g salt\n100 g starter\n\nBake 45 min at 230 C.",
        ),
        (
            "Gift ideas",
            "Dad: a good torque wrench.\nMom: the garden book.\nSam: nothing with batteries.",
        ),
        (
            "Car details",
            "Plate: ABC-1234\nVIN: 1HGCM82633A004352\nTires: 225/55R17",
        ),
        (
            "Passport",
            "Number: 123456789\nExpires: 2031-04-02\nKept in the filing cabinet.",
        ),
        (
            "Server notes",
            "ssh admin@192.168.1.20\nRestart: sudo systemctl restart app\n\nNever run the migration on Fridays.",
        ),
        (
            "Emergency contacts",
            "Neighbour: 555-0101\nPlumber: 555-0144\nVet: 555-0170",
        ),
        (
            "Long note",
            &"This is a long note meant to wrap across many lines in the list and the editor. "
                .repeat(12),
        ),
        ("Réunion – notes", "Café, crème brûlée, ñandú, naïve. ✓"),
        ("Empty-ish", " "),
        ("Shopping", "Milk\nEggs\nCoffee\nLight bulbs (E26)"),
    ];
    for (name, note) in notes {
        let fields = Fields {
            note: note.into(),
            ..Fields::default()
        };
        vault
            .create_secret(Kind::Note, name, &fields)
            .expect("add a note");
    }

    let today = jiff::ZonedDateTime::now().date();
    let day = |n: i64| {
        let date = today.checked_add(jiff::Span::new().days(n));
        date.map(|d| d.strftime("%Y-%m-%d").to_string())
            .unwrap_or_default()
    };
    let keys = [
        ("OpenAI production", day(200)),
        ("Stripe test key", day(12)),
        ("Old deploy token", day(-20)),
        ("Mapbox", String::new()),
        ("Sendgrid", day(29)),
        ("AWS access key", day(365)),
        ("Cloudflare", day(-1)),
        ("GitHub PAT", day(30)),
        ("Twilio", day(90)),
        ("Sentry", String::new()),
    ];
    for (name, expires_on) in keys {
        let fields = Fields {
            key: format!("sk-demo-{}", name.to_lowercase().replace(' ', "-")),
            comments: "Rotate each quarter.".into(),
            expires_on,
            ..Fields::default()
        };
        vault
            .create_secret(Kind::ApiKey, name, &fields)
            .expect("add an API key");
    }
    println!(
        "Made {} with the master password \"{PASSWORD}\".",
        path.display()
    );
}

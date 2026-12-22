//! `--screenshot <file.png>`: draw the app in a scene the command line sets up, save a picture of
//! the window and quit. For checking how the windows look, and for the README's pictures.
//!
//! The scene is a scratch folder with a made-up vault (master password `demo master password`),
//! deleted again afterwards: nothing is read from or written to the person's own files.
//!
//! | Option | Meaning |
//! |---|---|
//! | `--width <px>`, `--height <px>` | The window's size (600 by 400 at least) |
//! | `--show <names>` | Comma-separated: `light`, then one scene: `unlock`, `create`, `notes`, `logins`, `apikeys`, `health`, `options`, `editor` (the first login), `newlogin`, `newkey`, `newnote`, `generator`, `password` (change master password), `rules` (the password rules), `reauth` (confirm the master password), `deleteall`, `export`, `delete`, `about`, `guide`, `terms`, `privacy`, `tour` (or `tour2` to `tour8`: that card of the welcome tour) |

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::ViewportCommand;
use mimi_core::config::{AppFolder, Theme};
use mimi_core::secret::{Fields, Kind};
use mimi_core::vault::Vault;

use crate::app::{MimiApp, Tab};

/// The master password of the made-up vault.
pub(crate) const DEMO_PASSWORD: &str = "demo master password";

/// Frames to draw before the picture is taken: time for the layout to settle.
const SETTLE: usize = 20;
/// Frames after which a picture that never came is given up.
const GIVE_UP: usize = 600;

/// Where the picture lands when the window hands it over. Compares equal to any other, so `Shot`
/// can still be compared.
#[derive(Debug, Default, Clone)]
struct Picture(Arc<Mutex<Option<Arc<egui::ColorImage>>>>);

impl PartialEq for Picture {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What the command line asked for, and how far the scene has got.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Shot {
    pub file: PathBuf,
    pub width: Option<f32>,
    pub height: Option<f32>,
    show: Vec<String>,
    frame: usize,
    asked: bool,
    picture: Picture,
    pub scratch: PathBuf,
}

impl Shot {
    /// Takes the screenshot options out of `args`: the options, if `--screenshot` is there, and
    /// the arguments that are left.
    pub(crate) fn take(args: &[String]) -> (Option<Shot>, Vec<String>) {
        let mut shot = Shot::default();
        let mut wanted = false;
        let mut rest = Vec::new();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().cloned();
            match arg.as_str() {
                "--screenshot" => {
                    wanted = true;
                    shot.file = value().map(PathBuf::from).unwrap_or_default();
                }
                "--width" => shot.width = value().and_then(|v| v.parse().ok()),
                "--height" => shot.height = value().and_then(|v| v.parse().ok()),
                "--show" => {
                    let names = value().unwrap_or_default();
                    shot.show
                        .extend(names.split(',').map(|n| n.trim().to_lowercase()));
                }
                _ => rest.push(arg.clone()),
            }
        }
        if !wanted || shot.file.as_os_str().is_empty() {
            return (None, rest);
        }
        shot.scratch = std::env::temp_dir().join(format!("mimi-screenshot-{}", std::process::id()));
        (Some(shot), rest)
    }

    /// The window's size.
    pub(crate) fn size(&self) -> [f32; 2] {
        [
            self.width.unwrap_or(900.0).max(600.0),
            self.height.unwrap_or(800.0).max(400.0),
        ]
    }

    fn wants(&self, name: &str) -> bool {
        self.show.iter().any(|n| n == name)
    }
}

/// Makes the made-up vault in the scratch folder.
pub(crate) fn seed(folder: &AppFolder) {
    let _ = std::fs::remove_dir_all(folder.path());
    let mut vault = Vault::new(folder.path().join("vault.enc"));
    if vault.unlock(DEMO_PASSWORD).is_err() {
        return;
    }
    let login = |name: &str, url: &str, user: &str| {
        (
            name.to_owned(),
            Fields {
                url: url.into(),
                username: user.into(),
                password: "correct-horse-battery".into(),
                comments: "Made up for the picture.".into(),
                ..Fields::default()
            },
        )
    };
    for (name, f) in [
        login(
            "Bank of Example",
            "https://bank.example",
            "marty@example.com",
        ),
        login("Gmail", "https://mail.example", "marty.cook@example.com"),
        login("GitHub", "https://github.com", "martycook"),
        login("Netflix", "https://netflix.example", "family@example.com"),
        login("Router admin", "http://192.168.1.1", "admin"),
        login("Library", "https://library.example", "card-4471"),
    ] {
        let _ = vault.create_secret(Kind::Login, &name, &f);
    }
    for (name, note) in [
        (
            "Wi-Fi at the cabin",
            "Network: Pinecone\nPassword: sunrise-on-the-lake",
        ),
        ("Safe combination", "Left 12, right 31, left 7."),
        (
            "Recipe: the good bread",
            "500 g flour, 350 g water, 10 g salt, 100 g starter.",
        ),
    ] {
        let _ = vault.create_secret(
            Kind::Note,
            name,
            &Fields {
                note: note.into(),
                ..Fields::default()
            },
        );
    }
    let today = jiff::ZonedDateTime::now().date();
    let days = |n: i64| {
        today
            .checked_add(jiff::Span::new().days(n))
            .map(|d| d.strftime("%Y-%m-%d").to_string())
            .unwrap_or_default()
    };
    for (name, expires) in [
        ("OpenAI production", days(200)),
        ("Stripe test key", days(12)),
        ("Old deploy token", days(-20)),
        ("Mapbox", String::new()),
    ] {
        let fields = Fields {
            key: "sk-made-up-0000000000".into(),
            comments: "Rotate each quarter.".into(),
            expires_on: expires,
            ..Fields::default()
        };
        let _ = vault.create_secret(Kind::ApiKey, name, &fields);
    }
}

impl MimiApp {
    /// Sets the scene up, asks for the picture, saves it and quits. Called every frame.
    pub(crate) fn drive_screenshot(&mut self, ctx: &egui::Context) {
        let Some(mut shot) = self.shot.take() else {
            return;
        };
        shot.frame += 1;
        ctx.request_repaint();
        if shot.frame == 2 {
            self.shot_scene(ctx, &shot);
        }
        if shot.frame >= SETTLE && !shot.asked {
            shot.asked = true;
            let slot = Arc::clone(&shot.picture.0);
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
                move |image| {
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some(image);
                    }
                },
            )));
        }
        let picture = shot.picture.0.lock().ok().and_then(|mut slot| slot.take());
        let mut done = shot.frame > GIVE_UP;
        if let Some(image) = picture {
            save_picture(&shot.file, &image);
            done = true;
        }
        if done {
            let _ = std::fs::remove_dir_all(&shot.scratch);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.shot = Some(shot);
    }

    fn shot_scene(&mut self, ctx: &egui::Context, shot: &Shot) {
        if shot.wants("light") {
            self.set_theme(ctx, Theme::Light);
        }
        let first_login = self
            .secrets()
            .iter()
            .find(|s| s.kind == Kind::Login)
            .map(|s| s.id.clone());
        let some_ids = |app: &Self, kind: &Kind| -> Vec<String> {
            app.secrets()
                .iter()
                .filter(|s| &s.kind == kind)
                .take(2)
                .map(|s| s.id.clone())
                .collect()
        };
        for name in &shot.show {
            match name.as_str() {
                "unlock" => self.lock(),
                "create" => {
                    let path = self.folder.vault_path(&self.config);
                    self.reopen_vault();
                    let _ = std::fs::remove_file(path);
                    self.reopen_vault();
                }
                "notes" => self.tab = Tab::Notes,
                "logins" => self.tab = Tab::Logins,
                "apikeys" => self.tab = Tab::ApiKeys,
                "health" => self.tab = Tab::Health,
                "options" => self.tab = Tab::Options,
                "editor" => {
                    if let Some(id) = &first_login {
                        self.open_edit(id);
                    }
                }
                "newlogin" => self.open_new(Kind::Login),
                "newkey" => self.open_new(Kind::ApiKey),
                "newnote" => self.open_new(Kind::Note),
                "generator" => {
                    self.open_new(Kind::Login);
                    if let Some(ed) = &mut self.editor {
                        ed.generator = Some(crate::editor::Generator::new());
                    }
                }
                "password" => self.change_password = Some(crate::app::ChangePassword::default()),
                "deleteall" => self.delete_all = Some(String::new()),
                "export" => {
                    let ids = some_ids(self, &Kind::Login);
                    self.start_export(&Kind::Login, ids);
                }
                "delete" => {
                    if let Some(id) = first_login.clone() {
                        self.delete = Some(crate::app::DeleteTarget::One {
                            id,
                            name: "Bank of Example".into(),
                        });
                    }
                }
                "rules" => {
                    self.message = Some(crate::dialog::Message::info(
                        "Master password rules",
                        mimi_core::password::rules(),
                    ));
                }
                "reauth" => {
                    let ids = some_ids(self, &Kind::Login);
                    self.require_password(crate::reauth::Action::Export {
                        kind: Kind::Login,
                        ids,
                    });
                }
                "about" => self.show_about = true,
                "guide" => self.guide.open = true,
                "terms" => self.show_terms = true,
                "privacy" => self.show_privacy = true,
                // `tour` is the first card of the welcome tour, `tour3` the third, and so on.
                tour if tour.starts_with("tour") => {
                    self.begin_tour();
                    let card = tour[4..].parse::<usize>().unwrap_or(1);
                    if let Some(t) = &mut self.tour {
                        t.step = card.clamp(1, crate::tour::STEPS.len()) - 1;
                    }
                }
                _ => {}
            }
        }
    }
}

fn save_picture(file: &std::path::Path, image: &egui::ColorImage) {
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let [w, h] = image.resolution();
    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
    let saved = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
        .ok_or_else(|| "the picture had an unexpected size".to_string())
        .and_then(|picture| picture.save(file).map_err(|e| e.to_string()));
    if let Err(why) = saved {
        eprintln!("Could not save the screenshot: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_options_are_taken_out_and_the_rest_is_left() {
        let (shot, rest) = Shot::take(&args(&[
            "--data",
            "x",
            "--screenshot",
            "a.png",
            "--width",
            "1000",
            "--show",
            "Options,Light",
        ]));
        let shot = shot.unwrap();
        assert_eq!(shot.file, PathBuf::from("a.png"));
        assert_eq!(shot.size(), [1000.0, 800.0]);
        assert!(shot.wants("options") && shot.wants("light"));
        assert_eq!(rest, args(&["--data", "x"]));
    }

    #[test]
    fn without_the_flag_nothing_is_taken() {
        let (shot, rest) = Shot::take(&args(&["--data", "x", "--show", "options"]));
        assert!(shot.is_none());
        assert_eq!(
            rest,
            args(&["--data", "x"]),
            "--show is dropped with its value"
        );
    }
}

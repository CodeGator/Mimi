//! The splash screen: a note drops into a grandmother's lacquer box, the lock snaps shut,
//! and she lays a finger on her lips.
//!
//! It is drawn entirely with egui's painter (no image files or fonts of its own), so it scales
//! to any window. It has a window of its own, so the program's window can stay hidden until it
//! is over. Call [`Splash::show`] once per frame; while it returns `true` the program should
//! draw nothing. It ends by itself, or on a click or key press. It reads nothing and sends
//! nothing.

use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, vec2};

/// The program's name, in the title.
const NAME: &str = "MIMI";
/// What the program is, under the title (drawn letter-spaced); leave it empty for none.
const TAGLINE: &str = "LOCAL SECRETS KEEPER";
/// A small joke under that; leave it empty for none.
const QUIP: &str = "Grandma saw nothing.";

/// The size of the splash window, in points.
const WINDOW: [f32; 2] = [640.0, 380.0];

/// When (in seconds) the lid starts to close.
const T_LID: f64 = 1.4;
/// When the lock snaps shut.
const T_CLICK: f64 = 1.95;
/// When she starts to raise her finger.
const T_HUSH: f64 = 2.25;
/// How long the fade-out at the end lasts.
const FADE: f64 = 0.5;
/// When the whole splash is over.
const TOTAL: f64 = T_HUSH + 4.0 + FADE;

/// The splash screen's state.
#[derive(Debug, Default)]
pub(crate) struct Splash {
    start: Option<f64>,
    done: bool,
}

impl Splash {
    /// A splash that has not started yet; it starts at the first call to [`Splash::show`].
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A splash that is already over: for tests and screenshot runs, which have none.
    pub(crate) fn skipped() -> Self {
        Self {
            start: None,
            done: true,
        }
    }

    /// Whether the splash is over (or there was none).
    pub(crate) fn is_over(&self) -> bool {
        self.done
    }

    /// Shows the splash in a small window of its own, centred on the monitor, while the
    /// program's window is hidden, and shows the program when it is over. Returns `true` while
    /// it is still showing.
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> bool {
        if self.done {
            return false;
        }
        let now = ctx.input(|i| i.time);
        let start = *self.start.get_or_insert(now);
        let t = now - start;
        // The program's window is kept hidden (eframe shows it after its first frame whatever it
        // was built with).
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Visible(false),
        );
        let size = vec2(WINDOW[0], WINDOW[1]);
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Mimi")
            .with_inner_size(size)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top();
        if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            builder = builder.with_position(((monitor - size) * 0.5).to_pos2());
        }
        let mut skip = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("mimi_splash"),
            builder,
            |ctx, _class| {
                skip = ctx.input(|i| {
                    i.pointer.any_click()
                        || i.events
                            .iter()
                            .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
                });
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        let mut painter = ui.painter_at(rect);
                        painter.set_opacity(1.0 - smooth((t - (TOTAL - FADE)) / FADE));
                        draw_scene(&painter, rect, t);
                    });
            },
        );
        if skip || t >= TOTAL {
            self.done = true;
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            ctx.request_repaint();
            return false;
        }
        ctx.request_repaint();
        true
    }
}

// ---------------------------------------------------------------- helpers

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp2(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}

fn smooth(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// A repeatable pseudo-random number in `0..=1`.
fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    (((x >> 22) ^ x) as f32) / (u32::MAX as f32)
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// A thick line with round ends.
fn limb(p: &egui::Painter, a: Pos2, b: Pos2, w: f32, col: Color32) {
    p.line_segment([a, b], Stroke::new(w, col));
    p.circle_filled(a, w * 0.5, col);
    p.circle_filled(b, w * 0.5, col);
}

/// The text with a space between its letters, and wider gaps between its words.
fn spaced(text: &str) -> String {
    text.split(' ')
        .map(|word| word.chars().map(String::from).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("   ")
}

// ------------------------------------------------------------------ scene

fn draw_scene(p: &egui::Painter, rect: Rect, t: f64) {
    let w = rect.width();
    let h = rect.height();
    let k = h / 460.0;
    let tf = t as f32;
    let table_y = rect.min.y + h * 0.76;

    // The wall: deep lacquer red, darker overhead.
    let mut mesh = egui::Mesh::default();
    let top = rgb(34, 12, 18);
    let bottom = rgb(96, 34, 34);
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));

    // A moon window behind her, with a lattice.
    let c = Pos2::new(rect.min.x + w * 0.29, table_y - h * 0.34);
    let r = h * 0.36;
    p.circle_filled(c, r, rgb(24, 30, 62));
    p.circle_filled(c + vec2(r * 0.45, -r * 0.45), r * 0.17, rgb(244, 234, 204));
    for i in 0..22u32 {
        let dx = (hash(i * 2) - 0.5) * 1.6 * r;
        let dy = (hash(i * 2 + 1) - 0.8) * 0.9 * r;
        let a = 0.35 + 0.45 * (0.5 + 0.5 * (tf * 2.0 + i as f32).sin());
        p.circle_filled(c + vec2(dx, dy), 0.9 * k, rgba(255, 244, 224, a));
    }
    let lattice = Stroke::new(2.2 * k, rgba(120, 66, 40, 0.75));
    for f in [-0.66_f32, -0.33, 0.33, 0.66] {
        let half = r * (1.0 - f * f).sqrt();
        p.line_segment([c + vec2(f * r, -half), c + vec2(f * r, half)], lattice);
        p.line_segment([c + vec2(-half, f * r), c + vec2(half, f * r)], lattice);
    }
    p.circle_stroke(c, r, Stroke::new(9.0 * k, rgb(74, 36, 24)));
    p.circle_stroke(c, r + 6.0 * k, Stroke::new(2.0 * k, rgb(196, 150, 80)));

    // Paper lanterns, swaying.
    lantern(p, rect, 0.065, 0.20, 1.0, tf);
    lantern(p, rect, 0.935, 0.13, 0.8, tf + 1.7);

    let origin = Pos2::new(rect.min.x + w * 0.29, table_y);
    draw_grandma(p, origin, h * 0.0062, t);

    // The table, in front of her.
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rect.min.x, table_y), rect.max),
        0.0,
        rgb(62, 30, 20),
    );
    p.line_segment(
        [
            Pos2::new(rect.min.x, table_y),
            Pos2::new(rect.max.x, table_y),
        ],
        Stroke::new(4.0 * k, rgb(140, 82, 46)),
    );
    for i in 0..4u32 {
        let y = table_y + (18.0 + 22.0 * i as f32) * k;
        p.line_segment(
            [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
            Stroke::new(1.0, rgba(24, 8, 4, 0.5)),
        );
    }

    draw_table_things(p, origin, h * 0.0062, t);
    draw_title(p, rect, t);
}

fn lantern(p: &egui::Painter, rect: Rect, fx: f32, fy: f32, size: f32, tf: f32) {
    let k = rect.height() / 460.0 * size;
    let top = Pos2::new(rect.min.x + rect.width() * fx, rect.min.y);
    let sway = (tf * 1.3).sin() * 5.0 * k;
    let c = Pos2::new(top.x + sway, rect.min.y + rect.height() * fy);
    p.circle_filled(c, 46.0 * k, rgba(255, 130, 60, 0.07));
    p.circle_filled(c, 34.0 * k, rgba(255, 150, 70, 0.09));
    p.line_segment([top, c], Stroke::new(1.2 * k, rgb(20, 8, 8)));
    p.add(Shape::ellipse_filled(
        c,
        vec2(25.0 * k, 21.0 * k),
        rgb(196, 38, 34),
    ));
    for f in [-0.55_f32, 0.0, 0.55] {
        p.line_segment(
            [
                c + vec2(f * 25.0 * k, -17.0 * k),
                c + vec2(f * 25.0 * k, 17.0 * k),
            ],
            Stroke::new(1.0 * k, rgba(255, 190, 110, 0.55)),
        );
    }
    for dy in [-21.0_f32, 21.0] {
        p.rect_filled(
            Rect::from_center_size(c + vec2(0.0, dy * k), vec2(22.0 * k, 6.0 * k)),
            1.5,
            rgb(214, 166, 72),
        );
    }
    for dx in [-4.0_f32, 0.0, 4.0] {
        p.line_segment(
            [
                c + vec2(dx * k, 24.0 * k),
                c + vec2(dx * k + sway * 0.4, 46.0 * k),
            ],
            Stroke::new(1.4 * k, rgb(214, 166, 72)),
        );
    }
}

// --------------------------------------------------------------- grandma

/// How far through the hush gesture she is: 0 at the box, 1 with her finger on her lips.
fn hush(t: f64) -> f32 {
    smooth((t - T_HUSH) / 0.55)
}

fn draw_grandma(p: &egui::Painter, o: Pos2, s: f32, t: f64) {
    let q = hush(t);
    let tf = t as f32;
    let wink = (T_HUSH + 0.85..T_HUSH + 1.45).contains(&t);
    let breath = (tf * 1.9).sin() * 0.45;
    let tilt = 1.6 * q;
    let at = |x: f32, y: f32| o + vec2(x * s, y * s);

    let jacket = rgb(34, 76, 92);
    let jacket_dark = rgb(22, 54, 68);
    let trim = rgb(214, 170, 82);
    let skin = rgb(232, 188, 150);
    let skin_dark = rgb(198, 148, 114);
    let hair = rgb(208, 208, 214);
    let hair_dark = rgb(164, 164, 176);
    let jade = rgb(96, 186, 140);
    let ink = rgb(54, 36, 30);

    // Jacket: sloping shoulders down behind the table, with a standing collar and frog knots.
    let sy = -34.0 - breath;
    p.add(Shape::convex_polygon(
        vec![
            at(-9.0, sy - 5.0),
            at(9.0, sy - 5.0),
            at(21.0, sy + 3.0),
            at(27.0, 2.0),
            at(-27.0, 2.0),
            at(-21.0, sy + 3.0),
        ],
        jacket,
        Stroke::NONE,
    ));
    p.line_segment(
        [at(0.0, sy - 2.0), at(8.0, sy + 8.0)],
        Stroke::new(1.3 * s, trim),
    );
    p.line_segment(
        [at(8.0, sy + 8.0), at(9.0, 0.0)],
        Stroke::new(1.3 * s, trim),
    );
    for (x, y) in [(3.0_f32, sy + 2.0), (8.3, sy + 12.0), (8.8, sy + 22.0)] {
        p.circle_filled(at(x - 2.0, y), 1.3 * s, trim);
        p.circle_filled(at(x + 2.0, y), 1.3 * s, trim);
        p.line_segment([at(x - 2.0, y), at(x + 2.0, y)], Stroke::new(0.8 * s, trim));
    }

    // Head: hair and bun behind, then the face.
    let hx = tilt;
    let hy = -54.0 - breath * 0.6;
    p.circle_filled(at(hx - 1.0, hy - 15.5), 7.4 * s, hair_dark);
    p.circle_filled(at(hx - 1.0, hy - 16.0), 6.4 * s, hair);
    // A jade-tipped pin through the bun.
    p.line_segment(
        [at(hx - 12.0, hy - 21.0), at(hx + 9.0, hy - 13.0)],
        Stroke::new(1.3 * s, trim),
    );
    p.circle_filled(at(hx - 12.0, hy - 21.0), 2.3 * s, jade);
    p.circle_filled(at(hx, hy - 1.0), 13.6 * s, hair);
    limb(p, at(0.0, sy - 4.0), at(hx, hy + 6.0), 8.0 * s, skin_dark);
    for side in [-1.0_f32, 1.0] {
        p.circle_filled(at(hx + side * 11.6, hy + 1.5), 2.6 * s, skin_dark);
        p.circle_filled(at(hx + side * 11.9, hy + 4.6), 1.3 * s, jade);
    }
    p.add(Shape::ellipse_filled(
        at(hx, hy + 0.8),
        vec2(11.6 * s, 12.2 * s),
        skin,
    ));
    // Hair parted in the middle and swept back.
    for side in [-1.0_f32, 1.0] {
        p.add(Shape::convex_polygon(
            vec![
                at(hx, hy - 13.0),
                at(hx + side * 8.0, hy - 11.0),
                at(hx + side * 12.6, hy - 4.0),
                at(hx + side * 11.4, hy - 1.0),
                at(hx + side * 7.0, hy - 7.6),
                at(hx, hy - 9.6),
            ],
            hair,
            Stroke::NONE,
        ));
        for f in [0.0_f32, 2.2] {
            p.line_segment(
                [
                    at(hx + side * 1.5, hy - 11.6 + f * 0.4),
                    at(hx + side * 10.0, hy - 6.0 + f),
                ],
                Stroke::new(0.5 * s, hair_dark),
            );
        }
    }
    // The collar stands in front of the neck.
    for side in [-1.0_f32, 1.0] {
        p.add(Shape::convex_polygon(
            vec![
                at(side * 0.8, sy - 6.0),
                at(side * 8.0, sy - 9.0),
                at(side * 9.0, sy - 4.0),
                at(side * 0.8, sy - 1.0),
            ],
            jacket_dark,
            Stroke::new(0.8 * s, trim),
        ));
    }

    // Rosy cheeks, brows, eyes behind round glasses (one winks), nose, smile and wrinkles.
    for side in [-1.0_f32, 1.0] {
        p.circle_filled(
            at(hx + side * 7.0, hy + 4.4),
            2.9 * s,
            rgba(214, 96, 90, 0.30),
        );
        p.line_segment(
            [
                at(hx + side * 2.4, hy - 4.6),
                at(hx + side * 7.4, hy - 4.8 - 0.6 * q),
            ],
            Stroke::new(0.9 * s, hair_dark),
        );
        let eye = at(hx + side * 4.8, hy - 1.0);
        let shut = wink && side > 0.0;
        if shut {
            p.add(Shape::line(
                vec![
                    eye + vec2(-2.0 * s, 0.4 * s),
                    eye + vec2(0.0, -0.8 * s),
                    eye + vec2(2.0 * s, 0.4 * s),
                ],
                Stroke::new(0.9 * s, ink),
            ));
        } else {
            p.circle_filled(eye, 1.15 * s, ink);
            p.circle_filled(eye + vec2(0.35 * s, -0.4 * s), 0.35 * s, Color32::WHITE);
        }
        p.circle_stroke(eye, 3.9 * s, Stroke::new(0.65 * s, trim));
        // Laugh lines.
        for dy in [-0.8_f32, 1.0] {
            p.line_segment(
                [
                    at(hx + side * 9.2, hy - 0.8 + dy),
                    at(hx + side * 11.0, hy - 0.8 + dy * 2.0),
                ],
                Stroke::new(0.45 * s, skin_dark),
            );
        }
        p.add(Shape::line(
            vec![
                at(hx + side * 3.0, hy + 4.0),
                at(hx + side * 5.0, hy + 6.4),
                at(hx + side * 5.2, hy + 8.4),
            ],
            Stroke::new(0.45 * s, skin_dark),
        ));
    }
    p.line_segment(
        [at(hx - 0.9, hy - 1.4), at(hx + 0.9, hy - 1.4)],
        Stroke::new(0.65 * s, trim),
    );
    p.circle_filled(at(hx, hy + 2.8), 1.6 * s, skin_dark);
    p.add(Shape::line(
        vec![
            at(hx - 3.8, hy + 6.6),
            at(hx - 1.8, hy + 7.8),
            at(hx + 1.8, hy + 7.8),
            at(hx + 3.8, hy + 6.6),
        ],
        Stroke::new(1.2 * s, rgb(156, 66, 62)),
    ));
}

/// The box, the note, her hands and the teacup: everything in front of the table's edge.
fn draw_table_things(p: &egui::Painter, o: Pos2, s: f32, t: f64) {
    let q = hush(t);
    let tf = t as f32;
    let at = |x: f32, y: f32| o + vec2(x * s, y * s);

    let jacket = rgb(34, 76, 92);
    let trim = rgb(214, 170, 82);
    let skin = rgb(232, 188, 150);
    let skin_dark = rgb(198, 148, 114);
    let lacquer = rgb(178, 28, 30);
    let lacquer_dark = rgb(112, 14, 20);
    let brass = rgb(232, 190, 96);
    let porcelain = rgb(226, 232, 236);

    // A cup of tea, steaming.
    p.add(Shape::ellipse_filled(
        at(-37.0, 4.0),
        vec2(10.0 * s, 2.0 * s),
        rgb(150, 160, 176),
    ));
    p.add(Shape::convex_polygon(
        vec![
            at(-44.0, -6.0),
            at(-30.0, -6.0),
            at(-33.0, 4.0),
            at(-41.0, 4.0),
        ],
        porcelain,
        Stroke::NONE,
    ));
    p.line_segment(
        [at(-43.0, -2.6), at(-31.0, -2.6)],
        Stroke::new(1.4 * s, rgb(52, 92, 168)),
    );
    for i in 0..3u32 {
        let phase = (tf * 0.45 + i as f32 / 3.0).fract();
        let x = -41.0 + 4.0 * i as f32;
        let pts: Vec<Pos2> = (0..6u32)
            .map(|j| {
                let up = phase * 14.0 + j as f32 * 2.4;
                at(x + (up * 0.45 + tf * 2.0 + i as f32).sin() * 1.6, -8.0 - up)
            })
            .collect();
        let a = (phase * std::f32::consts::PI).sin() * 0.35;
        p.add(Shape::line(
            pts,
            Stroke::new(1.0 * s, rgba(240, 240, 248, a)),
        ));
    }

    // The lid closes, then the box shudders as the lock snaps.
    let closing = smooth((t - T_LID) / 0.45);
    let dc = t - T_CLICK;
    let jolt = if (0.0..0.3).contains(&dc) {
        (dc * 80.0).sin() as f32 * (-12.0 * dc).exp() as f32 * 1.6
    } else {
        0.0
    };
    let (bl, br) = (2.0_f32, 34.0_f32);
    let lid = |top: f32, bottom: f32| {
        p.rect_filled(
            Rect::from_min_max(at(bl - 1.0, top + jolt), at(br + 1.0, bottom + jolt)),
            2.0,
            if closing > 0.5 { lacquer } else { lacquer_dark },
        );
        p.rect_stroke(
            Rect::from_min_max(
                at(bl + 0.8, top + 1.6 + jolt),
                at(br - 0.8, bottom - 1.2 + jolt),
            ),
            1.0,
            Stroke::new(0.7 * s, trim),
            egui::StrokeKind::Inside,
        );
    };
    let lid_top = lerp(-37.0, -18.0, closing);
    let lid_bottom = lerp(-12.0, -11.0, closing);
    if closing < 0.5 {
        lid(lid_top, lid_bottom);
    }

    // A folded note flutters down into the open box.
    let fall = smooth((t - 0.4) / 0.95);
    let flutter = (fall * std::f32::consts::TAU * 1.5).sin() * 4.0 * (1.0 - fall);
    let note_at = (18.0 + flutter, lerp(-52.0, -5.0, fall));
    if t > 0.4 && fall < 1.0 {
        let c = at(note_at.0, note_at.1);
        p.add(Shape::convex_polygon(
            vec![
                c + vec2(-7.0 * s, -5.0 * s),
                c + vec2(6.0 * s, -7.0 * s),
                c + vec2(8.0 * s, 3.0 * s),
                c + vec2(-5.0 * s, 5.0 * s),
            ],
            rgb(246, 238, 214),
            Stroke::new(0.6 * s, rgb(188, 170, 132)),
        ));
        for dy in [-2.4_f32, 0.4] {
            p.line_segment(
                [
                    c + vec2(-3.6 * s, dy * s),
                    c + vec2(4.0 * s, (dy - 1.2) * s),
                ],
                Stroke::new(0.7 * s, rgb(96, 80, 66)),
            );
        }
    }

    // The box itself.
    let body = Rect::from_min_max(at(bl, -12.0 + jolt), at(br, 5.0 + jolt));
    p.rect_filled(body, 2.0, lacquer);
    p.rect_stroke(
        body.shrink(1.8 * s),
        1.0,
        Stroke::new(0.7 * s, trim),
        egui::StrokeKind::Inside,
    );
    // A blossom painted on each side of the lock.
    for x in [9.0_f32, 27.0] {
        for i in 0..5u32 {
            let a = std::f32::consts::TAU * i as f32 / 5.0;
            p.circle_filled(
                at(x + a.cos() * 2.1, -3.0 + a.sin() * 2.1 + jolt),
                1.3 * s,
                trim,
            );
        }
        p.circle_filled(at(x, -3.0 + jolt), 1.0 * s, lacquer_dark);
    }
    if closing >= 0.5 {
        lid(lid_top, lid_bottom);
    }
    // The brass lock: its shackle stands open until it snaps down.
    let snap = smooth(dc / 0.1);
    if closing > 0.9 {
        let lift = 3.2 * (1.0 - snap);
        p.circle_stroke(
            at(18.0, -9.0 - lift + jolt),
            2.8 * s,
            Stroke::new(1.2 * s, brass),
        );
        p.rect_filled(
            Rect::from_center_size(at(18.0, -5.4 + jolt), vec2(8.6 * s, 7.0 * s)),
            2.0,
            brass,
        );
        p.circle_filled(at(18.0, -6.0 + jolt), 1.1 * s, rgb(70, 44, 16));
        p.line_segment(
            [at(18.0, -6.0 + jolt), at(18.0, -3.6 + jolt)],
            Stroke::new(0.9 * s, rgb(70, 44, 16)),
        );
    }
    // Glint.
    if (0.04..0.6).contains(&dc) {
        let f = 1.0 - ((dc - 0.04) / 0.56) as f32;
        let c = at(21.0, -8.0);
        let r = 12.0 * s * (1.0 - f * 0.5);
        let col = rgba(255, 250, 224, f);
        p.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], Stroke::new(1.6, col));
        p.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], Stroke::new(1.6, col));
        p.circle_filled(c, 2.0 * s * f, col);
    }

    // Her other hand: on the table, then up to her lips with the first finger raised.
    let hand_l = lerp2((-15.0, -2.0), (2.0 * q, -38.0), q);
    let shoulder_l = at(-19.0, -29.0);
    let elbow_l = at(lerp(-30.0, -23.0, q), lerp(-9.0, -15.0, q));
    let wl = at(hand_l.0, hand_l.1);
    limb(p, shoulder_l, elbow_l, 9.5 * s, jacket);
    limb(p, elbow_l, wl, 8.0 * s, jacket);
    p.line_segment(
        [elbow_l.lerp(wl, 0.70), elbow_l.lerp(wl, 0.80)],
        Stroke::new(8.3 * s, trim),
    );
    p.circle_filled(wl, 3.8 * s, skin);
    if q > 0.05 {
        let tip = wl + vec2(-0.6 * s, -12.5 * s * q);
        limb(p, wl + vec2(-0.6 * s, -2.0 * s), tip, 2.6 * s, skin_dark);
        limb(p, wl + vec2(-0.6 * s, -2.0 * s), tip, 2.0 * s, skin);
        // Folded fingers.
        for i in 0..3u32 {
            let y = -1.6 + 1.7 * i as f32;
            p.line_segment(
                [wl + vec2(0.4 * s, y * s), wl + vec2(3.2 * s, (y + 0.3) * s)],
                Stroke::new(0.5 * s, skin_dark),
            );
        }
    }
}

// ----------------------------------------------------------------- title

fn draw_title(p: &egui::Painter, rect: Rect, t: f64) {
    let k = rect.height() / 460.0;
    let cx = rect.min.x + rect.width() * 0.69;
    let cy = rect.min.y + rect.height() * 0.40;
    let begin = T_HUSH + 0.7;

    let font = FontId::proportional(84.0 * k);
    let spacing = 12.0 * k;
    let widths: Vec<f32> = NAME
        .chars()
        .map(|c| {
            p.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + spacing * (widths.len() as f32 - 1.0);
    let mut x = cx - total * 0.5;
    for (i, ch) in NAME.chars().enumerate() {
        let f = smooth((t - begin - i as f64 * 0.12) / 0.5);
        if f > 0.0 {
            // Anchored by the middle of the line, so a program's own fonts do not move it.
            let pos = Pos2::new(x, cy - 8.0 * k + (1.0 - f) * 16.0 * k);
            p.text(
                pos + vec2(2.0, 3.0) * k,
                Align2::LEFT_CENTER,
                ch,
                font.clone(),
                rgba(10, 2, 4, 0.6 * f),
            );
            p.text(
                pos,
                Align2::LEFT_CENTER,
                ch,
                font.clone(),
                rgba(246, 222, 170, f),
            );
        }
        x += widths[i] + spacing;
    }

    // A red seal with a keyhole, stamped after the name.
    let stamp = smooth((t - begin - 0.75) / 0.22);
    if stamp > 0.0 {
        let c = Pos2::new(cx + total * 0.5 + 30.0 * k, cy - 4.0 * k);
        let side = 38.0 * k * (1.0 + (1.0 - stamp) * 0.9);
        let seal = Rect::from_center_size(c, vec2(side, side));
        p.rect_filled(seal, 5.0 * k, rgba(196, 40, 34, stamp));
        p.rect_stroke(
            seal.shrink(side * 0.09),
            3.0 * k,
            Stroke::new(1.3 * k, rgba(246, 222, 170, stamp)),
            egui::StrokeKind::Inside,
        );
        let cream = rgba(246, 222, 170, stamp);
        p.circle_filled(c - vec2(0.0, side * 0.09), side * 0.14, cream);
        p.add(Shape::convex_polygon(
            vec![
                c + vec2(-side * 0.06, -side * 0.04),
                c + vec2(side * 0.06, -side * 0.04),
                c + vec2(side * 0.12, side * 0.25),
                c + vec2(-side * 0.12, side * 0.25),
            ],
            cream,
            Stroke::NONE,
        ));
    }

    // A rule that grows out from the middle.
    let rk = smooth((t - begin - 0.8) / 0.7);
    if rk > 0.0 {
        let half = total * 0.5 * rk;
        p.line_segment(
            [
                Pos2::new(cx - half, cy + 52.0 * k),
                Pos2::new(cx + half, cy + 52.0 * k),
            ],
            Stroke::new(1.6 * k, rgba(214, 170, 82, 0.9)),
        );
    }
    let sk = smooth((t - begin - 1.1) / 0.6);
    if sk > 0.0 && !TAGLINE.is_empty() {
        p.text(
            Pos2::new(cx, cy + 66.0 * k),
            Align2::CENTER_TOP,
            spaced(TAGLINE),
            FontId::proportional(14.0 * k),
            rgba(244, 214, 196, sk),
        );
    }
    let qk = smooth((t - begin - 1.8) / 0.8);
    if qk > 0.0 && !QUIP.is_empty() {
        p.text(
            Pos2::new(cx, cy + 94.0 * k),
            Align2::CENTER_TOP,
            QUIP,
            FontId::proportional(15.0 * k),
            rgba(240, 204, 150, qk),
        );
    }
}

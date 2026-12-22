//! The welcome tour: the window is dimmed except for one part of it at a time, and a card beside
//! that part says what it is for.
//!
//! The parts of the window say where they are drawn with [`mark`], every frame; the tour reads
//! those places back. A part that is not on screen gets its card in the middle, without a
//! highlight, so the texts never depend on where a part is. The tour only looks: it never opens,
//! changes or reads an entry.

use std::collections::HashMap;

use egui::{
    Align, Align2, Area, Button, Color32, Context, Frame, Id, Key, Layout, Margin, Modifiers,
    Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2,
};

/// What the tour can point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Spot {
    /// The row of tabs.
    Tabs,
    /// The Options tab.
    Options,
    /// The buttons above a list (new, import, export, print, delete).
    Actions,
    /// The search box and the sort order.
    Search,
    /// The list of entries.
    List,
    /// The menu bar.
    Menu,
}

/// One card of the tour.
pub(crate) struct Step {
    /// What it points at; none for a card in the middle of the window.
    pub spot: Option<Spot>,
    pub title: &'static str,
    /// Paragraphs are separated by a blank line.
    pub text: &'static str,
}

/// The tour, in order.
pub(crate) const STEPS: [Step; 8] = [
    Step {
        spot: None,
        title: "Welcome to Mimi",
        text: "Mimi keeps your logins, notes and API keys in one encrypted vault on this \
               computer.\n\nThis tour takes about a minute. You can leave it at any time with \
               Esc, and bring it back from Options.",
    },
    Step {
        spot: Some(Spot::Tabs),
        title: "Three lists",
        text: "Logins, Notes and API keys each have a list of their own.",
    },
    Step {
        spot: Some(Spot::Actions),
        title: "Adding and moving things",
        text: "The plus button adds an entry, and the arrow beside it imports a file. Once \
               there are entries, tick some to export, print or delete them. Export and print \
               ask for your master password again.",
    },
    Step {
        spot: Some(Spot::Search),
        title: "Finding an entry",
        text: "Type to narrow the list, and use Sort to change its order. Search looks at \
               names and fields, never at passwords or keys.",
    },
    Step {
        spot: Some(Spot::List),
        title: "Your entries",
        text: "Click an entry to open and change it. The copy buttons put a password or key on \
               the clipboard, and Mimi clears it again after 30 seconds.",
    },
    Step {
        spot: Some(Spot::Options),
        title: "Options",
        text: "Here you choose the theme and how soon the vault locks itself, make and restore \
               backups, import from LastPass, change the master password and move the vault.",
    },
    Step {
        spot: Some(Spot::Menu),
        title: "Locking, and help",
        text: "File > Lock locks the vault at once (Ctrl+Shift+L). Lock it whenever you step \
               away.\n\nHelp > User guide (F1) explains everything in detail.",
    },
    Step {
        spot: None,
        title: "That's the tour",
        text: "Your vault is ready. Start with the plus button on the Logins tab.\n\nTo see \
               this tour again, use Options > Welcome tour.",
    },
];

/// The card's width, and the room kept between it and the window's edge.
const CARD_WIDTH: f32 = 340.0;
const MARGIN: f32 = 12.0;
/// The card is about this high with its longest text.
const CARD_HEIGHT: f32 = 230.0;
/// How far the highlight reaches beyond a part.
const REACH: f32 = 5.0;
const DIM: Color32 = Color32::from_black_alpha(150);

type Marks = HashMap<Spot, Rect>;

fn marks_id() -> Id {
    Id::unique("tour marks")
}

/// Say where `spot` is on screen this frame.
pub(crate) fn mark(ctx: &Context, spot: Spot, rect: Rect) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Marks>(marks_id())
            .insert(spot, rect);
    });
}

/// Forget the places; each frame starts without any, so that a part that is no longer drawn is
/// not pointed at where it was.
pub(crate) fn forget_marks(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Marks>(marks_id()));
}

fn place_of(ctx: &Context, spot: Spot) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Marks>(marks_id()))
        .and_then(|marks| marks.get(&spot).copied())
}

/// What to do about the tour when the vault has just been unlocked: whether to start it, and what
/// to record as its flag (if anything).
///
/// * A vault made just now starts it, unless the person turned it off.
/// * A flag of `Some(false)` is a request to see it again.
/// * Nothing recorded for a vault that was already there means the tour did not exist when it was
///   made: it is counted as seen, and not shown. (It is still in Options.)
pub(crate) fn on_unlock(seen: Option<bool>, creating: bool) -> (bool, Option<bool>) {
    match (seen, creating) {
        (Some(true), _) => (false, None),
        (Some(false), _) | (None, true) => (true, Some(true)),
        (None, false) => (false, Some(true)),
    }
}

/// What the user asked of the tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Stay,
    Next,
    Back,
    /// Skipped, or reached the end.
    Finish,
}

/// The tour while it is under way.
#[derive(Debug, Default)]
pub(crate) struct Tour {
    /// The card shown, an index of [`STEPS`].
    pub step: usize,
}

impl Tour {
    pub(crate) fn last(&self) -> bool {
        self.step + 1 >= STEPS.len()
    }

    /// Does what was asked of the tour: the card to show next, or `false` once it is over.
    pub(crate) fn go(&mut self, asked: Move) -> bool {
        match asked {
            Move::Stay => {}
            Move::Back => self.step = self.step.saturating_sub(1),
            Move::Next if self.last() => return false,
            Move::Next => self.step += 1,
            Move::Finish => return false,
        }
        true
    }

    /// The keys the tour takes: Right, Down and Enter go on, Left and Up go back, Esc leaves.
    /// Any other key is not for the window behind it.
    fn keys(&self, ctx: &Context) -> Move {
        let none = Modifiers::NONE;
        let (next, back, leave) = ctx.input_mut(|i| {
            let next = [Key::ArrowRight, Key::Enter, Key::ArrowDown]
                .into_iter()
                .fold(false, |any, key| i.consume_key(none, key) | any);
            let back = [Key::ArrowLeft, Key::ArrowUp]
                .into_iter()
                .fold(false, |any, key| i.consume_key(none, key) | any);
            let leave = i.consume_key(none, Key::Escape);
            i.events
                .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
            (next, back, leave)
        });
        if leave {
            Move::Finish
        } else if next {
            Move::Next
        } else if back && self.step > 0 {
            Move::Back
        } else {
            Move::Stay
        }
    }

    /// Draw the tour's card and the dimming around what it points at.
    pub(crate) fn show(&self, ctx: &Context) -> Move {
        let step = &STEPS[self.step.min(STEPS.len() - 1)];
        let screen = ctx.content_rect();
        // A part that is not on screen is described in the middle instead.
        let hole = step
            .spot
            .and_then(|spot| place_of(ctx, spot))
            .map(|rect| rect.expand(REACH).intersect(screen))
            .filter(|rect| rect.is_positive());
        let accent = ctx.global_style().visuals.selection.bg_fill;

        // The dimming also keeps clicks from reaching the window beneath.
        Area::new(Id::unique("tour dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .sense(Sense::click_and_drag())
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click_and_drag());
                let paint = ui.painter();
                let Some(h) = hole else {
                    paint.rect_filled(screen, 0.0, DIM);
                    return;
                };
                for around in [
                    Rect::from_min_max(screen.min, pos2(screen.max.x, h.top())),
                    Rect::from_min_max(pos2(screen.min.x, h.bottom()), screen.max),
                    Rect::from_min_max(pos2(screen.min.x, h.top()), pos2(h.left(), h.bottom())),
                    Rect::from_min_max(pos2(h.right(), h.top()), pos2(screen.max.x, h.bottom())),
                ] {
                    paint.rect_filled(around, 0.0, DIM);
                }
                paint.rect_stroke(h, 6.0, Stroke::new(2.5_f32, accent), StrokeKind::Outside);
            });

        let (at, pivot) = card_place(screen, hole);
        let mut asked = Move::Stay;
        // Above everything, the dimming included.
        Area::new(Id::unique("tour card"))
            .order(Order::Tooltip)
            .fixed_pos(at)
            .pivot(pivot)
            .constrain_to(screen.shrink(MARGIN))
            .show(ctx, |ui| {
                Frame::popup(ui.style())
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(CARD_WIDTH - 32.0);
                        ui.label(RichText::new(step.title).size(17.0).strong());
                        ui.add_space(6.0);
                        ui.label(step.text);
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let count = format!("{} of {}", self.step + 1, STEPS.len());
                            ui.label(RichText::new(count).weak());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let label = if self.last() { "Done" } else { "Next" };
                                let next = Button::new(RichText::new(label).strong())
                                    .fill(accent)
                                    .min_size(Vec2::new(64.0, 26.0));
                                if ui.add(next).clicked() {
                                    asked = Move::Next;
                                }
                                if self.step > 0 && ui.button("Back").clicked() {
                                    asked = Move::Back;
                                }
                                if !self.last()
                                    && ui.add(Button::new("Skip tour").frame(false)).clicked()
                                {
                                    asked = Move::Finish;
                                }
                            });
                        });
                    });
            });

        match self.keys(ctx) {
            Move::Stay => asked,
            keyed => keyed,
        }
    }
}

/// Where the card goes and which of its points sits there: beside what is highlighted, on the
/// side with the most room, or in the middle when nothing is highlighted or it fills most of the
/// window.
fn card_place(screen: Rect, hole: Option<Rect>) -> (Pos2, Align2) {
    let middle = (screen.center(), Align2::CENTER_CENTER);
    let Some(h) = hole else { return middle };
    if h.width() > screen.width() * 0.6 && h.height() > screen.height() * 0.6 {
        return (h.center(), Align2::CENTER_CENTER);
    }
    let (below, above) = (screen.bottom() - h.bottom(), h.top() - screen.top());
    let (right, left) = (screen.right() - h.right(), h.left() - screen.left());
    let x = h.center().x.clamp(
        screen.left() + CARD_WIDTH * 0.5 + MARGIN,
        screen.right() - CARD_WIDTH * 0.5 - MARGIN,
    );
    let y = h.center().y.clamp(
        screen.top() + CARD_HEIGHT * 0.5,
        screen.bottom() - CARD_HEIGHT * 0.5,
    );
    if below >= CARD_HEIGHT {
        (pos2(x, h.bottom() + MARGIN), Align2::CENTER_TOP)
    } else if above >= CARD_HEIGHT {
        (pos2(x, h.top() - MARGIN), Align2::CENTER_BOTTOM)
    } else if right >= CARD_WIDTH + 2.0 * MARGIN {
        (pos2(h.right() + MARGIN, y), Align2::LEFT_CENTER)
    } else if left >= CARD_WIDTH + 2.0 * MARGIN {
        (pos2(h.left() - MARGIN, y), Align2::RIGHT_CENTER)
    } else {
        // Nothing beside it has room: over it, and it is large.
        (h.center(), Align2::CENTER_CENTER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput};

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))
    }

    fn input(keys: &[Key]) -> RawInput {
        let mut input = RawInput {
            screen_rect: Some(screen()),
            ..RawInput::default()
        };
        for &key in keys {
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        input
    }

    /// Runs one frame; egui wants the textures it made uploaded, and a test draws nothing.
    fn run(ctx: &Context, input: RawInput, f: impl FnMut(&mut egui::Ui)) {
        let mut out = ctx.run_ui(input, f);
        out.textures_delta.clear();
    }

    fn frame(tour: &Tour, input: RawInput) -> Move {
        let ctx = Context::default();
        let mut asked = Move::Stay;
        run(&ctx, input, |ui| asked = tour.show(ui.ctx()));
        asked
    }

    #[test]
    fn every_card_says_something() {
        for step in &STEPS {
            assert!(!step.title.is_empty() && !step.text.is_empty());
        }
        assert!(STEPS[0].spot.is_none() && STEPS[STEPS.len() - 1].spot.is_none());
    }

    #[test]
    fn the_tour_starts_for_a_new_vault_and_for_a_request_only() {
        // Made just now: shown once, then recorded.
        assert_eq!(on_unlock(None, true), (true, Some(true)));
        // Asked for again in Options.
        assert_eq!(on_unlock(Some(false), false), (true, Some(true)));
        assert_eq!(on_unlock(Some(false), true), (true, Some(true)));
        // Seen, or turned off.
        assert_eq!(on_unlock(Some(true), false), (false, None));
        assert_eq!(on_unlock(Some(true), true), (false, None));
        // A vault from before the tour: not shown, and not asked about again.
        assert_eq!(on_unlock(None, false), (false, Some(true)));
    }

    #[test]
    fn keys_move_through_the_tour_and_escape_leaves_it() {
        let mut tour = Tour::default();
        assert_eq!(frame(&tour, RawInput::default()), Move::Stay);
        for key in [Key::Enter, Key::ArrowRight, Key::ArrowDown] {
            assert_eq!(frame(&tour, input(&[key])), Move::Next, "{key:?}");
        }
        assert_eq!(frame(&tour, input(&[Key::Escape])), Move::Finish);
        // There is nothing before the first card.
        assert_eq!(frame(&tour, input(&[Key::ArrowLeft])), Move::Stay);
        tour.step = 1;
        for key in [Key::ArrowLeft, Key::ArrowUp] {
            assert_eq!(frame(&tour, input(&[key])), Move::Back, "{key:?}");
        }
        tour.step = STEPS.len() - 1;
        assert!(tour.last());
    }

    #[test]
    fn moves_change_the_card_and_the_end_ends_the_tour() {
        let mut tour = Tour::default();
        assert!(tour.go(Move::Stay) && tour.step == 0);
        assert!(tour.go(Move::Back) && tour.step == 0);
        assert!(tour.go(Move::Next) && tour.step == 1);
        assert!(tour.go(Move::Back) && tour.step == 0);
        tour.step = STEPS.len() - 1;
        assert!(!tour.go(Move::Next));
        assert!(!tour.go(Move::Finish));
    }

    #[test]
    fn other_keys_are_not_for_the_window_behind() {
        let tour = Tour::default();
        let ctx = Context::default();
        let mut left = usize::MAX;
        let mut input = input(&[Key::Space]);
        input.events.push(Event::Text("x".into()));
        run(&ctx, input, |ui| {
            tour.show(ui.ctx());
            left = ui.ctx().input(|i| i.events.len());
        });
        assert_eq!(left, 0);
    }

    #[test]
    fn the_card_goes_where_there_is_room() {
        let s = screen();
        // Under a bar at the top, over one at the bottom.
        let bar = |y: f32| Rect::from_min_size(pos2(0.0, y), Vec2::new(1200.0, 40.0));
        let (at, pivot) = card_place(s, Some(bar(30.0)));
        assert_eq!(pivot, Align2::CENTER_TOP);
        assert!(at.y > 70.0);
        assert_eq!(card_place(s, Some(bar(700.0))).1, Align2::CENTER_BOTTOM);
        // Beside a tall part, on the side with room.
        let tall = |x: f32| Rect::from_min_size(pos2(x, 100.0), Vec2::new(150.0, 600.0));
        let (at, pivot) = card_place(s, Some(tall(0.0)));
        assert_eq!((at.x, pivot), (150.0 + MARGIN, Align2::LEFT_CENTER));
        let (at, pivot) = card_place(s, Some(tall(1050.0)));
        assert_eq!((at.x, pivot), (1050.0 - MARGIN, Align2::RIGHT_CENTER));
        // In the middle with nothing to point at, and over what fills the window.
        assert_eq!(card_place(s, None).1, Align2::CENTER_CENTER);
        let big = Rect::from_min_size(pos2(150.0, 60.0), Vec2::new(900.0, 700.0));
        assert_eq!(
            card_place(s, Some(big)),
            (big.center(), Align2::CENTER_CENTER)
        );
    }

    #[test]
    fn places_are_forgotten_between_frames() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(10.0, 10.0));
        mark(&ctx, Spot::Menu, rect);
        assert_eq!(place_of(&ctx, Spot::Menu), Some(rect));
        assert_eq!(place_of(&ctx, Spot::List), None);
        forget_marks(&ctx);
        assert_eq!(place_of(&ctx, Spot::Menu), None);
    }
}

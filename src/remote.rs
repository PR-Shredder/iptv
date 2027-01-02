//! Bediening met een afstandsbediening, op een tv: pijltjes, OK en terug.
//!
//! egui kan zelf ook met pijltjes, maar springt dan naar wat verborgen is en kent geen menu's of plaatsen.

use crate::{keyboard, platform};
use eframe::egui::{self, Context, Id, Key, LayerId, Order, Rect, Response, Sense, Ui, Vec2, epaint::MarginF32, vec2};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};

/// An arrow came in on a device that does not call itself a television, such as a simple box.
static SEEN: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    platform::tv() || SEEN.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// What widgets tell about themselves, by id.
#[derive(Clone, Copy, Default)]
struct Notes {
    /// Where to begin on this screen.
    start: Option<Id>,
    /// Uses left and right itself.
    sideways: Option<Id>,
    /// A menu that closes after a choice was open before this pass. egui only does that for a mouse or finger.
    menu: bool,
    /// The ring was drawn already in this pass.
    shown: bool,
    /// See `corner`.
    corner: Option<Id>,
    /// Got the focus in this pass, so it must come into view.
    moved: Option<Id>,
    /// The text field that is being typed in.
    typing: Option<Id>,
}

fn notes(ctx: &Context) -> Notes {
    ctx.data(|d| d.get_temp(Id::unique("remote"))).unwrap_or_default()
}

fn note(ctx: &Context, change: impl FnOnce(&mut Notes)) {
    ctx.data_mut(|d| change(d.get_temp_mut_or_default(Id::unique("remote"))));
}

#[derive(Default)]
pub struct Remote {
    place: Option<Id>,
    /// That place is the keyboard.
    typing: bool,
    last: Option<Id>,
    /// The focus is only on the first thing there was, until the place to begin appears.
    for_now: bool,
    /// The focus of every screen and menu, for coming back to it.
    places: HashMap<Id, Id>,
}

impl Remote {
    /// At the start of a pass. `moves` is false while there is nothing to move through.
    pub fn steer(&mut self, ctx: &Context, place: impl Hash + std::fmt::Debug, moves: bool) {
        let way = ctx.input(|i| {
            i.events.iter().rev().find_map(|e| match e {
                egui::Event::Key { key: Key::ArrowLeft, pressed: true, .. } => Some(Way::Left),
                egui::Event::Key { key: Key::ArrowRight, pressed: true, .. } => Some(Way::Right),
                egui::Event::Key { key: Key::ArrowUp, pressed: true, .. } => Some(Way::Up),
                egui::Event::Key { key: Key::ArrowDown, pressed: true, .. } => Some(Way::Down),
                _ => None,
            })
        });
        if cfg!(target_os = "android") {
            if way.is_some() && !ctx.text_edit_focused() {
                SEEN.store(true, Ordering::Relaxed);
            } else if ctx.input(|i| i.pointer.any_pressed()) {
                SEEN.store(false, Ordering::Relaxed);
            }
        }
        let menu = egui::Popup::is_any_open(ctx);
        note(ctx, |n| (n.moved, n.shown, n.menu) = (None, false, menu));
        if !active() {
            return;
        }
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        let (layer, widgets) = reachable(ctx, false);
        let place = Id::unique((place, layer));
        if self.place != Some(place) {
            // The keyboard always begins in the middle.
            let was_typing = std::mem::replace(&mut self.typing, layer.id == keyboard::layer());
            if let (Some(place), Some(last), false) = (self.place, self.last, was_typing) {
                self.places.insert(place, last);
            }
            self.place = Some(place);
            self.last = None;
            self.for_now = false;
            // What is known now still belongs to the previous screen.
            ctx.request_repaint();
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let from = widgets.iter().find(|w| Some(w.0) == focused);
        let notes = notes(ctx);
        let to = match (from, way) {
            (None, _) => {
                let known = |id: Option<&Id>| id.copied().filter(|id| widgets.iter().any(|w| w.0 == *id));
                let meant = known(self.last.as_ref()).or(known(self.places.get(&place))).or(known(notes.start.as_ref()));
                self.for_now = meant.is_none();
                meant.or(widgets.first().map(|w| w.0))
            }
            (Some(_), None) if self.for_now && widgets.iter().any(|w| Some(w.0) == notes.start) => notes.start,
            (Some((id, _)), Some(Way::Left | Way::Right)) if notes.sideways == Some(*id) => None,
            (Some((id, rect)), Some(way)) if moves => next(*id, *rect, way, &widgets).or_else(|| notes.corner.filter(|c| way == Way::Right && c != id && widgets.iter().any(|w| w.0 == *c))),
            _ => None,
        };
        // From the right side of the keyboard to what was found beside it.
        let found = || from.and_then(|(id, rect)| next(*id, *rect, Way::Right, &choices(ctx, LayerId::background(), false)));
        let to = if to.is_none() && way == Some(Way::Right) && keyboard::is_beside(ctx)
            && let Some(found) = found()
        {
            back(ctx);
            Some(found)
        } else {
            to
        };
        if way.is_some() || (to.is_some() && to == notes.start) {
            self.for_now = false;
        }
        if let Some(id) = to {
            ctx.memory_mut(|m| m.request_focus(id));
            note(ctx, |n| n.moved = Some(id));
            ctx.request_repaint();
        }
        self.last = to.or(from.map(|f| f.0)).or(self.last);
    }
}

/// Everything that can be chosen, in the order it was drawn. An open menu or question keeps the focus to itself.
fn reachable(ctx: &Context, this_pass: bool) -> (LayerId, Vec<(Id, Rect)>) {
    let top = ctx.memory(|m| m.areas().top_layer_id(Order::Foreground));
    let others: Vec<LayerId> = ctx.viewport(|v| if this_pass { &v.this_pass.widgets } else { &v.prev_pass.widgets }.layer_ids().filter(|l| l.order == Order::Foreground).collect());
    let menu = top.into_iter().chain(others).map(|l| (l, choices(ctx, l, this_pass))).find(|l| !l.1.is_empty());
    menu.unwrap_or_else(|| (LayerId::background(), choices(ctx, LayerId::background(), this_pass)))
}

fn choices(ctx: &Context, layer: LayerId, this_pass: bool) -> Vec<(Id, Rect)> {
    let screen = ctx.content_rect();
    let fits = |w: &&egui::WidgetRect| {
        let size = w.rect.size();
        // Not the picture that fills the screen, a bar behind other buttons, nor a scroll bar.
        !(w.sense.senses_drag() && size.y > 60.0) && w.enabled && w.visible && w.sense.is_focusable() && size.min_elem() > 12.0 && size.is_finite() && !(size.x > screen.width() * 0.9 && size.y > screen.height() * 0.7)
    };
    ctx.viewport(|v| {
        let all = if this_pass { &v.this_pass.widgets } else { &v.prev_pass.widgets };
        // What is out of view can be scrolled to.
        all.get_layer(layer).filter(fits).map(|w| (w.id, if w.interact_rect.size().min_elem() > 4.0 { w.interact_rect } else { w.rect })).collect()
    })
}

/// The widget that a viewer expects in this direction.
fn next(id: Id, from: Rect, way: Way, widgets: &[(Id, Rect)]) -> Option<Id> {
    // A star on a card belongs to that card, and is only reached from there.
    let inside = |a: Rect, b: Rect| a != b && b.expand(1.0).contains_rect(a);
    let score = |to: Rect| {
        // As if the direction is always to the right or down.
        let (gap, ahead, aside, shift, seen) = match way {
            Way::Right => (to.left() - from.right(), to.center().x - from.center().x, side(from.y_range(), to.y_range()), to.top() - from.top(), true),
            Way::Left => (from.left() - to.right(), from.center().x - to.center().x, side(from.y_range(), to.y_range()), to.top() - from.top(), true),
            Way::Down => (to.top() - from.bottom(), to.center().y - from.center().y, side(from.x_range(), to.x_range()), to.left() - from.left(), false),
            Way::Up => (from.top() - to.bottom(), from.center().y - to.center().y, side(from.x_range(), to.x_range()), to.left() - from.left(), false),
        };
        // Sideways stays on its own row, unless there is something else close by.
        (ahead > 0.5 && gap > -6.0 && !(seen && aside > 120.0)).then_some(gap.max(0.0) + aside * if seen { 12.0 } else { 3.0 } + shift.abs() * 0.05)
    };
    let others = || widgets.iter().filter(|w| w.0 != id);
    let free = others().filter(|w| !inside(w.1, from) && !inside(from, w.1) && !others().any(|o| o.0 != w.0 && inside(w.1, o.1)));
    let best = free.filter_map(|w| Some((score(w.1)?, w.0))).min_by(|a, b| a.0.total_cmp(&b.0));
    // Within a card, and back out of it.
    let related = || {
        let ahead = |to: Rect| match way {
            Way::Right => to.center().x > from.center().x + 1.0,
            Way::Left => to.center().x < from.center().x - 1.0,
            _ => false,
        };
        others().find(|w| (inside(w.1, from) || inside(from, w.1)) && ahead(w.1)).map(|w| w.0)
    };
    // From a star, left is its card and not the one before.
    if way == Way::Left && others().any(|w| inside(from, w.1)) { related() } else { best.map(|b| b.1).or_else(related) }
}

/// The distance between two ranges, 0 when they overlap.
fn side(a: egui::Rangef, b: egui::Rangef) -> f32 {
    (b.min - a.max).max(a.min - b.max).max(0.0)
}

/// The remote begins here on this screen, and not at the first button.
pub fn start_here(response: &Response) {
    note(&response.ctx, |n| n.start = Some(response.id));
}

/// This widget uses left and right itself, such as a slider.
pub fn keeps_sideways(response: &Response, keeps: bool) {
    if response.has_focus() {
        note(&response.ctx, |n| n.sideways = keeps.then_some(response.id));
    }
}

/// The menu that is open now has several things to choose, so it stays.
pub fn menu_stays(ctx: &Context) {
    note(ctx, |n| n.menu = false);
}

/// Where right leads when there is nothing else there: the small picture in the corner.
pub fn corner(response: &Response) {
    note(&response.ctx, |n| n.corner = Some(response.id));
}

/// The buttons of a remote that egui has no name for; see `WithRemote` in platform.rs.
pub const FASTER: Key = Key::F31;
pub const SLOWER: Key = Key::F32;

/// At the end of the contents of a scroll area: brings a newly chosen widget into view, with a part of what is next to it.
pub fn follow(ui: &Ui, room: impl Into<MarginF32>) {
    if let Some(rect) = moved_within(ui, ui.min_rect()) {
        ui.scroll_to_rect(rect + room.into(), None);
    }
}

/// The same where things can be wider than the screen: of those, `most` is enough.
pub fn follow_to(ui: &Ui, room: impl Into<MarginF32>, most: f32) {
    if let Some(rect) = moved_within(ui, Rect::EVERYTHING) {
        ui.scroll_to_rect(rect.with_max_x(rect.right().min(rect.left() + most)) + room.into(), None);
    }
}

/// The same for a page: what fits on its first screen shows the page from the top.
pub fn follow_page(ui: &Ui, room: impl Into<MarginF32>) {
    let page = ui.min_rect();
    if let Some(rect) = moved_within(ui, page) {
        let first = rect.bottom() + 30.0 - page.top() <= ui.clip_rect().height();
        ui.scroll_to_rect(if first { rect.with_min_y(page.top()) } else { rect + room.into() }, None);
    }
}

fn moved_within(ui: &Ui, area: Rect) -> Option<Rect> {
    let id = notes(ui.ctx()).moved?;
    let widget = ui.ctx().viewport(|v| v.this_pass.widgets.get(id).copied())?;
    (widget.layer_id == ui.layer_id() && area.expand(2.0).contains(widget.rect.center())).then_some(widget.rect)
}

/// At the end of a pass, or before something is drawn on top: shows where you are, also on buttons that look the same with and without focus.
pub fn show(ctx: &Context) {
    if active() && notes(ctx).menu && ctx.input(|i| i.key_pressed(Key::Enter)) {
        egui::Popup::close_all(ctx);
    }
    if !active() || notes(ctx).shown {
        return;
    }
    let Some(widget) = ctx.memory(|m| m.focused()).and_then(|id| ctx.viewport(|v| v.this_pass.widgets.get(id).copied())) else {
        if !reachable(ctx, true).1.is_empty() {
            ctx.request_repaint();
        }
        return;
    };
    if widget.layer_id.id == keyboard::layer() {
        // A chosen key turns white.
        return;
    }
    note(ctx, |n| n.shown = true);
    let (size, rect) = (widget.rect.size(), widget.rect.intersect(widget.interact_rect));
    let is_round = size.y <= 52.0 || (size.x - size.y).abs() < 2.0;
    // The rows of a menu are not round, and have their text close to the side.
    let radius = if is_round && !egui::Popup::is_any_open(ctx) { size.y / 2.0 } else { 12.0 };
    let painter = ctx.layer_painter(widget.layer_id).with_clip_rect(rect.expand(7.0));
    // Dark between the button and the ring, or a white button would hide it.
    for (away, color) in [(1.5, egui::Color32::BLACK), (4.5, egui::Color32::WHITE)] {
        painter.rect_stroke(widget.rect.expand(away), radius + away, egui::Stroke::new(3.0, color), egui::StrokeKind::Middle);
    }
}

/// A text field. With a remote, OK opens it: the keyboard would be in the way while passing by.
/// On a television that is the keyboard of this app, and elsewhere the one of the system.
pub fn text_field(ui: &mut Ui, size: impl Into<Vec2>, text: &mut String, kind: Kind, field: impl FnOnce(&mut String) -> egui::TextEdit<'_>) -> Response {
    let size = size.into();
    if !active() {
        return ui.add_sized(size, field(text));
    }
    let key = ui.next_auto_id();
    let ctx = ui.ctx().clone();
    let name = ctx.data_mut(|d| d.remove_temp::<String>(Id::unique("field name"))).unwrap_or_default();
    let typing = notes(&ctx).typing == Some(key);
    let own = platform::tv();
    let changed = own && keyboard::take(&ctx, key, text);
    let mut response = ui.add_sized(size, field(text).interactive(typing && !own));
    if changed {
        response.mark_changed();
    }
    let button = key.with("open");
    if !typing || own {
        let opener = ui.interact(response.rect, button, Sense::click());
        if typing && own {
            keyboard::is_for(&opener);
        } else if opener.clicked() {
            if own {
                keyboard::open(&ctx, key, name, text, kind);
            }
            note(&ctx, |n| n.typing = Some(key));
            ctx.request_repaint();
        }
    } else if response.lost_focus() {
        note(&ctx, |n| n.typing = None);
        // After Enter; an arrow already went somewhere.
        if ctx.memory(|m| m.focused()).is_none() {
            ctx.memory_mut(|m| m.request_focus(button));
        }
    } else if response.has_focus() {
        keeps_sideways(&response, true);
    } else {
        response.request_focus();
    }
    response
}

/// What the next text field is for. The keyboard shows it, because it covers the field itself.
pub fn name_field(ctx: &Context, name: &str) {
    if active() {
        ctx.data_mut(|d| d.insert_temp(Id::unique("field name"), name.to_owned()));
    }
}

/// What is typed in a field, for the right keys.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Kind {
    #[default]
    Text,
    Address,
    Password,
}

/// At the end of a pass: the keyboard on a television, when a field is open.
pub fn show_keyboard(ctx: &Context) {
    if keyboard::show(ctx) {
        note(ctx, |n| n.typing = None);
    }
}

/// Room for the keyboard next to what is typed for. True while it is there.
pub fn keyboard_in(ctx: &Context, place: Rect) -> bool {
    keyboard::put(ctx, place)
}

/// Whether "back" only had to close the text field or menu that is open.
pub fn back(ctx: &Context) -> bool {
    if egui::Popup::is_any_open(ctx) {
        egui::Popup::close_all(ctx);
        return true;
    }
    if keyboard::close(ctx) {
        note(ctx, |n| n.typing = None);
        return true;
    }
    let typing = active() && notes(ctx).typing.is_some() && ctx.text_edit_focused();
    if typing {
        ctx.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
        note(ctx, |n| n.typing = None);
    }
    typing
}

/// Room for a part of the next card or row.
pub const CARD: Vec2 = vec2(70.0, 34.0);

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn moves_like_a_viewer_expects() {
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(w, h));
        // Tabs, a hero with two buttons, a row title with a button on the right, two rows of cards, a list row with a star.
        let named = [
            ("tab", at(300.0, 20.0, 90.0, 38.0)),
            ("play", at(40.0, 300.0, 120.0, 46.0)),
            ("info", at(170.0, 300.0, 110.0, 46.0)),
            ("all", at(860.0, 380.0, 44.0, 40.0)),
            ("a1", at(40.0, 430.0, 160.0, 270.0)),
            ("a2", at(200.0, 430.0, 160.0, 270.0)),
            ("a2 star", at(300.0, 440.0, 44.0, 44.0)),
            ("a3", at(360.0, 430.0, 160.0, 270.0)),
            ("b1", at(40.0, 760.0, 190.0, 120.0)),
            ("b2", at(230.0, 760.0, 190.0, 120.0)),
            ("row", at(40.0, 1000.0, 400.0, 80.0)),
            ("row star", at(380.0, 1018.0, 44.0, 44.0)),
        ];
        let widgets = named.map(|(name, rect)| (Id::unique(name), rect));
        let go = |from: &str, way| {
            let (id, rect) = widgets[named.iter().position(|n| n.0 == from).unwrap()];
            next(id, rect, way, &widgets).map_or("", |id| named[widgets.iter().position(|w| w.0 == id).unwrap()].0)
        };
        use Way::*;
        for (from, way, to) in [
            ("tab", Down, "info"),
            ("play", Right, "info"),
            ("play", Down, "a1"),
            ("play", Left, ""),
            ("a1", Right, "a2"),
            ("a2", Right, "a3"),
            ("a3", Left, "a2"),
            ("a3", Up, "info"),
            ("a2", Down, "b2"),
            ("b1", Up, "a1"),
            ("b2", Down, "row"),
            ("row", Right, "row star"),
            ("row star", Left, "row"),
            ("row star", Up, "b2"),
        ] {
            assert_eq!(go(from, way), to, "{from} {way:?}");
        }
    }

    /// A television without a screen: every button press is a pass, as in the app.
    struct Couch {
        ctx: Context,
        remote: Remote,
        text: String,
        pressed: Vec<&'static str>,
    }

    impl Couch {
        fn pass(&mut self, place: &str, key: Option<Key>) {
            let events = key.into_iter().flat_map(|key| [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE })).collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(960.0, 540.0))), events, ..Default::default() };
            let (remote, text, pressed) = (&mut self.remote, &mut self.text, &mut self.pressed);
            let mut output = self.ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                remote.steer(&ctx, place, true);
                pressed.clear();
                let mut row = |ui: &mut Ui, names: &[&'static str]| {
                    ui.horizontal(|ui| {
                        for name in names {
                            let response = ui.push_id((place, name), |ui| ui.add_sized([140.0, 40.0], egui::Button::new(*name))).inner;
                            if *name == "play" {
                                start_here(&response);
                            }
                            if response.clicked() {
                                pressed.push(name);
                            }
                        }
                    });
                };
                row(ui, &["home", "films", "live"]);
                if place == "form" {
                    name_field(&ctx, "Server");
                    text_field(ui, [400.0, 40.0], text, Kind::Address, |t| egui::TextEdit::singleline(t));
                }
                row(ui, &["play", "info"]);
                show_keyboard(&ctx);
                show(&ctx);
            });
            output.textures_delta.clear();
        }

        /// What is chosen after these presses, each followed by a moment without any.
        fn press(&mut self, place: &str, keys: &[Key]) -> Option<Id> {
            for key in keys {
                self.pass(place, Some(*key));
                self.pass(place, None);
            }
            self.ctx.memory(|m| m.focused())
        }
    }

    #[test]
    fn a_viewer_never_loses_the_choice() {
        SEEN.store(true, Ordering::Relaxed);
        let mut couch = Couch { ctx: Context::default(), remote: Remote::default(), text: String::new(), pressed: vec![] };
        (0..4).for_each(|_| couch.pass("start", None));
        let play = couch.press("start", &[]).expect("begins somewhere");
        couch.pass("start", Some(Key::Enter));
        assert_eq!(couch.pressed, ["play"], "begins at the button that matters, not at the first one");
        let info = couch.press("start", &[Key::ArrowRight]).unwrap();
        assert_ne!(info, play);
        assert_eq!(couch.press("start", &[Key::ArrowRight, Key::ArrowDown]), Some(info), "nothing there: the choice stays");
        assert_ne!(couch.press("start", &[Key::ArrowUp]), Some(info));
        assert_eq!(couch.press("start", &[Key::ArrowDown]), Some(info));
        // Another screen begins at its own place, and coming back gives the old one.
        (0..4).for_each(|_| couch.pass("other", None));
        assert!(couch.press("other", &[Key::ArrowLeft]).is_some());
        (0..4).for_each(|_| couch.pass("start", None));
        assert_eq!(couch.press("start", &[]), Some(info));
        // Whatever is pressed, in whatever order, something is chosen.
        for i in 0..200_usize {
            let key = [Key::ArrowLeft, Key::ArrowUp, Key::ArrowRight, Key::ArrowDown][(i * i + i / 3) % 4];
            assert!(couch.press("start", &[key]).is_some(), "after press {i}");
        }
    }
}

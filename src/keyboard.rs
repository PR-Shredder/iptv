//! Toetsenbord in de app zelf, alleen op een tv: dat van Android bedekt het hele scherm en werkt slecht met pijltjes.

use crate::app::{ACCENT, glyph_font, icons, semibold};
use crate::remote::{self, Kind};
use eframe::egui::{self, Align2, Color32, Context, Event, FontId, Id, Key, Modifiers, Order, Rect, Response, Sense, Ui, pos2, vec2};

const LETTERS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm._@"];
const SIGNS: [&str; 4] = ["1234567890", "!#$%&*()+=", "/:;,?'\"~^|", "<>[]{}\\`€_"];
const ROW: f32 = 46.0;
const GAP: f32 = 6.0;
const PAD: f32 = 16.0;

/// The open keyboard, kept in egui's memory because every screen has its own fields.
#[derive(Clone, Default)]
struct Board {
    field: Option<Id>,
    /// Back to this one afterwards.
    opener: Option<Id>,
    /// What the field is for.
    name: String,
    text: String,
    kind: Kind,
    changed: bool,
    capitals: bool,
    signs: bool,
    readable: bool,
    /// The field and the place for the keyboard were drawn in this pass.
    alive: bool,
    place: Option<Rect>,
    beside: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    Add(&'static str),
    Letter(char),
    Erase,
    Clear,
    Capitals,
    Signs,
    Readable,
    Done,
}

impl Board {
    /// True when the viewer is done.
    fn press(&mut self, press: Press) -> bool {
        let before = self.text.len();
        match press {
            Press::Add(text) => self.text.push_str(text),
            Press::Letter(c) => {
                if self.capitals { self.text.extend(c.to_uppercase()) } else { self.text.push(c) }
                // For one letter, as everywhere else.
                self.capitals = false;
            }
            Press::Erase => drop(self.text.pop()),
            Press::Clear => self.text.clear(),
            Press::Capitals => self.capitals = !self.capitals,
            Press::Signs => self.signs = !self.signs,
            Press::Readable => self.readable = !self.readable,
            Press::Done => return true,
        }
        self.changed |= self.text.len() != before;
        false
    }
}

fn with<T>(ctx: &Context, work: impl FnOnce(&mut Board) -> T) -> T {
    ctx.data_mut(|d| work(d.get_temp_mut_or_default(Id::unique("keyboard"))))
}

pub fn open(ctx: &Context, field: Id, name: String, text: &str, kind: Kind) {
    with(ctx, |b| *b = Board { field: Some(field), name, text: text.to_owned(), kind, alive: true, ..Default::default() });
}

/// Brings what was typed to its field. True when that is something new.
pub fn take(ctx: &Context, field: Id, text: &mut String) -> bool {
    with(ctx, |b| {
        let changed = b.field == Some(field) && std::mem::take(&mut b.changed);
        if changed {
            text.clone_from(&b.text);
        }
        changed
    })
}

pub fn is_for(opener: &Response) {
    with(&opener.ctx, |b| (b.alive, b.opener) = (true, Some(opener.id)));
}

pub fn put(ctx: &Context, place: Rect) -> bool {
    with(ctx, |b| {
        b.place = b.field.is_some().then_some(place);
        b.field.is_some()
    })
}

pub fn layer() -> Id {
    Id::unique("keyboard keys")
}

pub fn is_beside(ctx: &Context) -> bool {
    with(ctx, |b| b.field.is_some() && b.beside)
}

pub fn close(ctx: &Context) -> bool {
    let (was_open, opener) = with(ctx, |b| (b.field.take().is_some(), b.opener));
    if was_open && let Some(opener) = opener {
        ctx.memory_mut(|m| m.request_focus(opener));
    }
    was_open
}

/// True when it closed.
pub fn show(ctx: &Context) -> bool {
    let mut board = with(ctx, |b| b.clone());
    if board.field.is_none() {
        return false;
    }
    if !board.alive {
        // Its screen is gone.
        with(ctx, |b| *b = Board::default());
        return true;
    }
    let mut done = false;
    // A real keyboard works too. What it types must not press the chosen key as well.
    for text in ctx.input(|i| i.events.iter().filter_map(|e| if let Event::Text(t) | Event::Paste(t) = e { Some(t.clone()) } else { None }).collect::<Vec<_>>()) {
        board.text.push_str(&text);
        board.changed = true;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
        board.press(Press::Erase);
    }
    done |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));

    let screen = ctx.content_rect();
    let beside = board.place.take();
    board.beside = beside.is_some();
    let rows = 5.0 + if board.kind == Kind::Address { 1.0 } else { 0.0 };
    let name = if beside.is_none() && !board.name.is_empty() { 26.0 } else { 0.0 };
    let line = if beside.is_none() { name + 52.0 } else { 0.0 };
    let height = PAD * 2.0 + line + rows * (ROW + GAP) - GAP;
    let rect = beside.map_or_else(
        || Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 18.0 - height / 2.0), vec2(680.0_f32.min(screen.width() - 24.0), height)),
        |place| Rect::from_min_size(place.min, vec2(place.width(), height)),
    );
    egui::Area::new(layer()).order(Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        ui.painter().rect_filled(rect, 20.0, Color32::from_rgb(0x1E, 0x1E, 0x21));
        let inner = rect.shrink(PAD);
        if name > 0.0 {
            ui.painter().text(inner.min + vec2(2.0, 8.0), Align2::LEFT_CENTER, &board.name, FontId::new(15.0, semibold()), Color32::from_gray(200));
        }
        if line > 0.0 {
            typed(ui, Rect::from_min_max(inner.min + vec2(0.0, name), pos2(inner.right(), inner.top() + line - 12.0)), &board);
        }
        for press in keys(ui, inner.with_min_y(inner.top() + line), &board) {
            done |= board.press(press);
        }
    });
    if board.changed || done {
        ctx.request_repaint();
    }
    board.alive = false;
    with(ctx, |b| *b = board);
    // The last key may still have to reach the field, which takes it in the next pass.
    done && !with(ctx, |b| b.changed) && close(ctx)
}

/// What is typed, because the field itself can be behind the keyboard.
fn typed(ui: &Ui, rect: Rect, board: &Board) {
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 10.0, Color32::BLACK);
    let shown = if board.kind == Kind::Password && !board.readable { "•".repeat(board.text.chars().count()) } else { board.text.clone() };
    let galley = painter.layout_no_wrap(shown, FontId::proportional(18.0), Color32::WHITE);
    // The end stays in view.
    let left = (rect.left() + 14.0).min(rect.right() - 20.0 - galley.size().x);
    let end = left + galley.size().x + 2.0;
    painter.galley(pos2(left, rect.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    painter.rect_filled(Rect::from_center_size(pos2(end, rect.center().y), vec2(2.0, 22.0)), 1.0, ACCENT);
}

fn keys(ui: &mut Ui, area: Rect, board: &Board) -> Vec<Press> {
    let mut pressed = vec![];
    let unit = (area.width() + GAP) / 10.0;
    let place = |row: usize, from: f32, wide: f32| Rect::from_min_size(area.min + vec2(from * unit, row as f32 * (ROW + GAP)), vec2(wide * unit - GAP, ROW));
    for (y, row) in if board.signs { SIGNS } else { LETTERS }.into_iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            let text = if board.capitals { c.to_uppercase().to_string() } else { c.to_string() };
            let response = key(ui, place(y, x as f32, 1.0), &text, &text, Look::Key);
            if c == 'g' || (board.signs && c == ',') {
                remote::start_here(&response);
            }
            if response.clicked() {
                pressed.push(Press::Letter(c));
            }
        }
    }
    let mut row = 4;
    let mut line = |ui: &mut Ui, row: usize, keys: &[(f32, &str, &str, Look, Press)]| {
        let mut from = 0.0;
        for (wide, text, label, look, press) in keys {
            if key(ui, place(row, from, *wide), text, label, *look).clicked() {
                pressed.push(*press);
            }
            from += wide;
        }
    };
    if board.kind == Kind::Address {
        let add = |wide, text: &'static str| (wide, text, text, Look::Key, Press::Add(text));
        line(ui, row, &[add(2.0, "http://"), add(2.0, "https://"), add(1.0, ":"), add(1.0, "/"), add(1.0, "www."), add(1.0, ".com"), add(1.0, ".net"), add(1.0, ".nl")]);
        row += 1;
    }
    let on = |on| if on { Look::On } else { Look::Key };
    let signs = (1.5, if board.signs { "abc" } else { "#+=" }, t!("Letters or signs", "Letters of tekens"), Look::Key, Press::Signs);
    let space = t!("space", "spatie");
    let erase = (1.25, icons::ERASE, t!("Erase", "Wissen"), Look::Icon, Press::Erase);
    let clear = (1.25, icons::TRASH, t!("Erase everything", "Alles wissen"), Look::Icon, Press::Clear);
    let done = (2.0, t!("Done", "Klaar"), t!("Done", "Klaar"), Look::Done, Press::Done);
    let capitals = (1.25, icons::CAPITALS, t!("Capital letter", "Hoofdletter"), if board.capitals { Look::IconOn } else { Look::Icon }, Press::Capitals);
    if board.kind == Kind::Password {
        line(ui, row, &[capitals, signs, (1.25, space, space, Look::Key, Press::Add(" ")), (1.5, t!("show", "toon"), t!("Show the password", "Wachtwoord tonen"), on(board.readable), Press::Readable), erase, clear, done]);
    } else {
        line(ui, row, &[capitals, signs, (2.75, space, space, Look::Key, Press::Add(" ")), erase, clear, done]);
    }
    pressed
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Key,
    On,
    Icon,
    IconOn,
    Done,
}

/// The chosen key turns white, which is easy to follow from a couch.
fn key(ui: &mut Ui, rect: Rect, text: &str, label: &str, look: Look) -> Response {
    let response = ui.interact(rect, ui.scope_id().with((rect.min.x as i32, rect.min.y as i32)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let chosen = response.has_focus();
    let (fill, color) = match look {
        _ if chosen => (Color32::WHITE, Color32::BLACK),
        Look::Done => (ACCENT, Color32::WHITE),
        Look::On | Look::IconOn => (Color32::from_gray(200), Color32::BLACK),
        _ => (Color32::from_rgb(0x36, 0x36, 0x3A), Color32::WHITE),
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    let mut font = match look {
        Look::Icon | Look::IconOn => glyph_font(17.0),
        _ if text.chars().count() == 1 => FontId::new(20.0, semibold()),
        _ => FontId::new(15.0, semibold()),
    };
    let width = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), color).size().x;
    font.size *= ((rect.width() - 6.0) / width).min(1.0);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    response
}

#[cfg(test)]
mod tests {
    use super::{Board, LETTERS, Press, SIGNS};

    #[test]
    fn types_what_is_pressed() {
        let mut board = Board::default();
        for press in [Press::Add("http://"), Press::Capitals, Press::Letter('t'), Press::Letter('v'), Press::Letter('€'), Press::Erase, Press::Letter('1')] {
            assert!(!board.press(press));
        }
        assert_eq!(board.text, "http://Tv1");
        assert!(std::mem::take(&mut board.changed));
        board.press(Press::Signs);
        assert!(!board.changed, "another page is no new text");
        board.press(Press::Clear);
        assert!(board.changed && board.text.is_empty());
        assert!(board.press(Press::Done));
    }

    #[test]
    fn can_type_every_address_and_password() {
        let keys: String = LETTERS.concat() + &SIGNS.concat();
        assert!(LETTERS.iter().chain(&SIGNS).all(|row| row.chars().count() == 10));
        for c in ' '..='~' {
            assert!(c == ' ' || keys.contains(c.to_ascii_lowercase()), "{c}");
        }
    }
}

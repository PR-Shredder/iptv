//! Eigen vensterrand op de computer: knoppen, verslepen en de grootte aanpassen.

use crate::app::{BADGE, glass_tint};
use crate::glass;
use eframe::egui::viewport::ResizeDirection;
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Rect, Sense, Stroke, Ui, Vec2, ViewportCommand, pos2, vec2};

const BUTTON: f32 = 38.0;
/// Room for the three buttons, including the space to the window's edge.
pub const BUTTONS_WIDTH: f32 = 3.0 * BUTTON + 12.0;

/// Android has no window, and a full screen has no edge.
pub fn has_frame(ctx: &egui::Context) -> bool {
    !crate::platform::tv() && !cfg!(target_os = "android") && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

pub fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Moves the window; a double click maximizes it. Add this before the buttons that lie on top of it.
pub fn drag_area(ui: &Ui, area: Rect) {
    let ctx = ui.ctx();
    if !has_frame(ctx) {
        return;
    }
    let response = ui.interact(area, ui.scope_id().with("move window"), Sense::click_and_drag());
    if response.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
    } else if response.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Minimize, maximize and close, in the top right corner around the height `middle`.
pub fn buttons(ui: &Ui, area: Rect, middle: f32) {
    let ctx = ui.ctx();
    if !has_frame(ctx) {
        return;
    }
    let pill = Rect::from_center_size(pos2(area.right() - 12.0 - 1.5 * BUTTON, middle), vec2(3.0 * BUTTON, BUTTON));
    ui.painter().add(glass::shape(pill, BUTTON / 2.0, glass_tint(), ui.opacity()));
    let maximized = is_maximized(ctx);
    let labels = [t!("Minimize", "Minimaliseren"), if maximized { t!("Restore", "Vorig formaat") } else { t!("Maximize", "Maximaliseren") }, t!("Close", "Sluiten")];
    for (i, label) in labels.into_iter().enumerate() {
        let center = pos2(area.right() - BUTTONS_WIDTH + (i as f32 + 0.5) * BUTTON, middle);
        let rect = Rect::from_center_size(center, Vec2::splat(BUTTON));
        let response = ui.interact(rect, ui.scope_id().with(("window button", i)), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let painter = ui.painter();
        if response.hovered() || response.has_focus() {
            painter.circle_filled(center, 16.0, if i == 2 { BADGE } else { Color32::from_white_alpha(40) });
        }
        let stroke = Stroke::new(1.4, Color32::from_white_alpha(if response.hovered() { 255 } else { 200 }));
        let r = 4.5;
        match i {
            0 => {
                painter.line_segment([center - vec2(r, 0.0), center + vec2(r, 0.0)], stroke);
            }
            1 if maximized => {
                let front = Rect::from_center_size(center + vec2(-1.2, 1.2), Vec2::splat(7.5));
                painter.rect_stroke(front, 1.5, stroke, egui::StrokeKind::Middle);
                let (right, top) = (front.right() + 2.6, front.top() - 2.6);
                painter.line(vec![pos2(front.left() + 2.6, top), pos2(right, top), pos2(right, front.bottom() - 2.6)], stroke);
            }
            1 => {
                painter.rect_stroke(Rect::from_center_size(center, Vec2::splat(2.0 * r)), 2.0, stroke, egui::StrokeKind::Middle);
            }
            _ => {
                painter.line_segment([center - Vec2::splat(r), center + Vec2::splat(r)], stroke);
                painter.line_segment([center + vec2(-r, r), center + vec2(r, -r)], stroke);
            }
        }
        if response.on_hover_text(label).clicked() {
            ctx.send_viewport_cmd(match i {
                0 => ViewportCommand::Minimized(true),
                1 => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Close,
            });
        }
    }
}

/// The thin edge that changes the size. Add this last, so it lies on top of everything.
pub fn resize_edges(ui: &Ui, area: Rect) {
    let ctx = ui.ctx();
    if !has_frame(ctx) || is_maximized(ctx) {
        return;
    }
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 12.0;
    use ResizeDirection::*;
    let (l, r, t, b) = (area.left(), area.right(), area.top(), area.bottom());
    let rect = |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    for (i, (rect, direction, cursor)) in [
        (rect(l, t, r, t + EDGE), North, CursorIcon::ResizeNorth),
        (rect(l, b - EDGE, r, b), South, CursorIcon::ResizeSouth),
        (rect(l, t, l + EDGE, b), West, CursorIcon::ResizeWest),
        (rect(r - EDGE, t, r, b), East, CursorIcon::ResizeEast),
        (rect(l, t, l + CORNER, t + CORNER), NorthWest, CursorIcon::ResizeNorthWest),
        (rect(r - CORNER, t, r, t + CORNER), NorthEast, CursorIcon::ResizeNorthEast),
        (rect(l, b - CORNER, l + CORNER, b), SouthWest, CursorIcon::ResizeSouthWest),
        (rect(r - CORNER, b - CORNER, r, b), SouthEast, CursorIcon::ResizeSouthEast),
    ]
    .into_iter()
    .enumerate()
    {
        let response = ui.interact(rect, ui.scope_id().with(("window edge", i)), Sense::drag()).on_hover_and_drag_cursor(cursor);
        if response.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

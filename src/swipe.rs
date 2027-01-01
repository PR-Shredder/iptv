//! Een vinger die over een rij omhoog of omlaag gaat, verschuift de pagina en niet de rij.

use eframe::egui::{Id, Sense, Ui, scroll_area::ScrollAreaOutput};

/// After a page with rows that scroll sideways: egui gives a drag to the innermost scroll area, whatever its direction.
pub fn to_page<R>(ui: &Ui, page: &ScrollAreaOutput<R>) {
    let ctx = ui.ctx();
    let decided = Id::unique("swipe decided");
    let Some(id) = ctx.dragged_id() else {
        ctx.data_mut(|d| d.remove::<bool>(decided));
        return;
    };
    let area = page.id.with("area");
    let is_row = ctx.viewport(|v| {
        let widget = v.this_pass.widgets.get(id);
        widget.is_some_and(|w| w.sense == Sense::DRAG && w.layer_id == ui.layer_id() && page.inner_rect.contains(w.interact_rect.center()))
    });
    let moved = ctx.input(|i| i.pointer.total_drag_delta()).unwrap_or_default();
    if id == area || !is_row || moved.length() < 6.0 || ctx.data(|d| d.get_temp(decided)) == Some(true) {
        return;
    }
    // Only once, so that a sideways swipe may waver.
    ctx.data_mut(|d| d.insert_temp(decided, true));
    if moved.y.abs() > moved.x.abs() {
        ctx.set_dragged_id(area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, RawInput, Rect, ScrollArea, TouchPhase, Vec2, pos2, vec2};

    /// How far the page and the row in it moved after a swipe that starts on the row.
    fn swipe(steps: &[Vec2]) -> (f32, f32) {
        let ctx = egui::Context::default();
        let mut at = pos2(150.0, 200.0);
        let mut moved = (0.0, 0.0);
        let mut pass = |event: Option<(TouchPhase, egui::Pos2)>, time: f64| {
            let events = event.map_or(vec![], |(phase, pos)| {
                let touch = Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(0), phase, pos, force: None };
                let button = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
                match phase {
                    TouchPhase::Start => vec![touch, Event::PointerMoved(pos), button(true)],
                    TouchPhase::Move => vec![touch, Event::PointerMoved(pos)],
                    _ => vec![touch, button(false), Event::PointerGone],
                }
            });
            let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0))), time: Some(time), events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                let page = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.add_space(100.0);
                    let row = ScrollArea::horizontal().id_salt("row").show(ui, |ui| {
                        ui.horizontal(|ui| (0..20).for_each(|_| _ = ui.allocate_exact_size(vec2(100.0, 250.0), Sense::click())));
                    });
                    ui.add_space(900.0);
                    row.state.clamped_offset().x
                });
                moved = (page.state.clamped_offset().y, page.inner);
                to_page(ui, &page);
            });
            output.textures_delta.clear();
        };
        pass(None, 0.0);
        // From the first touch on, egui knows that there is a touch screen.
        pass(Some((TouchPhase::Start, at)), 0.05);
        pass(Some((TouchPhase::End, at)), 0.1);
        pass(Some((TouchPhase::Start, at)), 0.2);
        for (i, step) in steps.iter().enumerate() {
            at += *step;
            pass(Some((TouchPhase::Move, at)), 0.3 + i as f64 * 0.1);
        }
        pass(None, 2.0);
        moved
    }

    #[test]
    fn a_swipe_moves_the_page_or_the_row() {
        let (page, row) = swipe(&[vec2(-2.0, -10.0), vec2(-4.0, -40.0), vec2(-30.0, -40.0)]);
        assert!(page > 70.0 && row < 5.0, "up: page {page}, row {row}");
        let (page, row) = swipe(&[vec2(-10.0, -2.0), vec2(-40.0, -4.0), vec2(-40.0, -60.0)]);
        assert!(page < 5.0 && row > 70.0, "sideways: page {page}, row {row}");
    }
}

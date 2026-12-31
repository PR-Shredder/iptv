//! Het afspeelscherm.

use crate::app::{ACCENT, icon, icon_button, icons};
use crate::db::{Item, Kind};
use crate::platform;
use crate::vlc::{Player, State, Vlc};
use eframe::egui::{self, Color32, Key, Rect, RichText, Sense, Ui, Vec2};
use std::time::{Duration, Instant};

pub struct PlayerScreen {
    item: Item,
    /// The series this episode belongs to.
    pub parent: Option<Item>,
    player: Option<Player>,
    texture: Option<egui::TextureHandle>,
    aspect: f32,
    error: Option<String>,
    position: i64,
    length: i64,
    /// Slider value while dragging.
    dragging: Option<i64>,
    controls_until: Instant,
    saved: Instant,
    has_played: bool,
    paused: bool,
    suspended: bool,
}

pub enum Outcome {
    Close,
    /// Store this position and length.
    Save(i64, i64),
}

impl PlayerScreen {
    pub fn new(item: Item, parent: Option<Item>, start: i64, vlc: &anyhow::Result<&'static Vlc>, ctx: &egui::Context) -> Self {
        let now = Instant::now();
        let mut screen = Self {
            item,
            parent,
            player: None,
            texture: None,
            aspect: 1.0,
            error: None,
            position: start,
            length: 0,
            dragging: None,
            controls_until: now + Duration::from_secs(4),
            saved: now,
            has_played: false,
            paused: false,
            suspended: false,
        };
        platform::keep_awake(true);
        screen.start(vlc, ctx);
        screen
    }

    fn is_live(&self) -> bool {
        self.item.kind == Kind::Live
    }

    pub fn key(&self) -> &str {
        &self.item.key
    }

    fn start(&mut self, vlc: &anyhow::Result<&'static Vlc>, ctx: &egui::Context) {
        self.error = None;
        self.paused = false;
        let started = match vlc {
            Ok(vlc) => {
                let ctx = ctx.clone();
                vlc.play(&self.item.url, if self.is_live() { 0 } else { self.position }, move || ctx.request_repaint())
            }
            Err(error) => Err(anyhow::anyhow!("{error}")),
        };
        match started {
            Ok(player) => self.player = Some(player),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Position and length to store, or nothing when it never played: a failed start must not overwrite the old position.
    pub fn progress(&self) -> Option<(i64, i64)> {
        self.has_played.then_some(if self.is_live() { (0, 0) } else { (self.position, self.length) })
    }

    pub fn ui(&mut self, ui: &mut Ui, vlc: &anyhow::Result<&'static Vlc>) -> Vec<Outcome> {
        let ctx = ui.ctx().clone();
        let mut outcomes = vec![];
        // Keeps the clock and the hiding of the controls going when no pictures arrive.
        ctx.request_repaint_after(Duration::from_millis(250));
        if std::mem::take(&mut self.suspended) {
            self.start(vlc, &ctx);
        }
        self.update(&mut outcomes);

        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);
        self.draw_picture(ui, area);

        // Mouse movement, a tap or any key brings the controls back.
        let active = ctx.input(|i| {
            let pressed = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::PointerButton { .. });
            i.pointer.is_moving() || i.events.iter().any(pressed)
        });
        if active || self.paused || self.dragging.is_some() || self.error.is_some() {
            self.controls_until = Instant::now() + Duration::from_secs(4);
        }
        let shown = Instant::now() < self.controls_until;
        let touch = ui.interact(area, ui.scope_id().with("video"), Sense::click());
        if touch.double_clicked() && !cfg!(target_os = "android") {
            toggle_fullscreen(&ctx);
        }
        if !shown {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }

        self.keys(&ctx, &mut outcomes);
        if let Some(error) = self.error.clone() {
            let center = Rect::from_center_size(area.center(), Vec2::new(320.0_f32.min(area.width()), 120.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(error).color(Color32::WHITE));
                    ui.add_space(12.0);
                    if ui.button("Opnieuw proberen").clicked() {
                        self.start(vlc, &ctx);
                    }
                });
            });
        } else if self.player.as_ref().is_some_and(|p| p.state() == State::Loading) || !self.has_played {
            ui.put(Rect::from_center_size(area.center(), Vec2::splat(40.0)), egui::Spinner::new().size(36.0).color(ACCENT));
        }
        if shown {
            self.controls(ui, area - platform::insets(&ctx), &mut outcomes);
        }
        outcomes
    }

    fn update(&mut self, outcomes: &mut Vec<Outcome>) {
        let Some(player) = &self.player else { return };
        match player.state() {
            State::Playing | State::Paused => {
                self.length = player.length();
                let time = player.time();
                if time > 0 || self.texture.is_some() {
                    self.position = time;
                    if !self.has_played {
                        self.has_played = true;
                        outcomes.extend(self.save());
                    }
                }
                if self.has_played && !self.is_live() && self.saved.elapsed() > Duration::from_secs(10) {
                    outcomes.extend(self.save());
                }
            }
            State::Ended if self.is_live() && self.has_played => self.fail("De uitzending is gestopt."),
            State::Ended if self.has_played => {
                self.position = self.length;
                outcomes.extend(self.save());
                outcomes.push(Outcome::Close);
            }
            State::Ended | State::Failed => self.fail("Deze stream kan niet worden afgespeeld."),
            State::Loading => {}
        }
    }

    fn save(&mut self) -> Option<Outcome> {
        self.saved = Instant::now();
        self.progress().map(|(position, length)| Outcome::Save(position, length))
    }

    fn fail(&mut self, message: &str) {
        self.player = None;
        self.error = Some(message.to_owned());
    }

    fn draw_picture(&mut self, ui: &mut Ui, area: Rect) {
        let Some(player) = &self.player else { return };
        let texture = &mut self.texture;
        let mut new_size = false;
        player.take_frame(|size, pixels| {
            let image = egui::ColorImage::from_rgba_premultiplied(size, pixels);
            match texture {
                Some(t) if t.resolution() == size => t.set(image, egui::TextureOptions::LINEAR),
                _ => {
                    *texture = Some(ui.ctx().load_texture("video", image, egui::TextureOptions::LINEAR));
                    new_size = true;
                }
            }
        });
        if new_size {
            self.aspect = player.pixel_aspect();
        }
        if let Some(texture) = texture {
            let size = texture.resolution_vec2() * Vec2::new(self.aspect, 1.0);
            let size = size * (area.width() / size.x).min(area.height() / size.y);
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), Rect::from_center_size(area.center(), size), uv, Color32::WHITE);
        }
    }

    fn toggle_pause(&mut self) {
        if let Some(player) = &self.player {
            self.paused = player.state() == State::Playing;
            player.set_paused(self.paused);
        }
    }

    fn seek(&mut self, ms: i64) {
        if let Some(player) = self.player.as_ref().filter(|_| self.length > 0 && !self.is_live()) {
            self.position = ms.clamp(0, self.length);
            player.seek(self.position);
        }
    }

    fn keys(&mut self, ctx: &egui::Context, outcomes: &mut Vec<Outcome>) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if pressed(Key::Space) {
            self.toggle_pause();
        }
        if pressed(Key::ArrowLeft) {
            self.seek(self.position - 10_000);
        }
        if pressed(Key::ArrowRight) {
            self.seek(self.position + 10_000);
        }
        if pressed(Key::F) || pressed(Key::F11) {
            toggle_fullscreen(ctx);
        }
        if pressed(Key::Escape) {
            if is_fullscreen(ctx) { toggle_fullscreen(ctx) } else { outcomes.push(Outcome::Close) }
        }
        if pressed(Key::BrowserBack) {
            outcomes.push(Outcome::Close);
        }
    }

    fn controls(&mut self, ui: &mut Ui, area: Rect, outcomes: &mut Vec<Outcome>) {
        const HEIGHT: f32 = 64.0;
        let bar = |ui: &mut Ui, rect: Rect, content: &mut dyn FnMut(&mut Ui)| {
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(180));
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(12.0, 0.0))).layout(layout), content);
        };
        bar(ui, Rect::from_min_size(area.min, Vec2::new(area.width(), HEIGHT)), &mut |ui| {
            if icon_button(ui, icons::BACK, "Terug").clicked() {
                outcomes.push(Outcome::Close);
            }
            ui.add(egui::Label::new(RichText::new(&self.item.name).size(18.0).color(Color32::WHITE)).truncate());
        });
        bar(ui, Rect::from_min_max(egui::pos2(area.left(), area.bottom() - HEIGHT), area.max), &mut |ui| {
            let playing = !self.paused;
            let (glyph, label) = if playing { (icons::PAUSE, "Pauzeren") } else { (icons::PLAY, "Afspelen") };
            if self.error.is_none() && icon_button(ui, glyph, label).clicked() {
                self.toggle_pause();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !cfg!(target_os = "android") && icon_button(ui, icons::EXPAND, "Volledig scherm").clicked() {
                    toggle_fullscreen(ui.ctx());
                }
                if self.is_live() || self.length <= 0 {
                    if self.is_live() {
                        ui.label(RichText::new("Live").color(ACCENT));
                        ui.label(icon(icons::TV).size(14.0).color(ACCENT));
                    }
                    return;
                }
                let mut value = self.dragging.unwrap_or(self.position);
                ui.label(RichText::new(format!("{} / {}", clock(value), clock(self.length))).color(Color32::WHITE));
                ui.visuals_mut().selection.bg_fill = ACCENT;
                ui.spacing_mut().slider_width = ui.available_width() - 12.0;
                let slider = ui.add(egui::Slider::new(&mut value, 0..=self.length).show_value(false).trailing_fill(true));
                if slider.dragged() {
                    self.dragging = Some(value);
                } else if slider.drag_stopped() || slider.changed() {
                    self.dragging = None;
                    self.seek(value);
                }
            });
        });
    }

    /// Android stops drawing in the background: stop the sound too, and continue on return.
    pub fn suspend(&mut self) {
        self.suspended = self.player.take().is_some();
    }
}

impl Drop for PlayerScreen {
    fn drop(&mut self) {
        platform::keep_awake(false);
    }
}

pub fn clock(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn is_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

pub fn toggle_fullscreen(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!is_fullscreen(ctx)));
}

pub fn leave_fullscreen(ctx: &egui::Context) {
    if is_fullscreen(ctx) {
        toggle_fullscreen(ctx);
    }
}

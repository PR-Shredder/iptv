//! Het afspeelscherm.

use crate::app::{ACCENT, BADGE, FULL, fade, glass_tint, glyph_font, icons, line, primary_button, semibold, text_job, time_of};
use crate::db::{Item, Kind, Program, now};
use crate::{enhance, glass, platform, upscale, window};
use crate::vlc::{Player, State, Tracks, Vlc};
use eframe::egui::epaint::RectShape;
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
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
    /// Tracks the viewer chose; kept when the stream starts again.
    chosen: [Option<i32>; 2],
    upscaling: i64,
    denoise: bool,
    /// Size of the picture in the stream.
    source: [usize; 2],
    /// Height of the picture in the stream and on the screen.
    heights: [usize; 2],
}

/// Values of the setting for upscaling. The best is what the graphics card offers itself, or else FSR.
const BEST: i64 = 0;
const OFF: i64 = 1;
const FSR: i64 = 2;

pub enum Outcome {
    Close,
    /// Store this position and length.
    Save(i64, i64),
    /// Store this setting.
    Set(&'static str, i64),
}

impl PlayerScreen {
    pub fn new(item: Item, parent: Option<Item>, start: i64, [upscaling, denoise]: [i64; 2], vlc: &anyhow::Result<&'static Vlc>, ctx: &egui::Context) -> Self {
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
            chosen: [None; 2],
            upscaling,
            denoise: denoise != 0,
            source: [0; 2],
            heights: [0; 2],
        };
        platform::keep_awake(true);
        screen.start(vlc, ctx);
        screen
    }

    fn is_live(&self) -> bool {
        self.item.kind == Kind::Live
    }

    pub fn item(&self) -> &Item {
        &self.item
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

    /// Keeps playback, clock and stored position going; call once per frame.
    fn tick(&mut self, ctx: &egui::Context, vlc: &anyhow::Result<&'static Vlc>) -> Vec<Outcome> {
        let mut outcomes = vec![];
        // Keeps the clock and the hiding of the controls going when no pictures arrive.
        ctx.request_repaint_after(Duration::from_millis(250));
        if std::mem::take(&mut self.suspended) {
            self.start(vlc, ctx);
        }
        self.update(&mut outcomes);
        outcomes
    }

    pub fn show_controls(&mut self) {
        self.controls_until = Instant::now() + Duration::from_secs(4);
    }

    fn is_waiting(&self) -> bool {
        self.error.is_none() && (!self.has_played || self.player.as_ref().is_some_and(|p| p.state() == State::Loading))
    }

    /// Plays inside another screen. The bool tells whether the picture was clicked.
    pub fn preview(&mut self, ui: &mut Ui, area: Rect, vlc: &anyhow::Result<&'static Vlc>) -> (Vec<Outcome>, bool) {
        let outcomes = self.tick(ui.ctx(), vlc);
        ui.painter().rect_filled(area, 14.0, Color32::from_gray(10));
        self.draw_picture(ui, area, 14.0);
        if let Some(error) = &self.error {
            ui.painter().text(area.center(), Align2::CENTER_CENTER, error, FontId::proportional(15.0), Color32::WHITE);
        } else if self.is_waiting() {
            ui.put(Rect::from_center_size(area.center(), Vec2::splat(40.0)), egui::Spinner::new().size(32.0).color(Color32::WHITE));
        } else if let Some(texture) = &self.texture {
            let lines = texture.resolution()[1];
            let quality = if lines >= 1080 { "FHD" } else if lines >= 720 { "HD" } else { "SD" };
            let mut left = area.left() + 14.0;
            for (text, live) in [("LIVE", true), (quality, false)] {
                let galley = ui.painter().layout_no_wrap(text.into(), FontId::new(13.0, semibold()), Color32::WHITE);
                let rect = Rect::from_min_size(pos2(left, area.top() + 14.0), galley.size() + vec2(18.0, 8.0));
                if live { ui.painter().rect_filled(rect, 7.0, BADGE) } else { ui.painter().add(glass::shape(rect, 7.0, glass_tint(), 1.0)) };
                ui.painter().galley(rect.min + vec2(9.0, 4.0), galley, Color32::WHITE);
                left = rect.right() + 8.0;
            }
        }
        let response = ui.interact(area, ui.scope_id().with("preview"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Large picture", "Groot beeld")));
        if response.hovered() || response.has_focus() {
            let rect = Rect::from_center_size(area.right_top() + vec2(-34.0, 34.0), Vec2::splat(44.0));
            panel(ui, rect, 22.0);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, icons::EXPAND, glyph_font(16.0), Color32::WHITE);
        }
        (outcomes, response.clicked())
    }

    /// The whole window. `on_now` is the current programme of a channel.
    pub fn ui(&mut self, ui: &mut Ui, vlc: &anyhow::Result<&'static Vlc>, on_now: Option<&Program>) -> Vec<Outcome> {
        let ctx = ui.ctx().clone();
        let mut outcomes = self.tick(&ctx, vlc);
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);
        self.draw_picture(ui, area, 0.0);

        // Mouse movement, a tap or any key brings the controls back.
        let active = ctx.input(|i| {
            let pressed = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::PointerButton { .. });
            i.pointer.is_moving() || i.events.iter().any(pressed)
        });
        let in_menu = egui::Popup::is_any_open(&ctx);
        if active || in_menu || self.paused || self.dragging.is_some() || self.error.is_some() {
            self.show_controls();
        }
        let shown = Instant::now() < self.controls_until;
        let touch = ui.interact(area, ui.scope_id().with("video"), Sense::click());
        if touch.double_clicked() && !cfg!(target_os = "android") {
            toggle_fullscreen(&ctx);
        }
        window::drag_area(ui, area.with_max_y(area.top() + 80.0));
        if !shown {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }

        if !in_menu {
            self.keys(&ctx, &mut outcomes);
        }
        if let Some(error) = self.error.clone() {
            let center = Rect::from_center_size(area.center(), vec2(320.0_f32.min(area.width()), 120.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(error).size(17.0).color(Color32::WHITE));
                    ui.add_space(12.0);
                    if primary_button(ui, t!("Try again", "Opnieuw proberen")).clicked() {
                        self.start(vlc, &ctx);
                    }
                });
            });
        } else if self.is_waiting() {
            ui.put(Rect::from_center_size(area.center(), Vec2::splat(44.0)), egui::Spinner::new().size(40.0).color(Color32::WHITE));
        }
        let opacity = ctx.animate_bool_with_time(ui.scope_id().with("controls"), shown, 0.25);
        if opacity > 0.0 {
            ui.scope(|ui| {
                ui.set_opacity(opacity);
                self.controls(ui, area, &mut outcomes, on_now);
            });
        }
        window::resize_edges(ui, area);
        outcomes
    }

    fn update(&mut self, outcomes: &mut Vec<Outcome>) {
        let Some(player) = &self.player else { return };
        match player.state() {
            State::Playing | State::Paused => {
                self.length = player.length();
                for (kind, chosen) in [Tracks::Audio, Tracks::Subtitles].into_iter().zip(self.chosen) {
                    if let Some(id) = chosen.filter(|id| *id != player.track(kind)) {
                        player.set_track(kind, id);
                    }
                }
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
            State::Ended if self.is_live() && self.has_played => self.fail(t!("The broadcast has stopped.", "De uitzending is gestopt.")),
            State::Ended if self.has_played => {
                self.position = self.length;
                outcomes.extend(self.save());
                outcomes.push(Outcome::Close);
            }
            State::Ended | State::Failed => self.fail(t!("This stream can't be played.", "Deze stream kan niet worden afgespeeld.")),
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

    fn draw_picture(&mut self, ui: &mut Ui, area: Rect, radius: f32) {
        let Some(player) = &self.player else { return };
        let texture = &mut self.texture;
        let mut new_size = false;
        let source = &mut self.source;
        player.take_frame(|from, size, pixels| {
            new_size = *source != from;
            *source = from;
            let image = egui::ColorImage::from_rgba_premultiplied(size, pixels);
            match texture {
                Some(t) if t.resolution() == size => t.set(image, egui::TextureOptions::LINEAR),
                _ => *texture = Some(ui.ctx().load_texture("video", image, egui::TextureOptions::LINEAR)),
            }
        });
        if new_size {
            self.aspect = player.pixel_aspect();
        }
        if let Some(texture) = texture {
            let size = vec2(self.source[0] as f32 * self.aspect, self.source[1] as f32);
            let size = size * (area.width() / size.x).min(area.height() / size.y);
            let picture = Rect::from_center_size(area.center(), size);
            // With bars beside the picture, only the frame around it is rounded.
            let radius = if (area.size() - size).max_elem() < 4.0 { radius } else { 0.0 };
            self.heights = [self.source[1], (picture.height() * ui.ctx().pixels_per_point()).round() as usize];
            let enlarge = self.upscaling != OFF && radius == 0.0 && self.heights[1] > self.heights[0];
            // shortcut: at most 1440 lines, because every picture is copied back from the card; share the texture to go higher.
            let pixels = picture.size() * ui.ctx().pixels_per_point();
            let pixels = pixels * (1440.0 / pixels.y).min(2560.0 / pixels.x).min(1.0);
            player.enhance(enhance::Wanted {
                denoise: self.denoise,
                size: (enlarge && self.upscaling == BEST).then(|| [pixels.x, pixels.y].map(|n| (n / 2.0).round() as usize * 2)),
            });
            if enlarge
                // Not when the graphics card already enlarged it.
                && texture.resolution() == self.source
                && let Some(shape) = upscale::shape(picture, texture.id(), texture.resolution())
            {
                ui.painter().add(shape);
                return;
            }
            ui.painter().add(RectShape::filled(picture, radius, Color32::WHITE).with_texture(texture.id(), FULL));
        }
    }

    fn glass_button(&self, ui: &mut Ui, center: egui::Pos2, size: f32, glyph: &str, label: &str) -> egui::Response {
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        let response = ui.interact(rect, ui.scope_id().with(label), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let pressed = response.is_pointer_button_down_on();
        let rect = if pressed { rect.shrink(size * 0.04) } else { rect };
        panel(ui, rect, size / 2.0);
        if response.hovered() || response.has_focus() {
            ui.painter().circle_filled(center, rect.width() / 2.0, Color32::from_white_alpha(28));
        }
        if response.has_focus() {
            ui.painter().circle_stroke(center, size / 2.0 + 2.0, Stroke::new(2.0, Color32::WHITE));
        }
        // The triangle looks off-centre without a nudge.
        let nudge = if glyph == icons::PLAY { size * 0.03 } else { 0.0 };
        let skip = glyph == icons::REWIND || glyph == icons::FORWARD;
        ui.painter().text(center + vec2(nudge, 0.0), Align2::CENTER_CENTER, glyph, glyph_font(size * if skip { 0.56 } else { 0.4 }), Color32::WHITE);
        if skip {
            ui.painter().text(center + vec2(0.0, 1.0), Align2::CENTER_CENTER, "10", FontId::new(size * 0.19, semibold()), Color32::WHITE);
        }
        response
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

    fn controls(&mut self, ui: &mut Ui, full: Rect, outcomes: &mut Vec<Outcome>, on_now: Option<&Program>) {
        let shade = |alpha| Color32::from_black_alpha(alpha);
        fade(ui.painter(), full.with_max_y(full.top() + 140.0), [shade(130), shade(130), shade(0), shade(0)]);
        fade(ui.painter(), full.with_min_y(full.bottom() - 220.0), [shade(0), shade(0), shade(190), shade(190)]);
        let area = full - platform::insets(ui.ctx());
        let wide = area.width() > 700.0;
        let margin = if wide { 32.0 } else { 18.0 };
        let area = area.shrink(margin);

        if self.glass_button(ui, area.left_top() + vec2(24.0, 24.0), 48.0, icons::CLOSE, t!("Close", "Sluiten")).clicked() {
            outcomes.push(Outcome::Close);
        }
        let beside = if window::has_frame(ui.ctx()) { window::BUTTONS_WIDTH + 8.0 - margin } else { 0.0 };
        if !cfg!(target_os = "android") && self.glass_button(ui, area.right_top() + vec2(-24.0 - beside, 24.0), 48.0, icons::EXPAND, t!("Full screen", "Volledig scherm")).clicked() {
            toggle_fullscreen(ui.ctx());
        }
        window::buttons(ui, full, area.top() + 24.0);

        let seekable = !self.is_live() && self.length > 0;
        if self.error.is_none() && !self.is_waiting() {
            let (center, step) = (full.center(), if wide { 128.0 } else { 98.0 });
            let (glyph, label) = if self.paused { (icons::PLAY, t!("Play", "Afspelen")) } else { (icons::PAUSE, t!("Pause", "Pauzeren")) };
            if self.glass_button(ui, center, 88.0, glyph, label).clicked() {
                self.toggle_pause();
            }
            if seekable {
                for (side, glyph, label) in [(-1.0, icons::REWIND, t!("Back 10 seconds", "10 seconden terug")), (1.0, icons::FORWARD, t!("Forward 10 seconds", "10 seconden vooruit"))] {
                    if self.glass_button(ui, center + vec2(side * step, 0.0), 62.0, glyph, label).clicked() {
                        self.seek(self.position + side as i64 * 10_000);
                    }
                }
            }
        }

        let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - 44.0), area.max);
        let programme = on_now.filter(|_| self.is_live());
        let subtitle = self.parent.as_ref().map(|p| p.name.as_str()).or(programme.map(|p| p.title.as_str())).unwrap_or(&self.item.group);
        let text = Rect::from_min_max(pos2(area.left() + 4.0, bar.top() - 66.0), pos2(area.right() - if wide { 176.0 } else { 0.0 }, bar.top()));
        let name = ui.painter().layout_job(text_job(&self.item.name, FontId::new(24.0, semibold()), Color32::WHITE, text.width(), 1));
        ui.painter().galley(text.min, name, Color32::WHITE);
        line(ui, text.translate(vec2(0.0, 33.0)), subtitle, 15.0, Color32::from_white_alpha(200));
        if self.error.is_none() && !self.is_waiting() {
            self.menus(ui, pos2(area.right() - 24.0, if wide { bar.top() - 38.0 } else { text.top() - 32.0 }), outcomes);
        }

        if self.error.is_some() || (!seekable && !self.is_live()) {
            return;
        }
        panel(ui, bar, 22.0);
        let painter = ui.painter().clone();
        let number = |at, align, text: String| painter.text(at, align, text, FontId::proportional(14.0), Color32::WHITE).width();
        let track = |from: f32, to: f32| Rect::from_min_max(pos2(from, bar.center().y - 12.0), pos2(to, bar.center().y + 12.0));
        let draw = |track: Rect, part: f32, thick: f32| {
            let line = Rect::from_center_size(track.center(), vec2(track.width(), thick));
            painter.rect_filled(line, thick / 2.0, Color32::from_white_alpha(70));
            painter.rect_filled(line.with_max_x(line.left() + line.width() * part.clamp(0.0, 1.0)), thick / 2.0, Color32::WHITE);
        };
        if self.is_live() {
            painter.circle_filled(bar.left_center() + vec2(20.0, 0.0), 4.0, ACCENT);
            let left = bar.left() + 32.0 + number(bar.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, "Live".into());
            if let Some(p) = programme {
                let start = left + 18.0 + number(pos2(left + 18.0, bar.center().y), Align2::LEFT_CENTER, time_of(p.start));
                let end = bar.right() - 18.0 - number(bar.right_center() - vec2(18.0, 0.0), Align2::RIGHT_CENTER, time_of(p.end));
                draw(track(start + 12.0, end - 12.0), p.part(now()), 5.0);
            }
            return;
        }
        let shown = self.dragging.unwrap_or(self.position);
        // Fixed room for the numbers, so the bar does not move while they change.
        let room = if self.length >= 3_600_000 { 84.0 } else { 62.0 };
        number(bar.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, clock(shown));
        number(bar.right_center() - vec2(18.0, 0.0), Align2::RIGHT_CENTER, format!("-{}", clock(self.length - shown)));
        let track = track(bar.left() + room, bar.right() - room);
        let response = ui.interact(track, ui.scope_id().with("position"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::slider(true, shown as f64 / 1000.0, t!("Position in seconds", "Positie in seconden")));
        if let Some(pointer) = response.interact_pointer_pos() {
            let value = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * self.length as f64;
            self.dragging = Some(value as i64);
        }
        if (response.drag_stopped() || response.clicked())
            && let Some(value) = self.dragging.take()
        {
            self.seek(value);
        }
        draw(track, shown as f32 / self.length as f32, if response.hovered() || response.dragged() { 9.0 } else { 5.0 });
    }

    /// Sound, subtitles and upscaling, from right to left.
    fn menus(&mut self, ui: &mut Ui, right: egui::Pos2, outcomes: &mut Vec<Outcome>) {
        let sides = [
            (icons::UPSCALE, t!("Picture", "Beeld")),
            (icons::SUBTITLES, t!("Subtitles", "Ondertiteling")),
            (icons::SOUND, t!("Audio", "Geluid")),
        ];
        let [upscaling, subtitles, sound] = std::array::from_fn(|i| {
            let (glyph, label) = sides[i];
            (self.glass_button(ui, right - vec2(i as f32 * 56.0, 0.0), 46.0, glyph, label), label)
        });
        let [stream, screen] = self.heights;
        menu(&upscaling.0, upscaling.1, |ui| {
            let own = enhance::name();
            let fsr = if own.is_some() { FSR } else { BEST };
            let current = if own.is_none() && self.upscaling == FSR { BEST } else { self.upscaling };
            for (value, label) in own.map(|name| (BEST, name)).into_iter().chain([(fsr, "AMD FSR 1"), (OFF, t!("Off", "Uit"))]) {
                if menu_row(ui, label, current == value) {
                    self.upscaling = value;
                    outcomes.push(Outcome::Set("no_upscaling", value));
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(if screen > stream {
                tf!("Makes this {}p picture sharper on your {}p screen area.", "Maakt dit {}p-beeld scherper op {}p.", stream, screen)
            } else {
                t!("Not needed now: the picture already has enough detail.", "Nu niet nodig: het beeld heeft al genoeg detail.").into()
            }).size(13.0).color(Color32::from_white_alpha(170)));
            ui.add_space(4.0);
            ui.separator();
            if menu_row(ui, t!("Reduce noise", "Ruis verminderen"), self.denoise) {
                self.denoise = !self.denoise;
                outcomes.push(Outcome::Set("denoise", self.denoise.into()));
            }
        });
        let Some(player) = &self.player else { return };
        for (i, kind, (button, title)) in [(0, Tracks::Audio, sound), (1, Tracks::Subtitles, subtitles)] {
            menu(&button, title, |ui| {
                let (tracks, current) = (player.tracks(kind), player.track(kind));
                if kind == Tracks::Subtitles {
                    if tracks.is_empty() {
                        ui.label(t!("This stream has no subtitles.", "Deze stream heeft geen ondertiteling."));
                        return;
                    }
                    if menu_row(ui, t!("Off", "Uit"), current < 0) {
                        self.chosen[i] = Some(-1);
                    }
                } else if tracks.is_empty() {
                    ui.label(t!("This stream has no sound.", "Deze stream heeft geen geluid."));
                }
                for (id, name) in tracks {
                    if menu_row(ui, &name, id == current) {
                        self.chosen[i] = Some(id);
                    }
                }
            });
        }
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

fn panel(ui: &Ui, rect: Rect, radius: f32) {
    ui.painter().add(glass::shape(rect, radius, glass_tint(), ui.opacity()));
}

/// Opens above `button`, on glass.
fn menu(button: &egui::Response, title: &str, content: impl FnOnce(&mut Ui)) {
    egui::Popup::menu(button).align(egui::RectAlign::TOP_END).gap(12.0).width(250.0).frame(egui::Frame::NONE).show(|ui| {
        let behind = ui.painter().add(egui::Shape::Noop);
        let inner = egui::Frame::new().inner_margin(14.0).show(ui, |ui| {
            ui.style_mut().visuals.override_text_color = Some(Color32::WHITE);
            ui.label(RichText::new(title).size(15.0).family(semibold()));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() * 0.5).min(360.0)).show(ui, content);
        });
        ui.painter().set(behind, glass::shape(inner.response.rect, 20.0, Color32::from_rgba_unmultiplied(28, 28, 32, 190), 1.0));
    });
}

fn menu_row(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 10.0, Color32::from_white_alpha(28));
    }
    if selected {
        ui.painter().text(rect.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, icons::CHECK, glyph_font(14.0), Color32::WHITE);
    }
    line(ui, rect.with_min_x(rect.left() + 36.0).translate(vec2(0.0, 10.0)), label, 15.0, Color32::WHITE);
    response.clicked()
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

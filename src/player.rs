//! Het afspeelscherm.

use crate::app::{ACCENT, BADGE, FULL, bar, fade, glass_tint, glyph_font, icons, line, primary_button, semibold, text_job, time_of};
use crate::db::{Item, Kind, Program, now};
use crate::intro::{self, Finder};
use crate::loaded::{Health, Loaded};
use crate::{enhance, glass, platform, remote, upscale, window, yuv};
use crate::vlc::{HARDWARE, Player, State, Stats, Tracks, Vlc};
use eframe::egui::epaint::RectShape;
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// The time bar was opened with OK on the remote: left and right move through the film.
    search: Option<Search>,
    loaded: Loaded,
    controls_until: Instant,
    /// Hidden with a tap, so they stay away while paused too.
    hidden: bool,
    taps: Taps,
    saved: Instant,
    has_played: bool,
    /// VLC also counts time when it only jumped to where the viewer was; this is about what was on the screen.
    had_picture: bool,
    paused: bool,
    suspended: bool,
    /// Tracks the viewer chose; kept when the stream starts again.
    chosen: [Option<i32>; 2],
    settings: Settings,
    muted: bool,
    volume_changed: Instant,
    /// After a key or the mouse wheel; the menu shows it itself.
    show_volume: bool,
    /// There is an episode after this one.
    has_next: bool,
    /// When `position` last changed.
    clock: Instant,
    /// Of the first minutes; see the intro module.
    looks: Vec<u64>,
    slot: i64,
    finder: Finder,
    /// How long the picture has looked like end credits.
    credits: u32,
    chapters: Vec<(i64, i64, String)>,
    /// Size of the picture in the stream.
    source: [usize; 2],
    /// Height of the picture in the stream and on the screen.
    heights: [usize; 2],
    /// The folder of the recording that is being made, and since when.
    recording: Option<(PathBuf, Instant)>,
    /// Recording is done by the server: who it is for now, or nobody yet. Nothing when this device does it.
    pub on_server: Option<Option<String>>,
    /// For the information bar: the last measurement, pictures per second (made, shown), missed, and how often it waited.
    measured: (Stats, Instant),
    rates: [f32; 2],
    missed: f32,
    seconds: u32,
    waits: u32,
    was_waiting: bool,
    /// A short message in view.
    message: Option<(&'static str, Instant)>,
}

/// Values of the setting for upscaling. Off until somebody chooses it: many television boxes are too slow for it.
/// The best is what the graphics card offers itself, or else FSR.
const OFF: i64 = 0;
const BEST: i64 = 1;
const FSR: i64 = 2;

/// The part of a film that is loaded and not yet seen, on the time bar.
const LOADED: Color32 = Color32::from_rgb(0xFF, 0x8F, 0x87);

/// Quality of upscaling until the viewer chooses another.
pub const QUALITY: i64 = 60;
/// The setting for no subtitles at all.
const NONE: &str = "-";
/// Settings with the sound and subtitles the viewer chose last.
pub const LANGUAGES: [&str; 2] = ["audio_language", "subtitle_language"];

fn state_plays(player: &Player) -> bool {
    player.state() == State::Playing
}

/// What the viewer chose before.
#[derive(Clone, Default)]
pub struct Settings {
    pub upscaling: i64,
    /// From 0 to 100, like the volume.
    pub quality: i64,
    pub denoise: bool,
    pub volume: i64,
    pub languages: [String; 2],
    pub sound_device: String,
    pub direct_sound: bool,
    /// Starts the next episode by itself.
    pub autoplay: bool,
    /// The grey bar with what plays and how well.
    pub info: bool,
    /// On a television: refresh the screen as often as the video has pictures.
    pub match_rate: bool,
}

/// Moving through the time bar with the remote.
struct Search {
    /// Where "back" returns to.
    from: i64,
    /// How many steps left or right was held.
    held: u32,
    /// The film jumped already.
    went: bool,
    /// Since when the last step waits to be carried out.
    moved: Option<Instant>,
}

/// The film jumps when the viewer stops pressing, not at every step.
const SETTLE: Duration = Duration::from_millis(450);

/// How far one step goes: 5 seconds, and faster while the button is held, but never through a short film in no time.
fn step(held: u32, length: i64) -> i64 {
    let times = match held {
        0..=5 => 1,
        6..=20 => 2,
        21..=45 => 4,
        _ => 12,
    };
    (5_000 * times).min((length / 150).max(5_000))
}

/// The place of the buffer in the information bar.
const BUFFER: usize = 6;

fn health_color(health: Health) -> Color32 {
    match health {
        Health::Ample => Color32::from_rgb(0x6F, 0xDC, 0x8C),
        Health::Tight => Color32::from_rgb(0xFF, 0xB3, 0x40),
        Health::Empty => BADGE,
    }
}

/// VLC shows a picture again when the next one takes longer than 80 ms. Below 12.5 pictures per second those repeats
/// would count as pictures, and as missed when the screen passes them over.
fn without_repeats(rates: [f32; 2], fps: f32) -> [f32; 2] {
    if fps > 0.0 && fps < 12.5 { rates.map(|r| r.min(fps)) } else { rates }
}

pub enum Outcome {
    /// The viewer leaves the large picture.
    Close,
    Ended,
    /// Play the next episode.
    Next,
    /// Go this many channels further.
    Channel(i32),
    DirectSound(bool),
    /// Record this channel on the server, with what is on.
    ServerRecord(Item, Option<Program>),
    ServerStop(String),
    SetText(&'static str, String),
    /// Store this position and length.
    Save(i64, i64),
    /// Store this setting.
    Set(&'static str, i64),
}

impl PlayerScreen {
    #[expect(clippy::too_many_arguments)]
    pub fn new(item: Item, parent: Option<Item>, start: i64, settings: Settings, has_next: bool, intro: Vec<u64>, vlc: &anyhow::Result<&'static Vlc>, ctx: &egui::Context) -> Self {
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
            search: None,
            loaded: Loaded::default(),
            controls_until: now + Duration::from_secs(4),
            hidden: false,
            taps: Taps::default(),
            saved: now,
            has_played: false,
            had_picture: false,
            paused: false,
            suspended: false,
            chosen: [None; 2],
            settings,
            muted: false,
            volume_changed: now,
            show_volume: false,
            has_next,
            clock: now,
            looks: vec![],
            slot: -1,
            finder: Finder::new(intro),
            credits: 0,
            chapters: vec![],
            source: [0; 2],
            heights: [0; 2],
            recording: None,
            on_server: None,
            measured: (Stats::default(), now),
            rates: [0.0; 2],
            missed: 0.0,
            seconds: 0,
            waits: 0,
            was_waiting: false,
            message: None,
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
        self.recording = None;
        self.loaded = Loaded::default();
        self.search = None;
        (self.measured, self.missed, self.seconds, self.rates) = ((Stats::default(), Instant::now()), 0.0, 0, [0.0; 2]);
        let started = match vlc {
            Ok(vlc) => {
                let ctx = ctx.clone();
                vlc.play(&self.item.url, if self.is_live() { 0 } else { self.position }, &self.settings.sound_device, self.wants_planes(), move || ctx.request_repaint())
            }
            Err(error) => Err(anyhow::anyhow!("{error}")),
        };
        match started {
            Ok(player) => {
                self.player = Some(player);
                self.volume_changed = Instant::now();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// On a television box or a phone, unless something has to change the picture itself first.
    fn wants_planes(&self) -> bool {
        (platform::tv() || cfg!(target_os = "android")) && yuv::available() && self.settings.upscaling == OFF && !self.settings.denoise
    }

    /// The folder of the recording that is being made.
    pub fn recording(&self) -> Option<&Path> {
        self.recording.as_ref().map(|r| r.0.as_path())
    }

    fn is_on_server(&self) -> bool {
        matches!(self.on_server, Some(Some(_)))
    }

    fn toggle_recording(&mut self, on_now: Option<&Program>) {
        let Some(player) = &self.player else { return };
        let message = if self.recording.take().is_some() {
            player.stop_recording();
            t!("Saved in Replay", "Bewaard bij Kijk terug")
        } else {
            let at = chrono::Local::now().naive_local();
            match crate::recording::new_dir(&platform::recordings_dir(), &self.item.name, on_now.map(|p| p.title.as_str()), at) {
                Ok(dir) if player.record(&dir) => {
                    self.recording = Some((dir, Instant::now()));
                    t!("Recording", "Opname gestart")
                }
                result => {
                    log::error!("recording: {:#}", result.err().unwrap_or_else(|| anyhow::anyhow!("VLC")));
                    t!("Recording failed", "Opnemen is mislukt")
                }
            }
        };
        self.message = Some((message, Instant::now()));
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
        self.measure();
        if self.has_played {
            self.choose_languages();
        }
        outcomes
    }

    pub fn show_controls(&mut self) {
        self.hidden = false;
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
            for (text, live) in [(if self.recording.is_some() || self.is_on_server() { "REC" } else { "LIVE" }, true), (quality, false)] {
                if live && !self.is_live() {
                    continue;
                }
                let galley = ui.painter().layout_no_wrap(text.into(), FontId::new(13.0, semibold()), Color32::WHITE);
                let rect = Rect::from_min_size(pos2(left, area.top() + 14.0), galley.size() + vec2(18.0, 8.0));
                if live { ui.painter().rect_filled(rect, 7.0, BADGE) } else { ui.painter().add(glass::shape(rect, 7.0, glass_tint(), 1.0)) };
                ui.painter().galley(rect.min + vec2(9.0, 4.0), galley, Color32::WHITE);
                left = rect.right() + 8.0;
            }
        }
        if self.length > 0 && !self.is_live() {
            let line = Rect::from_min_max(pos2(area.left() + 14.0, area.bottom() - 14.0), pos2(area.right() - 14.0, area.bottom() - 10.0));
            bar(ui, line, self.position as f32 / self.length as f32);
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
            i.pointer.delta() != Vec2::ZERO || i.events.iter().any(pressed)
        });
        let remote = remote::active();
        // A finger on the buttons keeps them in view; a tap beside them is handled below.
        let visible = Instant::now() < self.controls_until;
        let active = active && (!TOUCH || visible || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))));
        let in_menu = egui::Popup::is_any_open(&ctx);
        if active || in_menu || (self.paused && !self.hidden) || self.dragging.is_some() || self.error.is_some() {
            self.show_controls();
        }
        let touch = ui.interact(area, ui.scope_id().with("video"), Sense::click());
        if TOUCH {
            self.tap(&ctx, touch.interact_pointer_pos().filter(|_| touch.clicked()).map(|at| (at.x - area.left()) / area.width()));
        } else if touch.double_clicked() {
            toggle_fullscreen(&ctx);
        }
        let shown = Instant::now() < self.controls_until;
        window::drag_area(ui, area.with_max_y(area.top() + 80.0));
        if !shown {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }

        if !in_menu {
            if remote {
                self.remote_keys(&ctx, visible, &mut outcomes);
            }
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
        // A choice that needs the picture in another form, or a graphics driver that can't do it: start again at the same place.
        // Not while paused: starting again would also play.
        if self.recording.is_none() && !self.paused && self.player.as_ref().is_some_and(|p| p.is_planar() != self.wants_planes()) {
            self.start(vlc, &ctx);
        }
        let waiting = self.has_played && self.is_waiting();
        self.waits += u32::from(waiting && !self.was_waiting);
        self.was_waiting = waiting;
        if self.settings.info {
            self.info_bar(ui, area, 84.0 * opacity);
        }
        self.offers(ui, area, &mut outcomes);
        if self.volume_changed.elapsed() < Duration::from_millis(1200) && self.has_played && !in_menu && self.show_volume {
            let text = if self.muted { t!("Muted", "Gedempt").to_owned() } else { tf!("Volume {}%", "Volume {}%", self.settings.volume) };
            let rect = Rect::from_center_size(pos2(area.center().x, area.top() + 60.0), vec2(170.0, 48.0));
            panel(ui, rect, 24.0);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::new(17.0, semibold()), Color32::WHITE);
        }
        if let Some((message, _)) = self.message.filter(|m| m.1.elapsed() < Duration::from_secs(3)) {
            let galley = ui.painter().layout_no_wrap(message.into(), FontId::new(17.0, semibold()), Color32::WHITE);
            let rect = Rect::from_center_size(pos2(area.center().x, area.top() + area.height() * 0.25), galley.size() + vec2(44.0, 24.0));
            panel(ui, rect, rect.height() / 2.0);
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
        }
        if let Some((side, seconds)) = self.taps.jumped(Instant::now()) {
            let center = pos2(area.center().x + side as f32 * area.width() * 0.33, area.center().y);
            let rect = Rect::from_center_size(center, vec2(150.0, 48.0));
            panel(ui, rect, 24.0);
            let sign = if side < 0 { "-" } else { "+" };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, tf!("{}{} seconds", "{}{} seconden", sign, seconds), FontId::new(17.0, semibold()), Color32::WHITE);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        window::resize_edges(ui, area);
        outcomes
    }

    /// One tap shows or hides the buttons; tapping the left or right side twice or more jumps.
    fn tap(&mut self, ctx: &egui::Context, at: Option<f32>) {
        let now = Instant::now();
        if let Some(x) = at {
            let can_jump = self.length > 0 && !self.is_live() && self.error.is_none();
            let side = if !can_jump { 0 } else if x < 0.35 { -1 } else if x > 0.65 { 1 } else { 0 };
            if self.taps.add(side, now) {
                self.seek(self.position + side as i64 * 10_000);
                self.hide_controls();
            } else if now < self.controls_until {
                self.hide_controls();
            } else if side == 0 {
                self.show_controls();
            } else {
                self.taps.show = true;
            }
        }
        // Waits for a possible second tap, which must not land on a button that just appeared.
        if self.taps.show {
            match (self.taps.last + AGAIN).checked_duration_since(now) {
                Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
                _ => {
                    self.taps.show = false;
                    self.show_controls();
                }
            }
        }
    }

    fn hide_controls(&mut self) {
        self.controls_until = Instant::now();
        self.hidden = true;
    }

    fn update(&mut self, outcomes: &mut Vec<Outcome>) {
        let Some(player) = &self.player else { return };
        if self.recording.as_ref().is_some_and(|r| r.1.elapsed() > Duration::from_secs(2)) && !player.is_recording() {
            self.recording = None;
            self.message = Some((t!("The recording has stopped", "De opname is gestopt"), Instant::now()));
        }
        match player.state() {
            State::Playing | State::Paused => {
                self.length = player.length();
                for (kind, chosen) in [Tracks::Audio, Tracks::Subtitles].into_iter().zip(self.chosen) {
                    if let Some(id) = chosen.filter(|id| *id != player.track(kind)) {
                        player.set_track(kind, id);
                    }
                }
                // Only for a moment, because some outputs refuse or round it.
                let volume = if self.muted { 0 } else { self.settings.volume as i32 };
                if self.volume_changed.elapsed() < Duration::from_secs(3) && player.volume() >= 0 && player.volume() != volume {
                    player.set_volume(volume);
                }
                let time = player.time();
                if time > 0 || self.texture.is_some() {
                    if time != self.position {
                        self.position = time;
                        self.clock = Instant::now();
                    }
                    if !self.has_played {
                        self.has_played = true;
                        self.chapters = player.chapters();
                        self.volume_changed = Instant::now();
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
                outcomes.push(if self.has_next && self.settings.autoplay { Outcome::Next } else { Outcome::Ended });
            }
            State::Ended | State::Failed => self.fail(t!("This stream can't be played.", "Deze stream kan niet worden afgespeeld.")),
            State::Loading => {}
        }
    }

    fn save(&mut self) -> Option<Outcome> {
        self.saved = Instant::now();
        self.progress().map(|(position, length)| Outcome::Save(position, length))
    }

    /// A film or episode of which there never was a picture.
    pub fn never_started(&self) -> bool {
        self.error.is_some() && !self.had_picture && !self.is_live()
    }

    pub fn explain(&mut self, message: &str) {
        self.error = Some(message.to_owned());
    }

    fn fail(&mut self, message: &str) {
        self.had_picture |= self.player.as_ref().is_some_and(|p| p.stats().made > 0);
        self.recording = None;
        self.player = None;
        self.error = Some(message.to_owned());
    }

    fn draw_picture(&mut self, ui: &mut Ui, area: Rect, radius: f32) {
        let slot = self.slot_now();
        let look = slot.is_some();
        let Some(player) = &self.player else { return };
        if player.is_planar() {
            self.draw_planes(ui, area, radius);
            return;
        }
        let mut new_size = false;
        let source = &mut self.source;
        let texture = &mut self.texture;
        let mut seen = None;
        player.take_frame(|from, size, pixels| {
            new_size = *source != from;
            *source = from;
            seen = look.then(|| (intro::look(size, 0, pixels), intro::looks_like_credits(size, 0, pixels)));
            let image = egui::ColorImage::from_rgba_premultiplied(size, pixels);
            match texture {
                Some(t) if t.resolution() == size => t.set(image, egui::TextureOptions::LINEAR),
                _ => *texture = Some(ui.ctx().load_texture("video", image, egui::TextureOptions::LINEAR)),
            }
        });
        if new_size {
            self.aspect = player.pixel_aspect();
        }
        if let (Some(slot), Some((look, credits))) = (slot, seen) {
            self.watch(slot, look, credits);
        }
        let Some(player) = &self.player else { return };
        if let Some(texture) = &self.texture {
            let (picture, radius) = self.place(area, radius);
            self.heights = [self.source[1], (picture.height() * ui.ctx().pixels_per_point()).round() as usize];
            let improve = self.settings.upscaling != OFF && radius == 0.0;
            let enlarge = improve && self.heights[1] > self.heights[0];
            // shortcut: at most 1440 lines, because every picture is copied back from the card; share the texture to go higher.
            let pixels = picture.size() * ui.ctx().pixels_per_point();
            let pixels = pixels * (1440.0 / pixels.y).min(2560.0 / pixels.x).min(1.0);
            player.enhance(enhance::Wanted {
                denoise: self.settings.denoise,
                size: (enlarge && self.settings.upscaling == BEST).then(|| [pixels.x, pixels.y].map(|n| (n / 2.0).round() as usize * 2)),
            });
            // What the graphics card enlarged itself is sharpened too.
            if improve
                && let Some(shape) = upscale::shape(picture, texture.id(), texture.resolution(), self.source, self.settings.quality as f32 / 100.0)
            {
                ui.painter().add(shape);
                return;
            }
            ui.painter().add(RectShape::filled(picture, radius, Color32::WHITE).with_texture(texture.id(), FULL));
        }
    }

    /// Where the picture goes, and how round its corners are.
    fn place(&self, area: Rect, radius: f32) -> (Rect, f32) {
        let size = vec2(self.source[0] as f32 * self.aspect, self.source[1] as f32);
        let size = size * (area.width() / size.x).min(area.height() / size.y);
        // Narrow bars look like a mistake, and nobody sees a picture that is a little wider. 6.5% is a maximized window with a taskbar.
        let size = if (area.width() / size.x).max(area.height() / size.y) < 1.065 { area.size() } else { size };
        // With bars beside the picture, only the frame around it is rounded.
        (Rect::from_center_size(area.center(), size), if (area.size() - size).max_elem() < 4.0 { radius } else { 0.0 })
    }

    /// The picture as the decoder made it: see yuv.rs.
    fn draw_planes(&mut self, ui: &mut Ui, area: Rect, radius: f32) {
        let slot = self.slot_now();
        let Some(player) = &self.player else { return };
        let Some(picture) = player.planes() else { return };
        if player.has_waiting() {
            ui.ctx().request_repaint();
        }
        let (size, seen) = player
            .with_brightness(|size, line, light| (size, slot.is_some().then(|| (intro::look(size, line, light), intro::looks_like_credits(size, line, light)))))
            .unwrap_or_default();
        if self.source != size {
            self.source = size;
            self.aspect = player.pixel_aspect();
        }
        if let (Some(slot), Some((look, credits))) = (slot, seen) {
            self.watch(slot, look, credits);
        }
        let (place, radius) = self.place(area, radius);
        self.heights = [self.source[1], (place.height() * ui.ctx().pixels_per_point()).round() as usize];
        ui.painter().add(yuv::shape(place, radius, picture));
    }

    /// Once a second: how well it plays, and how much is loaded.
    fn measure(&mut self) {
        let Some(player) = self.player.as_ref().filter(|_| self.measured.1.elapsed() >= Duration::from_secs(1)) else { return };
        let (new, seconds) = (player.stats(), self.measured.1.elapsed().as_secs_f32());
        let old = std::mem::replace(&mut self.measured.0, new);
        self.measured.1 = Instant::now();
        let now = &self.measured.0;
        let rate = |now: i64, old: i64| (now - old).max(0) as f32 / seconds;
        // What VLC had ready or threw away because it was late, and what of that reached the screen.
        self.rates = without_repeats([rate(now.made + now.late, old.made + old.late), rate(now.drawn, old.drawn)], now.fps);
        // The first seconds something is always passed over, while it starts.
        self.seconds += 1;
        if self.seconds > 3 && state_plays(player) && self.rates[0] - self.rates[1] > 1.5 {
            self.missed += (self.rates[0] - self.rates[1]) * seconds;
        }
        if self.has_played && !self.is_live() {
            self.loaded.measure(now.read, now.used, self.position, now.width);
        }
    }

    /// Pictures per second of the stream, for the screen; 0 leaves the screen as it is, nothing means not known yet.
    pub fn fps(&self) -> Option<f32> {
        let fps = self.measured.0.fps;
        if self.settings.match_rate { (self.has_played && fps > 0.0).then_some(fps) } else { Some(0.0) }
    }

    /// What plays and how well, in a grey bar over the picture.
    fn info_bar(&mut self, ui: &mut Ui, area: Rect, below: f32) {
        let Some(player) = &self.player else { return };
        let (s, [came, shown]) = (&self.measured.0, self.rates);
        let text = [
            format!("{} {}×{}", s.video, s.size[0], s.size[1]),
            if s.fps > 0.0 { tf!("{} fps, shown {}", "{} fps, getoond {}", s.fps.round(), shown.round()) } else { tf!("{} fps, shown {}", "{} fps, getoond {}", came.round(), shown.round()) },
            tf!("missed {}", "gemist {}", self.missed.round()),
            tf!("{} Mbit/s", "{} Mbit/s", format!("{:.1}", s.bitrate)),
            s.audio.clone(),
            tf!("waited {}x", "gewacht {}x", self.waits),
            // Only for films and episodes: of a channel VLC does not tell how much is ready.
            if self.has_played && !self.is_live() { tf!("buffer ±{} s", "buffer ±{} s", self.loaded.ahead() / 1000) } else { String::new() },
            tf!("errors {}", "fouten {}", s.broken + s.lost_sound),
            platform::refresh_rate().map_or(String::new(), |hz| tf!("screen {} Hz", "scherm {} Hz", hz.round())),
            // The setting: VLC does not tell when the chip refused and the processor took over.
            if !cfg!(target_os = "android") { String::new() } else if HARDWARE.load(Ordering::Relaxed) { t!("video chip on", "videochip aan").into() } else { t!("video chip off", "videochip uit").into() },
            format!("{:.1} ms {}", s.upload, if player.is_planar() { "YUV" } else { "RGBA" }),
        ];
        let bad = state_plays(player) && came > 5.0 && shown < came * 0.93;
        let color = if bad { BADGE } else { Color32::from_gray(225) };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = area.width() - 24.0;
        let mut add = |text: &str, color| job.append(text, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), color));
        for (i, text) in text.iter().enumerate().filter(|(_, t)| !t.trim().is_empty()) {
            if i > 0 {
                add("   |   ", color);
            }
            add(text, if i == BUFFER { health_color(self.loaded.health(self.length - self.position)) } else { color });
        }
        let galley = ui.painter().layout_job(job);
        let bar = Rect::from_min_size(pos2(area.left(), area.top() + below), vec2(area.width(), galley.size().y + 10.0));
        ui.painter().rect_filled(bar, 0.0, Color32::from_rgba_unmultiplied(60, 60, 64, 205));
        ui.painter().galley(pos2(bar.center().x - galley.size().x / 2.0, bar.top() + 5.0), galley, Color32::WHITE);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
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
        if response.has_focus() && !remote::active() {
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
            let to = ms.clamp(0, self.length);
            self.loaded.jump(to - self.position);
            self.position = to;
            player.seek(self.position);
        }
    }

    pub fn shows_controls(&self) -> bool {
        Instant::now() < self.controls_until
    }

    /// The time bar is open: left and right move through the film, and "back" returns to where it was.
    fn search_keys(&mut self, ctx: &egui::Context) {
        let steps: Vec<(i64, bool)> = ctx.input(|i| {
            let side = |key| match key {
                Key::ArrowLeft => -1,
                Key::ArrowRight => 1,
                _ => 0,
            };
            i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, repeat, .. } = e { Some((side(*key), *repeat)) } else { None }).filter(|s| s.0 != 0).collect()
        });
        let Some(search) = &mut self.search else { return };
        for (side, repeat) in steps {
            search.held = if repeat { search.held + 1 } else { 0 };
            search.moved = Some(Instant::now());
            self.dragging = Some((self.dragging.unwrap_or(self.position) + side * step(search.held, self.length)).clamp(0, self.length));
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack) || i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            let (from, went) = (search.from, search.went);
            (self.search, self.dragging) = (None, None);
            if went {
                self.seek(from);
            }
        } else if let Some(moved) = search.moved {
            match SETTLE.checked_sub(moved.elapsed()) {
                Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
                _ => {
                    (search.moved, search.went) = (None, true);
                    self.settle();
                }
            }
        }
    }

    fn settle(&mut self) {
        if let Some(to) = self.dragging.take() {
            self.seek(to);
        }
    }

    fn end_search(&mut self) {
        if self.search.take().is_some() {
            self.settle();
        }
    }

    /// With the buttons in view the arrows move between them. Without, they skip or change the channel, and OK only shows the buttons.
    fn remote_keys(&mut self, ctx: &egui::Context, visible: bool, outcomes: &mut Vec<Outcome>) {
        if self.search.is_some() {
            if visible {
                self.search_keys(ctx);
            } else {
                self.end_search();
            }
        }
        let mut pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let [left, right, up, down] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown].map(&mut pressed);
        if pressed(Key::MediaPlayPause) {
            self.toggle_pause();
        }
        if pressed(Key::MediaStop) {
            outcomes.push(Outcome::Ended);
        }
        let skip = i64::from(pressed(remote::FASTER)) - i64::from(pressed(remote::SLOWER));
        if skip != 0 {
            self.seek(self.position + skip * 10_000);
        }
        let channel = i32::from(pressed(Key::PageUp)) - i32::from(pressed(Key::PageDown));
        if channel != 0 && self.is_live() && self.recording.is_none() {
            outcomes.push(Outcome::Channel(channel));
        }
        if pressed(Key::MediaTrackNext) && self.has_next {
            outcomes.push(Outcome::Next);
        }
        if visible {
            if !self.paused && self.error.is_none() && pressed(Key::BrowserBack) {
                self.hide_controls();
            }
            return;
        }
        if left || right {
            self.seek(self.position + if left { -10_000 } else { 10_000 });
        }
        if (up || down) && self.is_live() && self.recording.is_none() {
            outcomes.push(Outcome::Channel(if up { 1 } else { -1 }));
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
        let louder = 5 * (i64::from(pressed(Key::ArrowUp)) - i64::from(pressed(Key::ArrowDown))) + wheel(ctx);
        if louder != 0 {
            self.set_volume(self.settings.volume + louder);
            self.show_volume = true;
            outcomes.push(self.keep_volume());
        }
        if pressed(Key::M) {
            self.toggle_mute();
            self.show_volume = true;
        }
        if pressed(Key::S) && self.intro_end().is_some() {
            self.take_offer(outcomes);
        }
        if pressed(Key::N) && self.has_next {
            outcomes.push(Outcome::Next);
        }
        if pressed(Key::I) {
            self.settings.info = !self.settings.info;
            outcomes.push(Outcome::Set("stream_info", self.settings.info.into()));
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
            let button = self.glass_button(ui, center, 88.0, glyph, label);
            remote::start_here(&button);
            if button.clicked() {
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
        let text = Rect::from_min_max(pos2(area.left() + 4.0, bar.top() - 66.0), pos2(area.right() - if wide { 288.0 } else { 0.0 }, bar.top()));
        let name = ui.painter().layout_job(text_job(&self.item.name, FontId::new(24.0, semibold()), Color32::WHITE, text.width(), 1));
        ui.painter().galley(text.min, name, Color32::WHITE);
        line(ui, text.translate(vec2(0.0, 33.0)), subtitle, 15.0, Color32::from_white_alpha(200));
        if self.error.is_none() && !self.is_waiting() {
            let right = pos2(area.right() - 24.0, if wide { bar.top() - 38.0 } else { text.top() - 32.0 });
            self.menus(ui, right, outcomes);
            // What this device is recording already is finished here.
            let server = self.on_server.clone().filter(|_| self.recording.is_none());
            if self.is_live() && (server.is_some() || self.player.as_ref().is_some_and(Player::can_record)) {
                let on = self.recording.is_some() || server.as_ref().is_some_and(Option::is_some);
                let center = right - vec2(4.0 * 56.0, 0.0);
                let clicked = self.glass_button(ui, center, 46.0, "", if on { t!("Stop recording", "Opname stoppen") } else { t!("Record", "Opnemen") }).clicked();
                if on {
                    ui.painter().rect_filled(Rect::from_center_size(center, Vec2::splat(15.0)), 3.0, ACCENT);
                } else {
                    ui.painter().circle_filled(center, 9.0, ACCENT);
                }
                if clicked {
                    match server {
                        None => self.toggle_recording(programme),
                        Some(Some(id)) => {
                            outcomes.push(Outcome::ServerStop(id));
                            self.message = Some((t!("Saved in Replay", "Bewaard bij Kijk terug"), Instant::now()));
                        }
                        Some(None) => {
                            outcomes.push(Outcome::ServerRecord(self.item.clone(), programme.cloned()));
                            self.message = Some((t!("The server is recording", "De server neemt op"), Instant::now()));
                        }
                    }
                }
            }
        }

        if self.error.is_some() || (!seekable && !self.is_live()) {
            return;
        }
        panel(ui, bar, 22.0);
        let painter = ui.painter().clone();
        let number = |at, align, text: String| painter.text(at, align, text, FontId::proportional(14.0), Color32::WHITE).width();
        let track = |from: f32, to: f32| Rect::from_min_max(pos2(from, bar.center().y - 12.0), pos2(to, bar.center().y + 12.0));
        // What was seen in white, over what is loaded already, over the rest.
        let draw = |track: Rect, part: f32, loaded: f32, thick: f32| {
            let line = Rect::from_center_size(track.center(), vec2(track.width(), thick));
            for (part, color) in [(1.0, Color32::from_white_alpha(60)), (loaded, LOADED), (part, Color32::WHITE)] {
                painter.rect_filled(line.with_max_x(line.left() + line.width() * part.clamp(0.0, 1.0)), thick / 2.0, color);
            }
        };
        if self.is_live() {
            painter.circle_filled(bar.left_center() + vec2(20.0, 0.0), 4.0, ACCENT);
            let left = bar.left() + 32.0 + number(bar.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, self.recording.as_ref().map_or_else(|| if self.is_on_server() { "REC".into() } else { "Live".into() }, |r| format!("REC {}", clock(r.1.elapsed().as_millis() as i64))));
            if let Some(p) = programme {
                let start = left + 18.0 + number(pos2(left + 18.0, bar.center().y), Align2::LEFT_CENTER, time_of(p.start));
                let end = bar.right() - 18.0 - number(bar.right_center() - vec2(18.0, 0.0), Align2::RIGHT_CENTER, time_of(p.end));
                draw(track(start + 12.0, end - 12.0), p.part(now()), 0.0, 5.0);
            }
            return;
        }
        let shown = self.dragging.unwrap_or(self.position);
        // Fixed room for the numbers, so the bar does not move while they change.
        let room = if self.length >= 3_600_000 { 90.0 } else { 70.0 };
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
        if self.search.is_some() && !response.has_focus() {
            self.end_search();
        } else if response.clicked() && response.interact_pointer_pos().is_none() && remote::active() {
            // OK on the remote.
            if self.search.is_some() {
                self.end_search();
            } else {
                self.search = Some(Search { from: self.position, held: 0, went: false, moved: None });
                self.message = Some((t!("Left and right: 5 seconds. Hold to go faster.", "Links en rechts: 5 seconden. Houd vast voor sneller."), Instant::now()));
            }
        }
        remote::keeps_sideways(&response, self.search.is_some());
        let part = |ms: i64| ms as f32 / self.length as f32;
        let loaded = match self.loaded.ahead() {
            0 => 0.0,
            ahead => part(self.position + ahead),
        };
        draw(track, part(shown), loaded, if self.search.is_some() { 12.0 } else if response.hovered() || response.dragged() || response.has_focus() { 9.0 } else { 5.0 });
        if self.search.is_some() {
            let knob = pos2(track.left() + track.width() * part(shown), track.center().y);
            painter.circle_filled(knob, 11.0, ACCENT);
            painter.circle_filled(knob, 4.0, Color32::WHITE);
            let pill = Rect::from_center_size(pos2(knob.x, bar.top() - 24.0), vec2(104.0, 36.0));
            painter.rect_filled(pill, 18.0, ACCENT);
            painter.text(pill.center(), Align2::CENTER_CENTER, clock(shown), FontId::new(18.0, semibold()), Color32::WHITE);
        }
    }

    /// Picture, subtitles, sound and volume, from right to left.
    fn menus(&mut self, ui: &mut Ui, right: egui::Pos2, outcomes: &mut Vec<Outcome>) {
        let volume = if self.muted { 0 } else { self.settings.volume };
        let sides = [
            (icons::UPSCALE, t!("Picture", "Beeld")),
            (icons::SUBTITLES, t!("Subtitles", "Ondertiteling")),
            (icons::TRACKS, t!("Audio", "Geluid")),
            (if volume == 0 { icons::MUTED } else if volume < 50 { icons::QUIET } else { icons::SOUND }, t!("Volume", "Volume")),
        ];
        let [picture, subtitles, sound, loudness] = std::array::from_fn(|i| {
            let (glyph, label) = sides[i];
            (self.glass_button(ui, right - vec2(i as f32 * 56.0, 0.0), 46.0, glyph, label), label)
        });
        menu(&loudness.0, loudness.1, true, |ui| {
            let mut value = volume;
            let moved = slider(ui, &mut value, t!("Volume", "Volume"));
            if value != volume {
                self.set_volume(value);
            }
            if moved {
                outcomes.push(self.keep_volume());
            }
            if menu_row(ui, t!("Mute", "Dempen"), self.muted) {
                self.toggle_mute();
            }
            if self.settings.direct_sound {
                note(ui, t!("With direct sound, your receiver sets the volume.", "Bij direct geluid regelt je receiver het volume."));
            }
        });
        let [stream, screen] = self.heights;
        menu(&picture.0, picture.1, true, |ui| {
            let own = enhance::name();
            let fsr = if own.is_some() { FSR } else { BEST };
            let upscaling = self.settings.upscaling;
            let current = if own.is_none() && upscaling == FSR { BEST } else { upscaling };
            for (value, label) in own.map(|name| (BEST, name)).into_iter().chain([(fsr, "AMD FSR 1"), (OFF, t!("Off", "Uit"))]) {
                if menu_row(ui, label, current == value) {
                    self.settings.upscaling = value;
                    outcomes.push(Outcome::Set("upscaling", value));
                }
            }
            if upscaling != OFF {
                ui.add_space(8.0);
                ui.label(t!("Upscale quality", "Kwaliteit van opschalen"));
                if slider(ui, &mut self.settings.quality, t!("Upscale quality", "Kwaliteit van opschalen")) {
                    outcomes.push(Outcome::Set("upscale_quality", self.settings.quality - QUALITY));
                }
                note(ui, &if screen > stream {
                    tf!("From {}p to {}p. Higher is sharper and shows more detail.", "Van {}p naar {}p. Hoger is scherper en toont meer detail.", stream, screen)
                } else {
                    t!("Higher is sharper and shows more detail.", "Hoger is scherper en toont meer detail.").to_owned()
                });
            }
            ui.separator();
            if menu_row(ui, t!("Reduce noise", "Ruis verminderen"), self.settings.denoise) {
                self.settings.denoise = !self.settings.denoise;
                outcomes.push(Outcome::Set("denoise", self.settings.denoise.into()));
            }
            ui.separator();
            if menu_row(ui, t!("Information about the stream", "Info over de stream"), self.settings.info) {
                self.settings.info = !self.settings.info;
                outcomes.push(Outcome::Set("stream_info", self.settings.info.into()));
            }
        });
        let Some(player) = &self.player else { return };
        for (i, kind, (button, title)) in [(0, Tracks::Audio, sound), (1, Tracks::Subtitles, subtitles)] {
            menu(&button, title, false, |ui| {
                let (tracks, current) = (player.tracks(kind), player.track(kind));
                if kind == Tracks::Subtitles {
                    if tracks.is_empty() {
                        ui.label(t!("This stream has no subtitles.", "Deze stream heeft geen ondertiteling."));
                        return;
                    }
                    if menu_row(ui, t!("Off", "Uit"), current < 0) {
                        self.chosen[i] = Some(-1);
                        self.settings.languages[i] = NONE.into();
                        outcomes.push(Outcome::SetText(LANGUAGES[i], NONE.into()));
                    }
                } else if tracks.is_empty() {
                    ui.label(t!("This stream has no sound.", "Deze stream heeft geen geluid."));
                }
                for (id, name) in tracks {
                    if menu_row(ui, &name, id == current) {
                        self.chosen[i] = Some(id);
                        self.settings.languages[i] = name.clone();
                        outcomes.push(Outcome::SetText(LANGUAGES[i], name));
                    }
                }
                if kind == Tracks::Subtitles {
                    return;
                }
                ui.separator();
                if menu_row(ui, t!("Direct sound", "Direct geluid"), self.settings.direct_sound) {
                    outcomes.push(Outcome::DirectSound(!self.settings.direct_sound));
                }
                note(ui, t!("Sends Dolby and DTS untouched to a receiver or soundbar.", "Stuurt Dolby en DTS onbewerkt naar een receiver of soundbar."));
                let devices = if cfg!(target_os = "android") { vec![] } else { player.sound_devices() };
                if !devices.is_empty() {
                    ui.separator();
                    ui.label(t!("Play on", "Afspelen op"));
                    let default = (String::new(), t!("Default device", "Standaardapparaat").to_owned());
                    for (id, name) in std::iter::once(default).chain(devices) {
                        if menu_row(ui, &name, id == self.settings.sound_device) {
                            player.set_sound_device(&id);
                            self.settings.sound_device = id.clone();
                            outcomes.push(Outcome::SetText("sound_device", id));
                        }
                    }
                }
            });
        }
    }

    fn set_volume(&mut self, volume: i64) {
        self.settings.volume = volume.clamp(0, 100);
        self.muted = false;
        self.volume_changed = Instant::now();
    }

    fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.volume_changed = Instant::now();
    }

    fn keep_volume(&self) -> Outcome {
        Outcome::Set("quieter", 100 - self.settings.volume)
    }

    /// Chooses the language from last time, once the stream shows what it has.
    fn choose_languages(&mut self) {
        let Some(player) = &self.player else { return };
        for (i, kind) in [Tracks::Audio, Tracks::Subtitles].into_iter().enumerate() {
            let wanted = &self.settings.languages[i];
            if self.chosen[i].is_none() && !wanted.is_empty() {
                let tracks = player.tracks(kind);
                self.chosen[i] = if wanted == NONE { (!tracks.is_empty()).then_some(-1) } else { track_like(&tracks, wanted) };
            }
        }
    }

    /// The next moment of an episode to look at its picture, if it has come.
    fn slot_now(&self) -> Option<i64> {
        // VLC's clock only moves a few times per second.
        let time = self.position + if self.paused { 0 } else { self.clock.elapsed().as_millis().min(400) as i64 };
        Some(time / intro::STEP).filter(|slot| self.item.kind == Kind::Episode && self.has_played && *slot != self.slot)
    }

    /// Remembers what the picture looks like, to find the intro and the end credits.
    fn watch(&mut self, slot: i64, look: u64, credits: bool) {
        self.slot = slot;
        let time = slot * intro::STEP;
        let credits = credits && self.length > 0 && time * 100 > self.length * 85;
        self.credits = if credits { self.credits + 1 } else { self.credits.saturating_sub(4) };
        if let Some(place) = usize::try_from(slot).ok().filter(|s| *s < intro::LOOKS) {
            self.looks.resize(self.looks.len().max(place + 1), 0);
            self.looks[place] = look;
            self.finder.add(time, look);
        }
    }

    /// What was seen of the first minutes, when that can help to find the intro.
    pub fn take_looks(&mut self) -> Option<Vec<u64>> {
        let looks = std::mem::take(&mut self.looks);
        (self.finder.found.is_none() && looks.iter().filter(|l| **l != 0).count() > 240).then_some(looks)
    }

    /// Where a button to skip the intro leads, while it plays.
    fn intro_end(&self) -> Option<i64> {
        let chapter = self.chapters.iter().find(|c| is_intro(&c.2)).map(|c| (c.0, c.1));
        chapter.or(self.finder.found).filter(|(start, end)| (*start..end - 1500).contains(&self.position)).map(|(_, end)| end)
    }

    fn is_ending(&self) -> bool {
        let left = self.length - self.position;
        let chapter = self.chapters.iter().any(|c| is_credits(&c.2) && c.0 * 2 > self.length && self.position >= c.0);
        // Six seconds of letters on black.
        self.length > 0 && (chapter || self.credits >= 24 || left < 30_000.min(self.length / 10))
    }

    /// "Skip intro" and "Next episode", which stay when the other controls hide.
    fn offers(&mut self, ui: &mut Ui, area: Rect, outcomes: &mut Vec<Outcome>) {
        if self.error.is_some() || self.is_waiting() || self.item.kind != Kind::Episode {
            return;
        }
        let (label, glyph) = if self.intro_end().is_some() {
            (t!("Skip intro", "Intro overslaan").to_owned(), icons::FORWARD_ALL)
        } else if self.has_next && self.is_ending() {
            let left = (self.length - self.position + 999) / 1000;
            let soon = self.settings.autoplay && left <= 15 && !self.paused;
            (if soon { tf!("Next episode in {}", "Volgende aflevering over {}", left) } else { t!("Next episode", "Volgende aflevering").to_owned() }, icons::NEXT)
        } else {
            return;
        };
        let wide = area.width() > 700.0;
        let galley = ui.painter().layout_no_wrap(label.clone(), FontId::new(17.0, semibold()), Color32::BLACK);
        let size = vec2(galley.size().x + 74.0, 52.0);
        let corner = area.max - if wide { vec2(32.0, 190.0) } else { vec2(18.0, 210.0) };
        let rect = Rect::from_min_size(corner - size, size);
        let response = ui.interact(rect, ui.scope_id().with("offer"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        ui.painter().rect_filled(rect, 26.0, if response.hovered() { Color32::WHITE } else { Color32::from_gray(232) });
        if response.has_focus() && !remote::active() {
            ui.painter().rect_stroke(rect.expand(3.0), 29.0, Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
        }
        ui.painter().text(rect.left_center() + vec2(30.0, 0.0), Align2::CENTER_CENTER, glyph, glyph_font(16.0), Color32::BLACK);
        ui.painter().galley(pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0), galley, Color32::BLACK);
        if response.clicked() {
            self.take_offer(outcomes);
        }
    }

    fn take_offer(&mut self, outcomes: &mut Vec<Outcome>) {
        if let Some(end) = self.intro_end() {
            self.seek(end);
        } else if self.has_next {
            outcomes.push(Outcome::Next);
        }
    }

    /// Starts again at the same place, for a setting that VLC only reads at the start.
    pub fn restart(&mut self, direct_sound: bool, vlc: &anyhow::Result<&'static Vlc>, ctx: &egui::Context) {
        self.settings.direct_sound = direct_sound;
        self.player = None;
        self.texture = None;
        self.has_played = false;
        self.start(vlc, ctx);
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Android stops drawing in the background: stop the sound too, and continue on return.
    pub fn suspend(&mut self) {
        self.suspended = self.player.take().is_some();
        self.recording = None;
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
fn menu(button: &egui::Response, title: &str, stays: bool, content: impl FnOnce(&mut Ui)) {
    let close = if stays { egui::PopupCloseBehavior::CloseOnClickOutside } else { egui::PopupCloseBehavior::CloseOnClick };
    egui::Popup::menu(button).close_behavior(close).align(egui::RectAlign::TOP_END).gap(12.0).width(290.0).frame(egui::Frame::NONE).show(|ui| {
        if stays {
            remote::menu_stays(ui.ctx());
        }
        let behind = ui.painter().add(egui::Shape::Noop);
        let inner = egui::Frame::new().inner_margin(14.0).show(ui, |ui| {
            ui.style_mut().visuals.override_text_color = Some(Color32::WHITE);
            ui.label(RichText::new(title).size(15.0).family(semibold()));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() * 0.5).min(360.0)).show(ui, |ui| {
                content(ui);
                remote::follow(ui, remote::CARD);
            });
        });
        ui.painter().set(behind, glass::shape(inner.response.rect, 20.0, Color32::from_rgba_unmultiplied(28, 28, 32, 190), 1.0));
    });
}

/// From 0 to 100. True when the viewer let go of it.
fn slider(ui: &mut Ui, value: &mut i64, label: &str) -> bool {
    ui.spacing_mut().slider_width = ui.available_width() - 62.0;
    ui.spacing_mut().interact_size.y = 36.0;
    ui.visuals_mut().selection.bg_fill = Color32::WHITE;
    ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_white_alpha(70);
    let response = ui.add(egui::Slider::new(value, 0..=100).suffix("%").trailing_fill(true));
    response.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, label));
    remote::keeps_sideways(&response, true);
    response.drag_stopped() || (response.changed() && !response.dragged())
}

fn note(ui: &mut Ui, text: &str) {
    // The menu's own layout would stretch the lines.
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| ui.label(RichText::new(text).size(13.0).color(Color32::from_white_alpha(170))));
    ui.add_space(4.0);
}

/// Steps of the mouse wheel, as volume.
fn wheel(ctx: &egui::Context) -> i64 {
    ctx.input(|i| i.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { 5 * (delta.y > 0.0) as i64 - 5 * (delta.y < 0.0) as i64 } else { 0 }).sum())
}

/// The track with this name, or else one in the same language.
fn track_like(tracks: &[(i32, String)], wanted: &str) -> Option<i32> {
    let language = |name: &str| name.split([' ', '(']).next().unwrap_or_default().to_owned();
    let has_language = !wanted.starts_with(|c: char| c.is_ascii_digit()) && !["Track", "Spoor"].contains(&language(wanted).as_str());
    let exact = tracks.iter().find(|t| t.1 == wanted);
    exact.or_else(|| tracks.iter().find(|t| has_language && language(&t.1) == language(wanted))).map(|t| t.0)
}

fn is_intro(chapter: &str) -> bool {
    let name = chapter.trim().to_lowercase();
    ["intro", "opening", "title sequence", "main title"].iter().any(|n| name.contains(n)) || name == "op"
}

fn is_credits(chapter: &str) -> bool {
    let name = chapter.trim().to_lowercase();
    !is_intro(chapter) && (["credits", "ending", "outro", "aftiteling"].iter().any(|n| name.contains(n)) || name == "ed")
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
    static WAS_MAXIMIZED: AtomicBool = AtomicBool::new(false);
    let enter = !is_fullscreen(ctx);
    // A window that is still maximized keeps room for the taskbar, so the picture would get bars.
    if cfg!(windows) && enter {
        WAS_MAXIMIZED.store(window::is_maximized(ctx), Ordering::Relaxed);
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(enter));
    if !enter && WAS_MAXIMIZED.swap(false, Ordering::Relaxed) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

pub fn leave_fullscreen(ctx: &egui::Context) {
    if is_fullscreen(ctx) {
        toggle_fullscreen(ctx);
    }
}

/// A finger instead of a mouse.
const TOUCH: bool = cfg!(target_os = "android");
/// Time for another tap to count as the same gesture, and for the text about a jump.
const AGAIN: Duration = Duration::from_millis(300);
const JUMP_SHOWN: Duration = Duration::from_millis(800);

/// Tells single taps from repeated ones on the same side of the picture.
struct Taps {
    last: Instant,
    side: i32,
    jumps: i32,
    /// The buttons come up unless another tap follows.
    show: bool,
}

impl Default for Taps {
    fn default() -> Self {
        Self { last: Instant::now(), side: 0, jumps: 0, show: false }
    }
}

impl Taps {
    /// Whether this tap is a jump. After the second tap, each next one jumps again.
    fn add(&mut self, side: i32, now: Instant) -> bool {
        let limit = if self.jumps > 0 { JUMP_SHOWN } else { AGAIN };
        let again = side != 0 && side == self.side && now.duration_since(self.last) < limit;
        self.jumps = if again { self.jumps + 1 } else { 0 };
        (self.side, self.last, self.show) = (side, now, self.show && !again);
        again
    }

    /// The side and the number of seconds to tell about.
    fn jumped(&self, now: Instant) -> Option<(i32, i32)> {
        (self.jumps > 0 && now.duration_since(self.last) < JUMP_SHOWN).then_some((self.side, self.jumps * 10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_goes_faster_but_not_through_a_short_film() {
        let two_hours = 7_200_000;
        assert_eq!(super::step(0, two_hours), 5_000);
        assert!((0..60).map(|held| super::step(held, two_hours)).is_sorted());
        assert_eq!(super::step(100, two_hours), 48_000);
        assert_eq!(super::step(100, 300_000), 5_000);
    }

    #[test]
    fn repeated_pictures_are_not_missed_pictures() {
        assert_eq!(super::without_repeats([20.0, 12.0], 10.0), [10.0, 10.0], "shown twice, and some of those passed over");
        assert_eq!(super::without_repeats([20.0, 6.0], 10.0), [10.0, 6.0], "really missed");
        assert_eq!(super::without_repeats([24.0, 20.0], 24.0), [24.0, 20.0]);
        assert_eq!(super::without_repeats([50.0, 40.0], 25.0), [50.0, 40.0], "fields made into pictures");
        assert_eq!(super::without_repeats([20.0, 12.0], 0.0), [20.0, 12.0], "not known");
    }

    #[test]
    fn finds_the_language_from_last_time() {
        let tracks = |names: &[&str]| names.iter().enumerate().map(|(i, n)| (i as i32, (*n).to_owned())).collect::<Vec<_>>();
        let found = tracks(&["English", "Dutch (Commentary)", "Dutch", "Turkish"]);
        assert_eq!(track_like(&found, "Dutch"), Some(2));
        assert_eq!(track_like(&found, "Turkish (Stereo)"), Some(3));
        assert_eq!(track_like(&found, "German"), None);
        assert_eq!(track_like(&tracks(&["Track 1", "Track 2"]), "Track 2"), Some(1));
        assert_eq!(track_like(&tracks(&["Track 1", "Track 2"]), "Track 3"), None);
    }

    #[test]
    fn knows_intros_and_credits_by_their_chapter() {
        for (name, intro, credits) in [("Intro", true, false), ("Opening Credits", true, false), ("End Credits", false, true), ("OP", true, false), ("Chapter 3", false, false)] {
            assert_eq!((is_intro(name), is_credits(name)), (intro, credits), "{name}");
        }
    }

    #[test]
    fn tells_one_tap_from_two() {
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut taps = Taps::default();
        assert!(!taps.add(1, start + ms(1000)));
        assert!(taps.add(1, start + ms(1200)));
        assert!(taps.add(1, start + ms(1800)), "goes on with single taps");
        assert_eq!(taps.jumped(start + ms(1900)), Some((1, 20)));
        assert_eq!(taps.jumped(start + ms(2700)), None);
        assert!(!taps.add(-1, start + ms(1900)), "the other side");
        assert!(!taps.add(-1, start + ms(2400)), "too late");
        assert!(!taps.add(0, start + ms(2500)) && !taps.add(0, start + ms(2600)), "the middle");
        assert_eq!(taps.jumped(start + ms(2600)), None);
    }
}

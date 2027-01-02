//! De interface: lijsten, gids, details en beheer.

use crate::db::{Db, Filter, Item, Kind, Order, PlanState, Planned, Playlist, Profile, Program, Query, Watched, now};
use crate::player::{self, Outcome, PlayerScreen, clock};
use crate::recording::{self, Recording};
use crate::schedule;
use crate::server;
use crate::vlc::Vlc;
use crate::update::{self, Update};
use crate::xtream::{self, Info};
use crate::{glass, import, language, platform, remote, swipe, text, window};
use anyhow::Result;
use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Key, Layout, Rect, RichText, Sense, TextStyle, Ui, Vec2, pos2, vec2};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x3B, 0x30);
/// Dark enough for small white letters.
pub const BADGE: Color32 = Color32::from_rgb(0xDB, 0x25, 0x1A);
const GOLD: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x1C);
const BACKGROUND: Color32 = Color32::BLACK;
const SURFACE: Color32 = Color32::from_rgb(0x17, 0x17, 0x19);
const RAISED: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x31);
const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF7);
const MUTED: Color32 = Color32::from_rgb(0xAE, 0xAE, 0xB4);
const DIM: Color32 = Color32::from_rgb(0x80, 0x80, 0x88);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0xB4, 0xA8);

const PAGE: usize = 200;
/// How many titles a row on the home and search screens holds.
const ROW: usize = 24;
const LOGO: &str = "bytes://logo.png";
pub const FULL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_DUTCH: [&str; 12] =
    ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const WEEKDAYS_DUTCH: [&str; 7] = ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"];

fn weekday(day: NaiveDate) -> &'static str {
    t!(WEEKDAYS, WEEKDAYS_DUTCH)[day.weekday().num_days_from_monday() as usize]
}

/// Glyphs from Font Awesome Free (OFL 1.1).
pub mod icons {
    pub const HOME: &str = "\u{f015}";
    pub const TV: &str = "\u{f26c}";
    pub const FILM: &str = "\u{f008}";
    pub const SERIES: &str = "\u{e131}";
    pub const CALENDAR: &str = "\u{f073}";
    pub const GEAR: &str = "\u{f013}";
    pub const STAR: &str = "\u{f005}";
    pub const PLAY: &str = "\u{f04b}";
    pub const PAUSE: &str = "\u{f04c}";
    pub const BACK: &str = "\u{f060}";
    pub const EXPAND: &str = "\u{f065}";
    pub const TRASH: &str = "\u{f1f8}";
    pub const REFRESH: &str = "\u{f2f1}";
    pub const LEFT: &str = "\u{f053}";
    pub const RIGHT: &str = "\u{f054}";
    pub const SEARCH: &str = "\u{f002}";
    pub const CLOSE: &str = "\u{f00d}";
    pub const REWIND: &str = "\u{f0e2}";
    pub const FORWARD: &str = "\u{f01e}";
    pub const SOUND: &str = "\u{f028}";
    pub const SUBTITLES: &str = "\u{f20a}";
    pub const UPSCALE: &str = "\u{e2ca}";
    pub const CHECK: &str = "\u{f00c}";
    pub const NEXT: &str = "\u{f051}";
    pub const FORWARD_ALL: &str = "\u{f04e}";
    pub const TRACKS: &str = "\u{f025}";
    pub const QUIET: &str = "\u{f027}";
    pub const MUTED: &str = "\u{f6a9}";
    pub const REPLAY: &str = "\u{f1da}";
    pub const ERASE: &str = "\u{f55a}";
    pub const CAPITALS: &str = "\u{f062}";
}

pub fn icon(glyph: &str) -> RichText {
    RichText::new(glyph).family(FontFamily::Name("icons".into()))
}

/// Two arrows for a row that moves sideways. Returns how far to move it.
/// What is chosen stays clear of the navigation that lies over a page, with the title of its row.
fn under_bar(height: f32) -> egui::epaint::MarginF32 {
    egui::epaint::MarginF32 { left: 0.0, right: 0.0, top: height + 56.0, bottom: 34.0 }
}

fn arrows(ui: &mut Ui, what: &str) -> f32 {
    let mut move_by = 0.0;
    for (glyph, label, side) in [(icons::RIGHT, t!("Forward", "Verder"), -1.0), (icons::LEFT, t!("Back", "Terug"), 1.0)] {
        if icon_button(ui, glyph, &format!("{label}: {what}")).clicked() {
            move_by = side * ui.ctx().content_rect().width() * 0.7;
        }
    }
    move_by
}

/// Without a border; the label is for screen readers and the tooltip.
pub fn icon_button(ui: &mut Ui, glyph: &str, label: &str) -> egui::Response {
    icon_button_colored(ui, glyph, label, TEXT)
}

fn icon_button_colored(ui: &mut Ui, glyph: &str, label: &str, color: Color32) -> egui::Response {
    let button = egui::Button::new(icon(glyph).size(18.0).color(color)).frame(false).min_size(Vec2::splat(44.0));
    let response = ui.add(button).on_hover_text(label);
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

#[derive(Clone, Copy, PartialEq, Debug, Hash)]
enum Tab {
    Home,
    List(Kind),
    Guide,
    Search,
    Manage,
    Recordings,
}

/// Sizes to choose from, in percent.
const SIZES: [i64; 7] = [60, 70, 80, 90, 100, 115, 130];

/// Height of a television in points: 540 as Android TV itself does it, more when everything is smaller.
fn tv_height(size: i64) -> f32 {
    54000.0 / size as f32
}

/// Elsewhere the browser downloads an update, and the viewer installs it.
const SELF_UPDATING: bool = cfg!(not(any(target_os = "android", target_os = "macos")));

/// This many seconds to answer before a new version installs.
const UPDATE_WAIT: u64 = 30;

fn good_moment(now: i64, later: i64, plays: bool, records: bool) -> bool {
    !plays && !records && now >= later
}

/// With the English and the Dutch name.
const TABS: [(Tab, &str, &str, &str); 6] = [
    (Tab::Home, "For You", "Voor jou", icons::HOME),
    (Tab::List(Kind::Movie), "Movies", "Films", icons::FILM),
    (Tab::List(Kind::Series), "Shows", "Series", icons::SERIES),
    (Tab::List(Kind::Live), "Live", "Live", icons::TV),
    (Tab::Guide, "Guide", "Gids", icons::CALENDAR),
    (Tab::Recordings, "Replay", "Kijk terug", icons::REPLAY),
];
/// Height of the floating tabs at the bottom of a phone, and of the room they take.
const BOTTOM_BAR: f32 = 64.0;
const BOTTOM_ROOM: f32 = BOTTOM_BAR + 18.0;

/// A titled row of cards that scrolls sideways.
struct Row {
    title: &'static str,
    kind: Kind,
    filter: Filter,
    items: Vec<Item>,
}

#[derive(Default)]
struct HomeState {
    /// The name of the app would lie over other text.
    scrolled: bool,
    rows: Vec<Row>,
    hero: Option<Detail>,
    loaded: u64,
}

#[derive(Default)]
struct SearchState {
    text: String,
    rows: Vec<Row>,
    programs: Vec<(Item, Program)>,
    all_programs: bool,
    loaded: u64,
}

#[derive(Default)]
struct ListState {
    search: String,
    group: Option<String>,
    language: Option<String>,
    filter: Filter,
    /// Of the favorites.
    order: Order,
    groups: Vec<String>,
    languages: Vec<String>,
    items: Vec<Item>,
    /// App::version this was loaded at; 0 means reload.
    loaded: u64,
    at_end: bool,
}

#[derive(Default)]
struct GuideState {
    channels: Vec<Item>,
    /// Days from today; the importer stores yesterday up to three days ahead.
    day: i64,
    /// Per channel id, filled as channels scroll into view.
    programs: HashMap<String, Vec<Program>>,
    selected: Option<(Item, Program)>,
    loaded: u64,
    /// The day `programs` belongs to.
    shown: Option<NaiveDate>,
    /// Just now, with a remote: the buttons for it get the focus.
    chosen: bool,
}

struct Detail {
    item: Item,
    info: Info,
    resume: i64,
    season: usize,
    /// Which part of a long season is shown, see `PART`.
    part: usize,
    /// Show the episode to continue with, also when its season has many.
    jump: Cell<bool>,
    busy: bool,
    error: Option<String>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Source {
    #[default]
    Url,
    File,
    Xtream,
}

#[derive(Default)]
struct AddForm {
    source: Source,
    address: String,
    file: Option<PathBuf>,
    username: String,
    password: String,
    name: String,
    epg: String,
    error: Option<String>,
}

enum Action {
    Open(Item),
    Play { item: Item, parent: Option<Item>, from_start: bool },
    Favorite(String),
    OpenAddForm,
    Import(Playlist),
    UsePlaylist(i64),
    UseProfile(i64),
    AddProfile(String),
    Ask(Question),
    CheckUpdate,
    Update(Update),
    HideUpdate,
    InstallReady,
    /// With a search text.
    Show(Kind, Filter, String),
    /// Record a programme of this channel.
    Plan(Item, Program),
    CancelPlan(i64),
    /// Record on the server: a programme, or what is on now.
    ServerRecord(Item, Option<Program>),
    /// Stop it, or delete it too.
    ServerStop(String, bool),
    Search,
    Fullscreen,
    ClosePlayer,
    SoundDevice(String),
    DirectSound(bool),
    /// A setting that is on or off.
    Switch(&'static str, bool),
    FullNames(bool),
    /// Size of everything on the screen, in percent.
    Size(i64),
    Dutch(bool),
}

enum UpdateState {
    Checking,
    Current,
    Available(Update),
    Installing,
    /// Android: downloaded, and waiting for a good moment. With its address for the installer of Android.
    Ready(Update, String),
    Failed(String),
}

#[expect(clippy::enum_variant_names)]
enum Question {
    DeletePlaylist(Playlist),
    DeleteProfile(Profile),
    /// The title and the folder.
    DeleteRecording(String, PathBuf),
    /// The title and the id.
    DeleteServerRecording(String, String),
}

/// Results from background threads.
enum Message {
    Imported { playlist: Playlist, is_new: bool, result: Result<(usize, Result<usize>)> },
    GuideRefreshed,
    /// The list was brought up to date without the viewer asking.
    ListRefreshed(Result<Playlist>),
    /// A planned recording started or ended.
    PlanChanged,
    /// What is recorded on the server of this playlist, and what there is to tell after something was asked.
    Server { playlist: i64, result: Result<Option<Vec<server::Recording>>>, told: Option<Result<()>> },
    UpdateChecked(Result<Option<Update>>),
    UpdateInstalled(Result<()>),
    UpdateFetched(Update, Result<String>),
    Details { key: String, result: Result<Info> },
    SoundDevices(Vec<(String, String)>),
    #[cfg_attr(target_os = "android", expect(dead_code))]
    PickedFile(PathBuf),
}

pub struct App {
    db: Db,
    db_path: PathBuf,
    ctx: egui::Context,
    sender: Sender<Message>,
    messages: Receiver<Message>,
    vlc: Option<Result<&'static Vlc>>,

    playlists: Vec<Playlist>,
    profiles: Vec<Profile>,
    playlist: Option<Playlist>,
    profile: i64,
    favorites: HashSet<String>,
    on_now: HashMap<String, Program>,
    on_now_at: i64,
    /// Programmes of one channel key, as read at a moment.
    upcoming: (String, i64, Vec<Program>),
    /// Goes up whenever the lists are out of date.
    version: u64,

    tab: Tab,
    home: HomeState,
    search: SearchState,
    lists: [ListState; 3],
    guide: GuideState,
    detail: Option<Detail>,
    add: Option<AddForm>,
    player: Option<PlayerScreen>,
    /// The title or channel that plays, for the order of the favorites.
    watching: Option<(String, Instant)>,
    /// The player sits next to the channel list, or in a corner of any other screen, instead of filling the window.
    docked: bool,
    detail_scrolled: Cell<bool>,
    /// The remote goes to the close button of the small picture once.
    to_corner: bool,
    /// The episodes of the series that is playing.
    episodes: Vec<Item>,
    watched: HashMap<String, Watched>,
    player_settings: player::Settings,
    auto_update: bool,
    sound_devices: Vec<(String, String)>,
    recordings: Vec<Recording>,
    planned: Vec<Planned>,
    /// Recordings on the server of the playlist; nothing when it can't record for this viewer.
    on_server: Option<Vec<server::Recording>>,
    server_asked: std::time::Instant,
    /// Setting: show episode names exactly as the provider sends them.
    full_names: bool,
    /// Size of everything on the screen, in percent; smaller shows more.
    size: i64,
    /// The size as it is drawn now.
    drawn_size: i64,
    /// Setting: record on this device, also when the server can.
    record_here: bool,
    new_profile: String,
    busy: Option<String>,
    question: Option<Question>,
    notice: Option<(String, String)>,
    update: UpdateState,
    /// "Later" hides the bar until the next start; Beheer keeps showing the update.
    update_hidden: bool,
    /// Not before this time, in seconds: the viewer postponed it.
    update_later: i64,
    /// Since when the question to install is on the screen.
    update_asked: Option<Instant>,
    update_checked: Instant,
    update_by_browser: bool,
    /// When the app last brought the list up to date by itself.
    list_tried: Option<Instant>,
    remote: remote::Remote,
}

pub fn run(options: eframe::NativeOptions) -> eframe::Result {
    let dir = platform::data_dir();
    let options = eframe::NativeOptions { persistence_path: Some(dir.join("window.ron")), ..options };
    platform::run_native("mijn-iptv", options, Box::new(move |cc| Ok(Box::new(App::new(cc.egui_ctx.clone(), dir)?))))
}

impl App {
    fn new(ctx: egui::Context, dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let db_path = dir.join("mijn-iptv.db");
        let db = Db::open(&db_path)?;
        egui_extras::install_image_loaders(&ctx);
        ctx.include_bytes(LOGO, include_bytes!("../assets/icon.png").as_slice());
        apply_style(&ctx);
        let (sender, messages) = channel();
        let mut app = Self {
            db,
            db_path,
            ctx,
            sender,
            messages,
            vlc: None,
            playlists: vec![],
            profiles: vec![],
            playlist: None,
            profile: 0,
            favorites: HashSet::new(),
            on_now: HashMap::new(),
            on_now_at: 0,
            upcoming: Default::default(),
            version: 0,
            tab: Tab::Home,
            home: Default::default(),
            search: Default::default(),
            lists: Default::default(),
            guide: Default::default(),
            detail: None,
            add: None,
            player: None,
            watching: None,
            docked: false,
            detail_scrolled: Cell::new(false),
            to_corner: false,
            episodes: vec![],
            watched: HashMap::new(),
            player_settings: Default::default(),
            auto_update: false,
            sound_devices: vec![],
            recordings: vec![],
            planned: vec![],
            on_server: None,
            server_asked: std::time::Instant::now(),
            full_names: false,
            size: 100,
            drawn_size: 100,
            record_here: false,
            new_profile: String::new(),
            busy: None,
            question: None,
            notice: None,
            update: UpdateState::Checking,
            update_hidden: false,
            update_later: 0,
            update_asked: None,
            update_checked: Instant::now(),
            update_by_browser: false,
            list_tried: None,
            remote: Default::default(),
        };
        app.reload()?;
        app.return_to_last_place()?;
        update::clean_up();
        app.update_later = app.db.setting("update_later")?;
        app.check_update();
        app.refresh_old_guide();
        app.ask_server(None);
        let (sender, ctx) = (app.sender.clone(), app.ctx.clone());
        schedule::start(app.db_path.clone(), move || {
            let _ = sender.send(Message::PlanChanged);
            ctx.request_repaint();
        });
        Ok(app)
    }

    /// Reads playlists, profiles and favorites again and marks all lists as out of date.
    fn reload(&mut self) -> Result<()> {
        self.playlists = self.db.playlists()?;
        self.profiles = self.db.profiles()?;
        let (playlist, profile) = (self.db.setting("playlist")?, self.db.setting("profile")?);
        self.full_names = self.db.setting("full_names")? != 0;
        self.size = (100 + self.db.setting("size")?).clamp(SIZES[0], SIZES[SIZES.len() - 1]);
        text::set_dutch(self.db.setting("dutch")? != 0);
        let before = self.playlist.take();
        self.playlist = self.playlists.iter().find(|p| p.id == playlist).or(self.playlists.first()).cloned();
        self.record_here = self.db.setting("record_here")? != 0;
        if before.is_some_and(|b| self.playlist.as_ref().is_none_or(|p| (b.id, &b.source, &b.username, &b.password) != (p.id, &p.source, &p.username, &p.password))) {
            self.on_server = None;
            self.ask_server(None);
        }
        self.profile = self.profiles.iter().find(|p| p.id == profile).or(self.profiles.first()).map_or(0, |p| p.id);
        self.favorites = self.db.favorites(self.profile)?;
        self.watched = self.db.watched(self.profile)?;
        // On Android on from the start: there is no store that does it.
        self.auto_update = if cfg!(target_os = "android") { self.db.setting("no_auto_update")? == 0 } else { self.db.setting("auto_update")? != 0 };
        crate::vlc::HARDWARE.store(self.db.setting("no_video_chip")? == 0, Ordering::Relaxed);
        let [audio, subtitles] = player::LANGUAGES;
        self.player_settings = player::Settings {
            upscaling: self.db.setting("upscaling")?,
            quality: player::QUALITY + self.db.setting("upscale_quality")?,
            denoise: self.db.setting("denoise")? != 0,
            volume: 100 - self.db.setting("quieter")?,
            languages: [self.db.text_setting(audio)?, self.db.text_setting(subtitles)?],
            sound_device: self.db.text_setting("sound_device")?,
            direct_sound: self.db.setting("direct_sound")? != 0,
            autoplay: self.db.setting("no_autoplay")? == 0,
            info: self.db.setting("stream_info")? != 0,
            match_rate: self.db.setting("no_match_rate")? == 0,
        };
        self.on_now_at = 0;
        self.version += 1;
        self.find_recordings();
        Ok(())
    }

    /// Shows a database error instead of losing it.
    fn check<T: Default>(&mut self, result: Result<T>) -> T {
        result.unwrap_or_else(|error| {
            log::error!("{error:#}");
            self.notice = Some((t!("Something went wrong", "Er ging iets mis").into(), error.to_string()));
            T::default()
        })
    }

    fn spawn(&self, work: impl FnOnce() -> Message + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
    }

    /// Opens the title or screen that was open when the app was closed.
    fn return_to_last_place(&mut self) -> Result<()> {
        let (Some(playlist), place) = (&self.playlist, self.db.text_setting("last_place")?) else { return Ok(()) };
        if let Some(key) = place.strip_prefix("title:") {
            if let Some(item) = self.db.item(playlist.id, key)? {
                self.tab = Tab::List(item.kind);
                self.detail = Some(self.load_detail(item));
            }
        } else if let Some((tab, ..)) = place.strip_prefix("tab:").and_then(|n| TABS.get(n.parse::<usize>().ok()?)) {
            self.tab = *tab;
        }
        Ok(())
    }

    fn last_place(&self) -> String {
        let playing = self.player.as_ref().map(|p| p.parent.as_ref().unwrap_or(p.item())).filter(|i| i.kind != Kind::Live);
        match playing.or(self.detail.as_ref().map(|d| &d.item)) {
            Some(item) => format!("title:{}", item.key),
            None => TABS.iter().position(|(tab, ..)| *tab == self.tab).map_or(String::new(), |n| format!("tab:{n}")),
        }
    }

    /// The server gives films other numbers now and then; an old list then asks for what is no longer there. So the list is
    /// never older than a day, and a film that does not start brings it up to date at once.
    fn refresh_old_list(&mut self) {
        let failed = self.player.as_ref().is_some_and(PlayerScreen::never_started);
        let (age, pause) = if failed { (10 * 60, 10 * 60) } else { (24 * 3600, 3600) };
        if self.busy.is_some() || (self.player.is_some() && !failed) || self.list_tried.is_some_and(|t| t.elapsed().as_secs() < pause) {
            return;
        }
        let Some(mut playlist) = self.playlist.clone().filter(|p| p.refreshed < now() - age && !import::is_file(&p.source)) else { return };
        self.list_tried = Some(Instant::now());
        if let (true, Some(player)) = (failed, &mut self.player)
            && player.item().kind == Kind::Movie
        {
            player.explain(t!("This film can't be played. Your list is being refreshed, then the app tries again.", "Deze film start niet. Je lijst wordt bijgewerkt, daarna probeert de app het opnieuw."));
        }
        let path = self.db_path.clone();
        self.spawn(move || Message::ListRefreshed(Db::open(&path).and_then(|mut db| import::import_playlist(&mut db, &mut playlist)).map(|_| playlist)));
    }

    /// The film that did not start, with the address it has now.
    fn try_film_again(&mut self) {
        let Some(old) = self.player.as_ref().filter(|p| p.never_started() && p.item().kind == Kind::Movie).map(|p| p.item().clone()) else { return };
        let Some(playlist) = self.playlist.as_ref().map(|p| p.id) else { return };
        let found = self.db.find(&Query { playlist, profile: self.profile, kind: old.kind, search: &old.name, group: None, language: None, filter: Filter::All, order: Order::default() }, 0, 50);
        if let Some(new) = self.check(found).into_iter().find(|i| i.name == old.name && i.url != old.url) {
            self.play(new, None, false);
        } else {
            self.give_up_on_film();
        }
    }

    /// Otherwise it keeps saying that it will try again.
    fn give_up_on_film(&mut self) {
        if let Some(player) = self.player.as_mut().filter(|p| p.never_started() && p.item().kind == Kind::Movie) {
            player.explain(t!("This film can't be played. Your provider may not have it any more.", "Deze film start niet. Misschien heeft je aanbieder hem niet meer."));
        }
    }

    fn refresh_old_guide(&self) {
        let Some(playlist) = self.playlist.clone().filter(|p| p.epg_url.is_some() && p.epg_refreshed < now() - 12 * 3600) else { return };
        let path = self.db_path.clone();
        self.spawn(move || {
            // Offline at startup is normal; the stored guide stays. "Vernieuwen" does report errors.
            if let Err(error) = Db::open(&path).and_then(|mut db| import::import_guide(&mut db, &playlist)) {
                log::warn!("{error:#}");
            }
            Message::GuideRefreshed
        });
    }

    /// Asks the server what it records, after doing this first.
    fn ask_server(&mut self, first: Option<Box<dyn FnOnce(&Playlist) -> Result<()> + Send>>) {
        self.server_asked = std::time::Instant::now();
        let Some(playlist) = self.playlist.clone() else { return };
        self.spawn(move || {
            let told = first.map(|first| first(&playlist));
            Message::Server { playlist: playlist.id, result: server::recordings(&playlist), told }
        });
    }

    /// Recordings start and end there without the app.
    fn follow_server(&mut self) {
        let Some(found) = &self.on_server else { return };
        let busy = found.iter().any(|r| matches!(r.state, server::State::Busy | server::State::Finishing));
        let wait = std::time::Duration::from_secs(if self.tab == Tab::Recordings && self.player.is_none() { 8 } else if busy { 30 } else { 300 });
        if self.server_asked.elapsed() >= wait {
            self.ask_server(None);
        }
        self.ctx.request_repaint_after(wait);
    }

    fn records_on_server(&self) -> bool {
        self.on_server.is_some() && !self.record_here
    }

    fn check_update(&mut self) {
        self.update = UpdateState::Checking;
        self.update_checked = Instant::now();
        self.spawn(|| Message::UpdateChecked(update::check()));
    }

    fn install_update(&mut self, update: Update) {
        if cfg!(target_os = "android") && !self.update_by_browser {
            self.update = UpdateState::Installing;
            self.spawn(move || {
                let result = platform::fetch_update(&update.url);
                Message::UpdateFetched(update, result)
            });
        } else if cfg!(any(target_os = "android", target_os = "macos")) {
            // The browser downloads it; moving the new app is up to the user.
            self.ctx.open_url(egui::OpenUrl::new_tab(update.url));
        } else {
            self.update = UpdateState::Installing;
            self.spawn(move || Message::UpdateInstalled(update::install(&update)));
        }
    }

    /// Hands the new version to Android, which asks once more. If the viewer says no there, it waits for a day.
    fn install_ready(&mut self) {
        let UpdateState::Ready(_, file) = &self.update else { return };
        let result = platform::install_update(file);
        self.postpone_update(86_400);
        self.check(result);
    }

    fn postpone_update(&mut self, seconds: i64) {
        self.update_asked = None;
        self.update_later = now() + seconds;
        // Also when the app starts again.
        let result = self.db.set_setting("update_later", self.update_later);
        self.check(result);
    }

    /// Nothing plays, nothing records or soon will, and the viewer did not postpone it.
    fn can_update(&self) -> bool {
        let recording = self.planned.iter().any(|p| p.state == PlanState::Busy || (p.start..p.end).contains(&(now() + 15 * 60)) || (p.start > now() && p.start < now() + 15 * 60));
        good_moment(now(), self.update_later, self.player.is_some(), recording) && self.add.is_none() && self.question.is_none() && self.notice.is_none()
    }

    /// Asks to install what is ready, and goes ahead when nobody answers.
    fn ask_update(&mut self, ctx: &egui::Context) {
        // A box stays on for weeks; looking once at the start is not enough there.
        let waits = match self.update {
            UpdateState::Current | UpdateState::Failed(_) => true,
            UpdateState::Available(_) => !self.update_by_browser && now() >= self.update_later,
            _ => false,
        };
        if cfg!(target_os = "android") && self.auto_update && self.player.is_none() && self.update_checked.elapsed().as_secs() > 6 * 3600 && waits {
            self.check_update();
        }
        let UpdateState::Ready(update, _) = &self.update else { return };
        if !self.auto_update || !self.can_update() {
            self.update_asked = None;
            return;
        }
        let waited = self.update_asked.get_or_insert_with(Instant::now).elapsed().as_secs();
        let left = UPDATE_WAIT.saturating_sub(waited);
        let text = tf!("Version {} is ready. It installs in {} seconds.", "Versie {} staat klaar. Over {} seconden wordt hij geïnstalleerd.", update.version, left);
        let modal = egui::Modal::new(egui::Id::unique("new version")).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_width(440.0_f32.min(ctx.content_rect().width() - 60.0));
            ui.heading(t!("New version", "Nieuwe versie"));
            ui.label(text);
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                let install = primary_button(ui, t!("Install now", "Nu installeren"));
                remote::start_here(&install);
                let mut later = None;
                for (label, seconds) in [(t!("In 4 hours", "Over 4 uur"), 4 * 3600), (t!("Tomorrow", "Morgen"), 86_400)] {
                    if ui.add(egui::Button::new(label).fill(RAISED).min_size(vec2(0.0, 40.0))).clicked() {
                        later = Some(seconds);
                    }
                }
                (install.clicked(), later)
            })
            .inner
        });
        let (install, later) = modal.inner;
        if let Some(seconds) = later {
            self.postpone_update(seconds);
        } else if modal.should_close() {
            self.postpone_update(4 * 3600);
        } else if install || left == 0 {
            self.install_ready();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    fn handle_messages(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::GuideRefreshed => {
                    let result = self.reload();
                    self.check(result);
                }
                Message::ListRefreshed(Ok(_)) => {
                    let result = self.reload();
                    self.check(result);
                    self.home.hero = None;
                    self.try_film_again();
                }
                // Offline for a moment: the stored list stays, and the next try comes by itself.
                Message::ListRefreshed(Err(error)) => {
                    log::warn!("list: {error:#}");
                    self.give_up_on_film();
                }
                Message::PlanChanged => self.find_recordings(),
                Message::Server { playlist, result, told } if self.playlist.as_ref().is_some_and(|p| p.id == playlist) => {
                    match result {
                        Ok(found) => self.on_server = found,
                        // Out of reach for a moment: what we knew still holds.
                        Err(error) => log::warn!("server: {error:#}"),
                    }
                    if let Some(Err(error)) = told {
                        self.notice = Some((t!("Recording on the server", "Opnemen op de server").into(), error.to_string()));
                    }
                }
                Message::Server { .. } => {}
                Message::UpdateChecked(result) => {
                    self.update = match result {
                        Ok(Some(update)) => UpdateState::Available(update),
                        Ok(None) => UpdateState::Current,
                        Err(error) => UpdateState::Failed(error.to_string()),
                    };
                    // Only right after the start, so nothing that plays is interrupted.
                    if let UpdateState::Available(update) = &self.update
                        && self.auto_update
                        && (SELF_UPDATING || cfg!(target_os = "android") && now() >= self.update_later)
                        && self.player.is_none()
                        && !self.planned.iter().any(|p| p.state == PlanState::Busy)
                    {
                        self.install_update(update.clone());
                    }
                }
                Message::SoundDevices(devices) => self.sound_devices = devices,
                Message::UpdateInstalled(Ok(())) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Message::UpdateFetched(update, Ok(file)) => self.update = UpdateState::Ready(update, file),
                // Without the download service of Android the browser can still do it.
                Message::UpdateFetched(update, Err(error)) => {
                    log::warn!("update: {error:#}");
                    self.update_by_browser = true;
                    self.update = UpdateState::Available(update);
                }
                Message::UpdateInstalled(Err(error)) => {
                    self.notice = Some((t!("Update failed", "Bijwerken mislukt").into(), error.to_string()));
                    self.update = UpdateState::Failed(error.to_string());
                }
                Message::PickedFile(path) => {
                    if let Some(form) = &mut self.add {
                        form.file = Some(path);
                    }
                }
                Message::Details { key, result } => {
                    let (info, error) = match result {
                        Ok(info) => (info, None),
                        Err(error) => (Info::default(), Some(error.to_string())),
                    };
                    for detail in [&mut self.detail, &mut self.home.hero].into_iter().flatten().filter(|d| d.item.key == key) {
                        detail.busy = false;
                        detail.error = error.clone();
                        detail.info = info.clone();
                    }
                    self.point_at_episode();
                }
                Message::Imported { playlist, is_new, result } => self.imported(playlist, is_new, result),
            }
        }
    }

    fn imported(&mut self, playlist: Playlist, is_new: bool, result: Result<(usize, Result<usize>)>) {
        self.busy = None;
        match result {
            Ok((items, guide)) => {
                if is_new {
                    let result = self.db.set_setting("playlist", playlist.id);
                    self.check(result);
                    self.add = None;
                    self.detail = None;
                    self.tab = Tab::List(Kind::Live);
                }
                match guide {
                    Ok(programs) if !is_new => {
                        self.notice = Some((t!("Refreshed", "Vernieuwd").into(), tf!("{} titles and {} programs in the guide.", "{} titels en {} programma's in de gids.", items, programs)));
                    }
                    Ok(_) => {}
                    Err(error) => self.notice = Some((t!("The channels were loaded, the guide was not", "De zenders zijn opgehaald, de gids niet").into(), error.to_string())),
                }
                let result = self.reload();
                self.check(result);
            }
            Err(error) => match &mut self.add {
                Some(form) if is_new => form.error = Some(error.to_string()),
                _ => self.notice = Some((t!("Loading failed", "Ophalen mislukt").into(), error.to_string())),
            },
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Open(item) if item.kind == Kind::Live => {
                let same = self.player.as_ref().is_some_and(|p| p.key() == item.key);
                if same {
                    self.act(Action::Fullscreen);
                } else {
                    let dock = self.can_dock(self.tab);
                    self.play(item, None, false);
                    self.docked = dock;
                }
            }
            Action::Open(item) => self.detail = Some(self.load_detail(item)),
            // It is already playing in the corner.
            Action::Play { item, from_start: false, .. } if self.docked && self.player.as_ref().is_some_and(|p| p.key() == item.key) => self.act(Action::Fullscreen),
            Action::Play { item, parent, from_start } => self.play(item, parent, from_start),
            Action::Favorite(key) => {
                let on = !self.favorites.contains(&key);
                let result = self.db.set_favorite(self.profile, &key, on);
                self.check(result);
                if on {
                    self.favorites.insert(key);
                } else {
                    self.favorites.remove(&key);
                }
                for list in self.lists.iter_mut().filter(|l| l.filter == Filter::Favorites) {
                    list.loaded = 0;
                }
                self.home.loaded = 0;
            }
            Action::OpenAddForm => self.add = Some(AddForm::default()),
            Action::Import(playlist) => self.import(playlist),
            Action::UsePlaylist(id) => self.choose("playlist", id),
            Action::UseProfile(id) => self.choose("profile", id),
            Action::AddProfile(name) => {
                let result = self.db.add_profile(&name).and_then(|()| self.reload());
                self.check(result);
            }
            Action::Ask(question) => self.question = Some(question),
            Action::CheckUpdate => self.check_update(),
            Action::Update(update) => {
                self.update_later = 0;
                self.install_update(update);
            }
            Action::InstallReady => self.install_ready(),
            Action::HideUpdate => self.update_hidden = true,
            Action::Show(kind, filter, search) => {
                self.lists[kind as usize] = ListState { filter, search, ..Default::default() };
                self.go_to(Tab::List(kind));
            }
            Action::Plan(channel, program) => {
                let first = !self.planned.iter().any(|p| p.state != PlanState::Missed);
                let result = self.db.plan(self.playlist.as_ref().map_or(0, |p| p.id), &channel, &program);
                self.check(result);
                self.find_recordings();
                if first && program.start > now() {
                    self.notice = Some((t!("Recording planned", "Opname gepland").into(), if cfg!(target_os = "android") {
                        t!("Keep PulseTv open on the screen while it is on, or the recording stops. Your plans are in Replay.", "Laat PulseTv tijdens de uitzending open op het scherm, anders stopt de opname. Je planning staat bij Kijk terug.")
                    } else {
                        t!("Leave PulseTv open and the computer on. You can minimize the window. Your plans are in Replay.", "Laat PulseTv open en de computer aan. Het venster mag je minimaliseren. Je planning staat bij Kijk terug.")
                    }.into()));
                }
            }
            Action::CancelPlan(id) => {
                let result = self.db.cancel_plan(id);
                self.check(result);
                self.find_recordings();
            }
            Action::ServerRecord(channel, program) => {
                let program = program.map(|p| (p.title, p.start, p.end));
                self.ask_server(Some(Box::new(move |p| server::record(p, &channel, program.as_ref().map(|(title, start, end)| (title.as_str(), *start, *end)), now()))));
            }
            Action::ServerStop(id, delete) => self.ask_server(Some(Box::new(move |p| server::stop(p, &id, delete)))),
            Action::Search => {
                let kinds = [(t!("Channels", "Zenders"), Kind::Live, Filter::All), (t!("Movies", "Films"), Kind::Movie, Filter::All), (t!("Shows", "Series"), Kind::Series, Filter::All)];
                let found = self.rows(&kinds, &self.search.text);
                self.search.rows = self.check(found);
                let found = match &self.playlist {
                    Some(p) if self.search.text.trim().chars().count() > 1 => self.db.find_programs(p.id, &self.search.text, now()),
                    _ => Ok(vec![]),
                };
                self.search.programs = self.check(found);
                self.search.loaded = self.version;
            }
            Action::ClosePlayer => self.close_player(),
            Action::SoundDevice(id) => {
                let result = self.db.set_setting("sound_device", &id).and_then(|()| self.reload());
                self.check(result);
            }
            Action::DirectSound(on) => self.set_direct_sound(on),
            Action::Switch(name, on) => self.choose(name, on.into()),
            Action::Dutch(on) => {
                self.choose("dutch", on.into());
                // Its length is a text in the old language.
                self.home.hero = None;
            }
            Action::FullNames(on) => self.choose("full_names", on.into()),
            Action::Size(percent) => self.choose("size", percent - 100),
            Action::Fullscreen => {
                self.docked = false;
                if let Some(player) = &mut self.player {
                    player.show_controls();
                }
            }
        }
    }

    fn choose(&mut self, setting: &str, id: i64) {
        let result = self.db.set_setting(setting, id).and_then(|()| self.reload());
        self.check(result);
    }

    fn import(&mut self, mut playlist: Playlist) {
        self.busy = Some(t!("Loading channels and guide…", "Zenders en gids ophalen…").into());
        let path = self.db_path.clone();
        self.spawn(move || {
            let is_new = playlist.id == 0;
            let result = Db::open(&path).and_then(|mut db| {
                if is_new && import::is_file(&playlist.source) {
                    playlist.source = import::keep_copy(&playlist.source, &path)?;
                }
                let items = import::import_playlist(&mut db, &mut playlist)?;
                Ok((items, import::import_guide(&mut db, &playlist)))
            });
            Message::Imported { playlist, is_new, result }
        });
    }

    /// Shows what the list knows at once; the rest follows from the server.
    fn load_detail(&mut self, item: Item) -> Detail {
        let result = self.db.resume_position(self.profile, &item.key);
        let resume = self.check(result);
        let busy = item.remote_id.is_some();
        if let (true, Some(playlist)) = (busy, self.playlist.clone()) {
            let item = item.clone();
            self.spawn(move || Message::Details { result: xtream::info(&playlist, &item), key: item.key });
        }
        Detail { item, info: Info::default(), resume, season: 0, part: 0, jump: Cell::new(false), busy, error: None }
    }

    fn rows(&self, wanted: &[(&'static str, Kind, Filter)], search: &str) -> Result<Vec<Row>> {
        let Some(playlist) = &self.playlist else { return Ok(vec![]) };
        let mut rows = vec![];
        for &(title, kind, filter) in wanted {
            let items = self.db.find(&Query { playlist: playlist.id, profile: self.profile, kind, search, group: None, language: None, filter, order: Order::default() }, 0, ROW)?;
            if !items.is_empty() {
                rows.push(Row { title, kind, filter, items });
            }
        }
        Ok(rows)
    }

    /// The episode to continue with: the one watched last, or the one after it when that is finished. Nothing for a new series.
    fn next_up<'a>(&self, info: &'a Info) -> Option<&'a Item> {
        let (i, watched) = info.episodes.iter().enumerate().filter_map(|(i, e)| Some((i, self.watched.get(&e.key)?))).max_by_key(|(_, w)| w.at)?;
        info.episodes.get(if watched.is_finished() { i + 1 } else { i })
    }

    fn point_at_episode(&mut self) {
        let Some(detail) = &self.detail else { return };
        let Some(group) = self.next_up(&detail.info).map(|e| &e.group) else { return };
        let season = seasons(&detail.info).iter().position(|s| s == group).unwrap_or(0);
        let next = self.next_up(&detail.info).map(|e| &e.key);
        let part = detail.info.episodes.iter().filter(|e| e.group == *group).position(|e| Some(&e.key) == next).unwrap_or(0) / PART;
        if let Some(detail) = &mut self.detail {
            (detail.season, detail.part) = (season, part);
            detail.jump.set(true);
        }
    }

    fn set_direct_sound(&mut self, on: bool) {
        self.choose("direct_sound", on.into());
        self.vlc = None;
        if self.player.is_some() {
            self.load_vlc();
        }
        if let (Some(player), Some(vlc)) = (&mut self.player, &self.vlc) {
            player.restart(on, vlc, &self.ctx);
        }
    }

    fn find_recordings(&mut self) {
        let planned = self.db.planned();
        self.planned = self.check(planned);
        let busy: Vec<_> = self.planned.iter().filter(|p| p.state == PlanState::Busy).map(|p| p.dir.as_path()).chain(self.player.as_ref().and_then(PlayerScreen::recording)).collect();
        self.recordings = recording::list(&platform::recordings_dir(), &busy);
        if cfg!(target_os = "android") {
            platform::keep_awake(self.player.is_some() || self.planned.iter().any(|p| p.state == PlanState::Busy));
        }
    }

    fn load_vlc(&mut self) {
        let direct = self.player_settings.direct_sound;
        self.vlc.get_or_insert_with(|| Vlc::load(direct).inspect_err(|error| log::error!("{error:#}")));
    }

    fn act_on(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Save(position, length) => self.save_progress(position, length),
            Outcome::Set(name, value) => self.choose_quietly(name, value),
            Outcome::SetText(name, text) => self.choose_quietly(name, text),
            Outcome::DirectSound(on) => self.set_direct_sound(on),
            Outcome::Next => self.play_next(),
            Outcome::Ended => self.close_player(),
            Outcome::ServerRecord(channel, program) => self.act(Action::ServerRecord(channel, program)),
            Outcome::ServerStop(id) => self.act(Action::ServerStop(id, false)),
            // Everything goes on playing next to the list or in a corner, unless it was paused.
            Outcome::Close if is_wide(&self.ctx) && self.player.as_ref().is_some_and(|p| p.progress().is_some() && !p.is_paused()) => {
                player::leave_fullscreen(&self.ctx);
                self.docked = true;
                self.to_corner = remote::active();
                self.point_at_episode();
                self.find_recordings();
            }
            Outcome::Close => self.close_player(),
            Outcome::Channel(steps) => self.change_channel(steps),
        }
    }

    /// Stores what was chosen in the player; the lists do not depend on it.
    fn choose_quietly(&mut self, name: &str, value: impl rusqlite::ToSql) {
        let version = self.version;
        let result = self.db.set_setting(name, value).and_then(|()| self.reload());
        self.check(result);
        self.version = version;
    }

    /// Through the list or guide that the channel was chosen from.
    fn change_channel(&mut self, steps: i32) {
        let Some(key) = self.player.as_ref().map(|p| p.key().to_owned()) else { return };
        let channels = match self.tab {
            Tab::Guide => &self.guide.channels,
            _ => &self.lists[Kind::Live as usize].items,
        };
        let next = channels.iter().position(|c| c.key == key).and_then(|i| channels.get(i.checked_add_signed(steps as isize)?)).cloned();
        if let Some(channel) = next {
            self.play(channel, None, false);
        }
    }

    fn play_next(&mut self) {
        let Some(player) = &self.player else { return };
        let (length, parent, docked) = (player.progress().map_or(0, |p| p.1), player.parent.clone(), self.docked);
        let next = self.episodes.iter().position(|e| e.key == player.key()).and_then(|i| self.episodes.get(i + 1)).cloned();
        // During the credits it counts as watched.
        self.save_progress(length, length);
        self.learn_intro();
        match next {
            Some(next) => {
                self.play(next, parent, false);
                self.docked = docked;
                self.point_at_episode();
            }
            None => self.close_player(),
        }
    }

    /// Compares what was just seen with earlier episodes, in the background.
    fn learn_intro(&mut self) {
        let Some(player) = &mut self.player else { return };
        let Some(looks) = player.take_looks() else { return };
        let (Some(parent), episode) = (&player.parent, player.item()) else { return };
        // Not in the background: the next episode may open right after this and needs the result.
        if let Err(error) = self.db.learn_intro(&season_key(parent, episode), &episode.key, &looks) {
            log::warn!("{error:#}");
        }
    }

    /// The docked player has a place of its own on this screen.
    fn is_beside(&self) -> bool {
        self.docked && self.detail.is_none() && self.add.is_none() && self.can_dock(self.tab) && self.player.as_ref().is_some_and(|p| p.item().kind == Kind::Live)
    }

    /// Plays on in the corner of every screen without its own place for it.
    fn corner_picture(&mut self, ui: &mut Ui, area: Rect, actions: &mut Vec<Action>) {
        let size = vec2(1.0, 9.0 / 16.0) * (area.width() * 0.3).clamp(260.0, 400.0);
        let screen = Rect::from_min_size(area.max - size - Vec2::splat(20.0), size);
        ui.painter().rect_filled(screen.expand(1.5), 15.0, Color32::from_white_alpha(50));
        self.docked_picture(ui, screen, actions);
        // Above the picture for the remote, which can't choose between two things on top of each other.
        let at = if remote::active() { vec2(20.0, -32.0) } else { Vec2::splat(30.0) };
        let close = Rect::from_center_size(screen.left_top() + at, Vec2::splat(40.0));
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(close).id_salt("close corner"));
        let response = round_button(ui, icons::CLOSE, t!("Stop playing", "Stoppen met afspelen"));
        remote::corner(&response);
        if std::mem::take(&mut self.to_corner) {
            response.request_focus();
        }
        if response.clicked() {
            actions.push(Action::ClosePlayer);
        }
    }

    /// These screens show the picture of a channel next to their own content.
    fn can_dock(&self, tab: Tab) -> bool {
        matches!(tab, Tab::List(Kind::Live) | Tab::Guide) && is_wide(&self.ctx)
    }

    fn docked_picture(&mut self, ui: &mut Ui, screen: Rect, actions: &mut Vec<Action>) {
        let (Some(player), Some(vlc)) = (&mut self.player, &self.vlc) else { return };
        let (outcomes, clicked) = player.preview(ui, screen, vlc);
        if clicked {
            actions.push(Action::Fullscreen);
        }
        for outcome in outcomes {
            self.act_on(outcome);
        }
    }

    fn go_to(&mut self, tab: Tab) {
        if tab == Tab::Manage {
            let direct = self.player_settings.direct_sound;
            self.spawn(move || Message::SoundDevices(Vlc::load(direct).map_or(vec![], Vlc::sound_devices)));
        }
        self.find_recordings();
        if tab == Tab::Recordings {
            self.ask_server(None);
        }
        self.tab = tab;
        self.detail = None;
        self.add = None;
        // Decoded posters take a lot of memory; what is still visible is read again from the network cache.
        self.ctx.forget_all_images();
        self.ctx.include_bytes(LOGO, include_bytes!("../assets/icon.png").as_slice());
    }

    fn play(&mut self, item: Item, parent: Option<Item>, from_start: bool) {
        let result = if from_start { Ok(0) } else { self.db.resume_position(self.profile, &item.key) };
        let start = self.check(result);
        let mut intro = vec![];
        if let Some(parent) = &parent {
            let known = [&self.detail, &self.home.hero].into_iter().flatten().find(|d| d.item.key == parent.key && !d.info.episodes.is_empty());
            if let Some(detail) = known {
                self.episodes = detail.info.episodes.clone();
            }
            let result = self.db.intro(&season_key(parent, &item));
            intro = self.check(result);
        }
        let has_next = self.episodes.iter().position(|e| e.key == item.key).is_some_and(|i| i + 1 < self.episodes.len());
        if let Some((position, length)) = self.player.as_ref().and_then(PlayerScreen::progress) {
            self.save_progress(position, length);
        }
        self.learn_intro();
        self.load_vlc();
        self.docked = false;
        // First, because closing the old player lets the screen sleep again.
        self.end_player();
        let Some(vlc) = &self.vlc else { return };
        self.watching = Some((parent.as_ref().unwrap_or(&item).key.clone(), Instant::now()));
        self.player = Some(PlayerScreen::new(item, parent, start, self.player_settings.clone(), has_next, intro, vlc, &self.ctx));
    }

    fn save_progress(&mut self, position: i64, length: i64) {
        let Some(player) = &self.player else { return };
        if length > 0 {
            self.watched.insert(player.key().to_owned(), Watched { position, length, at: chrono::Utc::now().timestamp_millis() });
        }
        let mut result = self.db.save_progress(self.profile, player.key(), position, length);
        if let Some(parent) = &player.parent {
            // Puts the series itself in "recent"; its episodes are not in the list.
            result = result.and_then(|()| self.db.save_progress(self.profile, &parent.key, 0, 0));
        }
        self.check(result);
        for list in self.lists.iter_mut().filter(|l| l.filter == Filter::Recent) {
            list.loaded = 0;
        }
        self.home.loaded = 0;
    }

    /// What is watched longer counts for more in the order of the favorites. Passing by does not count.
    fn learn_taste(&mut self) {
        let Some((key, since)) = self.watching.take() else { return };
        let minutes = since.elapsed().as_secs_f64() / 60.0;
        if minutes >= 1.0 {
            let result = self.db.watched_for(self.profile, &key, minutes, now());
            self.check(result);
            for list in self.lists.iter_mut().filter(|l| l.filter == Filter::Favorites) {
                list.loaded = 0;
            }
            self.home.loaded = 0;
        }
    }

    fn end_player(&mut self) {
        self.learn_taste();
        if self.player.take().is_some_and(|p| p.recording().is_some()) {
            self.notice = Some((t!("Recording saved", "Opname bewaard").into(), t!("You left the channel, so the recording has stopped. Watch it in Replay.", "Je verliet de zender, dus de opname is gestopt. Bekijk hem bij Kijk terug.").into()));
        }
        self.find_recordings();
    }

    fn close_player(&mut self) {
        if let Some((position, length)) = self.player.as_ref().and_then(PlayerScreen::progress) {
            self.save_progress(position, length);
        }
        self.learn_intro();
        self.end_player();
        self.docked = false;
        self.point_at_episode();
        player::leave_fullscreen(&self.ctx);
        if let Some(key) = self.detail.as_ref().map(|d| d.item.key.clone()) {
            let result = self.db.resume_position(self.profile, &key);
            let resume = self.check(result);
            if let Some(detail) = &mut self.detail {
                detail.resume = resume;
            }
        }
    }

    fn go_back(&mut self) {
        if self.question.take().is_some() || self.notice.take().is_some() {
        } else if self.add.is_some() {
            self.add = None;
        } else if self.detail.is_some() {
            self.detail = None;
        } else if self.docked {
            self.close_player();
        } else if remote::active() && self.tab != Tab::Home {
            self.go_to(Tab::Home);
        } else if cfg!(target_os = "android") {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // ---- Screens ----

    fn navigation(&mut self, ui: &mut Ui, wide: bool, right: f32) {
        if self.detail.is_some() || self.add.is_some() {
            if round_button(ui, icons::BACK, t!("Back", "Terug")).clicked() {
                self.go_back();
            }
            return;
        }
        if wide {
            let (logo, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            picture(ui, logo, Some(LOGO), Some(9.0));
            if ui.available_width() > 900.0 {
                let now = Local::now();
                let day = &weekday(now.date_naive())[..t!(3, 2)];
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{day} {} {}, {}", now.day(), t!(MONTHS, MONTHS_DUTCH)[now.month0() as usize], now.format("%H:%M"))).size(14.0).color(MUTED));
            }
            // In the middle, or left of that on a small tablet to leave room for the buttons on the right.
            let middle = ui.max_rect().center();
            let room = ui.max_rect().right() - right - 152.0;
            let width = (room - ui.cursor().left() - 8.0).min(540.0);
            let pill = Rect::from_center_size(pos2(middle.x.min(room - width / 2.0), middle.y), vec2(width, 46.0));
            ui.painter().add(glass::shape(pill, 23.0, glass_tint(), 1.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(pill.shrink(4.0)).layout(Layout::top_down(Align::Min)), |ui| self.tabs(ui));
        } else {
            let name = TABS.iter().find(|t| t.0 == self.tab && t.0 != Tab::Home).map(|t| t!(t.1, t.2));
            let name = name.unwrap_or(match self.tab {
                Tab::Search => t!("Search", "Zoeken"),
                Tab::Manage => t!("Settings", "Beheer"),
                _ if self.home.scrolled => "",
                _ => update::NAME,
            });
            ui.label(RichText::new(name).size(25.0).family(semibold()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(right);
            let initial = self.profiles.iter().find(|p| p.id == self.profile).and_then(|p| p.name.chars().next()).unwrap_or('?').to_uppercase().to_string();
            let button = egui::Button::new(RichText::new(initial).size(19.0).family(semibold()).color(Color32::WHITE)).fill(BADGE).corner_radius(20.0).min_size(Vec2::splat(40.0));
            let (mut chosen, mut manage) = (None, false);
            let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                ui.set_min_width(180.0);
                for profile in &self.profiles {
                    if ui.add(egui::Button::selectable(profile.id == self.profile, &profile.name).min_size(vec2(180.0, 40.0))).clicked() {
                        chosen = Some(profile.id);
                    }
                }
                ui.separator();
                manage = ui.add(egui::Button::new(t!("Settings", "Beheer")).min_size(vec2(180.0, 40.0))).clicked();
            });
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Profile and settings", "Profiel en beheer")));
            if manage {
                self.go_to(Tab::Manage);
            }
            if let Some(id) = chosen {
                self.choose("profile", id);
            }
            for (tab, glyph, label) in [(Tab::Manage, icons::GEAR, t!("Settings", "Beheer")), (Tab::Search, icons::SEARCH, t!("Search", "Zoeken"))] {
                // A phone has no room for it; it is in the profile menu too.
                if tab == Tab::Manage && !wide {
                    continue;
                }
                let response = round_button(ui, glyph, label);
                if self.tab == tab {
                    ui.painter().circle_stroke(response.rect.center(), 20.0, egui::Stroke::new(1.5, TEXT));
                }
                if response.clicked() {
                    self.go_to(tab);
                }
            }
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = ui.available_width() / TABS.len() as f32;
            for (tab, english, dutch, _) in TABS {
                let label = t!(english, dutch);
                let selected = self.tab == tab;
                let (rect, response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
                if selected {
                    ui.painter().rect_filled(rect, 19.0, TEXT);
                }
                if response.has_focus() && !remote::active() {
                    ui.painter().rect_stroke(rect, 19.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
                }
                let color = if selected { Color32::BLACK } else if response.hovered() { TEXT } else { MUTED };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, FontId::new(if width < 80.0 { 13.0 } else { 15.0 }, semibold()), color);
                if response.clicked() {
                    self.go_to(tab);
                }
            }
        });
    }

    /// The tabs of a phone, within reach of a thumb.
    fn bottom_bar(&mut self, ui: &mut Ui, bar: Rect) {
        // Nothing below it may react to a tap next to a tab.
        ui.interact(bar, ui.scope_id().with("bottom bar"), Sense::click_and_drag());
        let round = BOTTOM_BAR / 2.0;
        ui.painter().add(glass::shape(bar, round, glass_tint(), 1.0));
        let inner = bar.shrink(5.0);
        let width = inner.width() / TABS.len() as f32;
        for (i, (tab, english, dutch, glyph)) in TABS.into_iter().enumerate() {
            let (label, selected) = (t!(english, dutch), self.tab == tab);
            let rect = Rect::from_min_size(inner.min + vec2(i as f32 * width, 0.0), vec2(width, inner.height()));
            let response = ui.interact(rect, ui.scope_id().with(("bottom tab", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            if selected {
                ui.painter().rect_filled(rect, round - 5.0, Color32::from_white_alpha(28));
            }
            focus_ring(ui, &response);
            let color = if selected { ACCENT } else { MUTED };
            ui.painter().text(rect.center_top() + vec2(0.0, 19.0), egui::Align2::CENTER_CENTER, glyph, glyph_font(20.0), color);
            ui.painter().text(rect.center_top() + vec2(0.0, 41.0), egui::Align2::CENTER_CENTER, label, FontId::new(if width < 62.0 { 11.0 } else { 12.5 }, semibold()), if selected { TEXT } else { MUTED });
            if response.clicked() {
                self.go_to(tab);
            }
        }
    }

    fn home_screen(&mut self, ui: &mut Ui, top: f32, bottom: f32, actions: &mut Vec<Action>) {
        if self.home.loaded != self.version {
            self.home.loaded = self.version;
            use Filter::{All, Favorites, Recent};
            let result = self.rows(
                &[
                    (t!("Recently watched movies", "Laatst bekeken films"), Kind::Movie, Recent),
                    (t!("Recently watched shows", "Laatst bekeken series"), Kind::Series, Recent),
                    (t!("Recently watched channels", "Laatst bekeken zenders"), Kind::Live, Recent),
                    (t!("Favorite channels", "Favoriete zenders"), Kind::Live, Favorites),
                    (t!("Favorite movies", "Favoriete films"), Kind::Movie, Favorites),
                    (t!("Favorite shows", "Favoriete series"), Kind::Series, Favorites),
                    (t!("Movies", "Films"), Kind::Movie, All),
                    (t!("Shows", "Series"), Kind::Series, All),
                    (t!("Channels", "Zenders"), Kind::Live, All),
                ],
                "",
            );
            self.home.rows = self.check(result);
            // What you watched last comes first, then a favourite, then the first title with a picture.
            let result = self.playlist.as_ref().map_or(Ok(None), |p| self.db.last_title(p.id, self.profile));
            let last = self.check(result);
            let titles = || self.home.rows.iter().filter(|r| r.kind != Kind::Live).flat_map(|r| &r.items);
            let best = last.or_else(|| titles().find(|i| i.logo.is_some()).or(titles().next()).cloned());
            self.home.hero = match (best, self.home.hero.take()) {
                (Some(item), Some(mut old)) if old.item.key == item.key => {
                    let result = self.db.resume_position(self.profile, &item.key);
                    old.resume = self.check(result);
                    Some(old)
                }
                (Some(item), _) => Some(self.load_detail(item)),
                (None, _) => None,
            };
        }
        let area = ui.max_rect();
        if self.home.rows.is_empty() {
            ui.add_space(top + area.height() * 0.22);
            ui.vertical_centered(|ui| {
                let (logo, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                picture(ui, logo, Some(LOGO), Some(22.0));
                ui.add_space(20.0);
                ui.label(RichText::new(tf!("Welcome to {}", "Welkom bij {}", update::NAME)).size(30.0).family(semibold()));
                let (text, button) = if self.playlist.is_none() { (t!("Add your own playlist to get started.", "Voeg je eigen afspeellijst toe om te beginnen."), true) } else { (t!("This playlist is empty.", "Deze afspeellijst is leeg."), false) };
                ui.label(RichText::new(text).size(17.0).color(MUTED));
                ui.add_space(20.0);
                if button && primary_button(ui, t!("Add playlist", "Afspeellijst toevoegen")).clicked() {
                    actions.push(Action::OpenAddForm);
                }
            });
            return;
        }
        let margin = side_margin(area.width());
        let output = egui::ScrollArea::vertical().id_salt("home").auto_shrink(false).show(ui, |ui| {
            if let Some(hero) = &self.home.hero {
                let height = if area.width() > 700.0 { (area.height() * 0.84).clamp(area.height().min(400.0), 900.0) } else { (area.width() * 1.25).min(area.height() * 0.74) };
                let (rect, _) = ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
                backdrop(ui, rect, hero);
                let text = rect.shrink2(vec2(margin, 20.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(text).layout(Layout::bottom_up(Align::Min)), |ui| {
                    ui.horizontal(|ui| {
                        if hero.item.url.is_empty() {
                            let next = self.next_up(&hero.info);
                            if let Some(episode) = next
                                && play_button(ui, t!("Continue watching", "Verder kijken")).clicked()
                            {
                                actions.push(Action::Play { item: episode.clone(), parent: Some(hero.item.clone()), from_start: false });
                            }
                            let view = t!("View show", "Bekijk serie");
                            if if next.is_some() { soft_button(ui, view) } else { play_button(ui, view) }.clicked() {
                                actions.push(Action::Open(hero.item.clone()));
                            }
                            if let Some(episode) = next {
                                let width = ui.available_width() - 8.0;
                                paragraph(ui, &self.episode_place(episode, &hero.item), 15.0, Color32::from_white_alpha(215), width, 1);
                            }
                            return;
                        }
                        if play_button(ui, if hero.resume > 0 { t!("Continue watching", "Verder kijken") } else { t!("Play", "Afspelen") }).clicked() {
                            actions.push(Action::Play { item: hero.item.clone(), parent: None, from_start: false });
                        }
                        if soft_button(ui, t!("More info", "Meer info")).clicked() {
                            actions.push(Action::Open(hero.item.clone()));
                        }
                    });
                    ui.add_space(8.0);
                    let width = ui.available_width().min(560.0);
                    if let Some(text) = hero.info.description.as_ref().or(hero.item.description.as_ref()) {
                        paragraph(ui, text, 15.0, Color32::from_white_alpha(215), width, 3);
                    }
                    facts(ui, hero);
                    title(ui, &hero.item.name, if area.width() > 700.0 { 44.0 } else { 32.0 }, width.max(ui.available_width() * 0.6));
                });
            } else {
                ui.add_space(top);
            }
            ui.add_space(12.0);
            for (i, row) in self.home.rows.iter().enumerate() {
                self.row(ui, ("home", i), row, margin, "", actions);
            }
            ui.add_space(bottom + 40.0);
            remote::follow_page(ui, under_bar(top));
        });
        swipe::to_page(ui, &output);
        self.home.scrolled = output.state.clamped_offset().y > 24.0;
    }

    /// Only the cards in view load their pictures.
    fn row(&self, ui: &mut Ui, id: (&str, usize), row: &Row, margin: f32, search: &str, actions: &mut Vec<Action>) {
        let mut move_by = 0.0;
        ui.spacing_mut().interact_size.y = 40.0;
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.label(RichText::new(row.title).size(20.0).family(semibold()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(margin);
                if ui.available_width() > 420.0 && !remote::active() {
                    move_by = arrows(ui, row.title);
                }
                if ui.add(egui::Button::new(RichText::new(t!("All", "Alles")).color(ACCENT)).frame(false).min_size(vec2(44.0, 40.0))).clicked() {
                    actions.push(Action::Show(row.kind, row.filter, search.to_owned()));
                }
            });
        });
        let size = if row.kind == Kind::Live { vec2(188.0, 124.0) } else { vec2(162.0, 276.0) };
        egui::ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            if move_by != 0.0 {
                ui.scroll_with_delta(vec2(move_by, 0.0));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(margin - 6.0);
                for item in &row.items {
                    if row.kind == Kind::Live { self.channel_tile(ui, size, item, actions) } else { _ = self.poster(ui, size, item, actions) }
                }
                // At the end there is more: with a remote the button at the top is far away by then.
                if row.items.len() >= ROW {
                    let (rect, response) = clickable(ui, size, t!("All", "Alles"));
                    let card = if row.kind == Kind::Live { rect.shrink(6.0) } else { Rect::from_min_size(rect.min + Vec2::splat(6.0), vec2(size.x - 12.0, (size.x - 12.0) * 1.5)) };
                    panel(ui, card, 12.0, if response.hovered() || response.has_focus() { RAISED } else { SURFACE });
                    ui.painter().text(card.center(), egui::Align2::CENTER_CENTER, t!("All", "Alles"), FontId::new(18.0, semibold()), TEXT);
                    if response.clicked() {
                        actions.push(Action::Show(row.kind, row.filter, search.to_owned()));
                    }
                }
                ui.add_space(margin);
            });
            remote::follow(ui, remote::CARD);
        });
        ui.add_space(14.0);
    }

    fn channel_tile(&self, ui: &mut Ui, size: Vec2, item: &Item, actions: &mut Vec<Action>) {
        let (rect, response) = clickable(ui, size, &item.name);
        let card = rect.shrink(6.0);
        panel(ui, card, 12.0, if response.hovered() { RAISED } else { SURFACE });
        let logo = Rect::from_min_max(card.min + vec2(16.0, 14.0), card.max - vec2(16.0, 40.0));
        if !picture(ui, logo, item.logo.as_deref(), None) {
            ui.painter().text(logo.center(), egui::Align2::CENTER_CENTER, icons::TV, glyph_font(26.0), DIM);
        }
        line(ui, Rect::from_min_max(pos2(card.left() + 12.0, card.bottom() - 30.0), card.max - vec2(12.0, 0.0)), &item.name, 14.0, TEXT);
        if response.clicked() {
            actions.push(Action::Open(item.clone()));
        }
    }

    fn search_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.label(icon(icons::SEARCH).size(24.0).color(MUTED));
            let width = ui.available_width();
            let response = remote::text_field(ui, [width, 52.0], &mut self.search.text, remote::Kind::Text, |text| egui::TextEdit::singleline(text).font(FontId::new(26.0, semibold())).align(egui::Align2::LEFT_CENTER).frame(egui::Frame::NONE).hint_text(t!("Search channels, programmes, movies and shows", "Zoek zenders, programma's, films en series")));
            if self.search.text.is_empty() && self.search.loaded == 0 && !cfg!(target_os = "android") && !remote::active() {
                response.request_focus();
            }
            if response.changed() || self.search.loaded != self.version {
                self.search.all_programs = false;
                actions.push(Action::Search);
            }
        });
        ui.separator();
        // On a television the keyboard stands on the left, with what is found beside it.
        let area = ui.available_rect_before_wrap();
        let keys = area.with_max_x(area.left() + (area.width() * 0.5).clamp(360.0, 460.0));
        let mut results = ui.new_child(egui::UiBuilder::new().max_rect(if remote::keyboard_in(ui.ctx(), keys) { area.with_min_x(keys.right() + 20.0) } else { area }));
        let ui = &mut results;
        if self.search.text.trim().is_empty() {
            return;
        }
        let output = egui::ScrollArea::vertical().id_salt("search").auto_shrink(false).show(ui, |ui| {
            let more = ui.scope(|ui| self.found_programs(ui, actions)).inner;
            self.search.all_programs |= more;
            if self.search.rows.is_empty() && self.search.programs.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(t!("Nothing found. Try another search.", "Niets gevonden. Probeer een andere zoekterm.")).color(MUTED)));
            }
            for (i, row) in self.search.rows.iter().enumerate() {
                self.row(ui, ("search", i), row, 0.0, &self.search.text, actions);
            }
            remote::follow_page(ui, under_bar(0.0));
        });
        swipe::to_page(ui, &output);
    }

    fn load_list(&mut self, index: usize, kind: Kind, more: bool) {
        let list = &mut self.lists[index];
        if !more && list.loaded == self.version {
            return;
        }
        let Some(playlist) = self.playlist.as_ref().map(|p| p.id) else {
            *list = ListState { loaded: self.version, at_end: true, ..Default::default() };
            return;
        };
        let offset = if more { list.items.len() } else { 0 };
        let result = (|| {
            if !more {
                list.languages = self.db.languages(playlist, kind)?;
                if list.language.as_ref().is_some_and(|l| !list.languages.contains(l)) {
                    list.language = None;
                }
                // Of the favorites only the categories that have some.
                list.groups = if list.filter == Filter::Favorites { self.db.favorite_groups(playlist, self.profile, kind)? } else { self.db.groups(playlist, kind, list.language.as_deref())? };
                if list.group.as_ref().is_some_and(|g| !list.groups.contains(g)) {
                    list.group = None;
                }
            }
            let (group, language) = (list.group.as_deref(), list.language.as_deref());
            let query = Query { playlist, profile: self.profile, kind, search: &list.search, group, language, filter: list.filter, order: list.order };
            self.db.find(&query, offset, PAGE)
        })();
        list.loaded = self.version;
        let found = self.check(result);
        let list = &mut self.lists[index];
        list.at_end = found.len() < PAGE;
        list.items.truncate(offset);
        list.items.extend(found);
    }

    fn refresh_on_now(&mut self) {
        if now() - self.on_now_at > 30 {
            self.on_now_at = now();
            let result = self.playlist.as_ref().map_or(Ok(HashMap::new()), |p| self.db.on_now(p.id, now()));
            self.on_now = self.check(result);
        }
    }

    fn now_on(&self, item: &Item) -> Option<&Program> {
        self.on_now.get(&item.tvg_id.as_ref()?.to_ascii_lowercase())
    }

    /// Channels on the left, the picture and its programmes on the right.
    fn live_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let area = ui.max_rect();
        let (left, right) = area.split_left_right_at_x(area.left() + (area.width() * 0.36).clamp(330.0, 460.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(left).id_salt("channels"), |ui| self.list_screen(ui, Kind::Live, actions));
        let right = Rect::from_min_max(right.min + vec2(20.0, 0.0), right.max - vec2(0.0, 16.0));
        let screen = Rect::from_min_size(right.min, vec2(right.width(), (right.width() * 9.0 / 16.0).min(right.height() * 0.62)));
        // A film or recording plays on in the corner.
        let Some(channel) = self.player.as_ref().map(|p| p.item().clone()).filter(|i| i.kind == Kind::Live) else {
            ui.painter().rect_filled(screen, 14.0, SURFACE);
            ui.painter().text(screen.center() - vec2(0.0, 18.0), egui::Align2::CENTER_CENTER, icons::TV, glyph_font(34.0), DIM);
            ui.painter().text(screen.center() + vec2(0.0, 24.0), egui::Align2::CENTER_CENTER, t!("Choose a channel to watch", "Kies een zender om te kijken"), FontId::proportional(16.0), MUTED);
            return;
        };
        self.docked_picture(ui, screen, actions);
        if self.upcoming.0 != channel.key || now() - self.upcoming.1 > 30 {
            let id = channel.tvg_id.as_deref().unwrap_or_default();
            let result = self.db.programs(self.playlist.as_ref().map_or(0, |p| p.id), id, now(), now() + 12 * 3600);
            self.upcoming = (channel.key.clone(), now(), self.check(result));
        }
        let info = Rect::from_min_max(pos2(right.left(), screen.bottom() + 14.0), right.max);
        if info.height() < 60.0 {
            return;
        }
        let (now_rect, next_rect) = info.split_left_right_at_fraction(0.54);
        let block = |ui: &mut Ui, rect: Rect, id: &str, content: &mut dyn FnMut(&mut Ui)| {
            panel(ui, rect, 14.0, SURFACE);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(16.0)).id_salt(id), |ui| {
                egui::ScrollArea::vertical().id_salt((id, &channel.key)).auto_shrink(false).show(ui, |ui| content(ui));
            });
        };
        let (current, later): (Vec<_>, Vec<_>) = self.upcoming.2.iter().partition(|p| p.start <= now());
        block(ui, now_rect, "now", &mut |ui| {
            section(ui, &tf!("Now on {}", "Nu op {}", channel.name));
            let Some(p) = current.first() else {
                ui.label(RichText::new(t!("No program information", "Geen programma-informatie")).size(17.0).color(MUTED));
                return;
            };
            ui.label(RichText::new(&p.title).size(20.0).family(semibold()));
            program_bar(ui, p);
            if !p.description.is_empty() {
                ui.label(RichText::new(&p.description).color(MUTED));
            }
        });
        block(ui, next_rect.with_min_x(next_rect.left() + 14.0), "next", &mut |ui| {
            section(ui, t!("Up next", "Straks"));
            for p in &later {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(time_of(p.start)).family(semibold()));
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(&p.title).truncate());
                });
            }
        });
    }

    fn list_screen(&mut self, ui: &mut Ui, kind: Kind, actions: &mut Vec<Action>) {
        let index = kind as usize;
        self.load_list(index, kind, false);
        let list = &mut self.lists[index];
        let mut changed = false;
        ui.horizontal(|ui| {
            let hint = match kind {
                Kind::Live => t!("Search channels", "Zoek een zender"),
                Kind::Movie => t!("Search movies", "Zoek een film"),
                _ => t!("Search shows", "Zoek een serie"),
            };
            let group_width = (ui.available_width() * 0.4).min(260.0);
            let width = ui.available_width() - group_width - ui.spacing().item_spacing.x;
            changed |= remote::text_field(ui, [width, 40.0], &mut list.search, remote::Kind::Text, |text| text_field(text).hint_text(hint)).changed();
            ui.style_mut().spacing.interact_size.y = 40.0;
            egui::ComboBox::from_id_salt("group")
                .width(ui.available_width())
                .height(400.0)
                .truncate()
                .selected_text(list.group.as_deref().unwrap_or(t!("All categories", "Alle categorieën")))
                .show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut list.group, None, t!("All categories", "Alle categorieën")).changed();
                    for group in &list.groups {
                        changed |= ui.selectable_value(&mut list.group, Some(group.clone()), group).changed();
                    }
                    remote::follow(ui, remote::CARD);
                });
        });
        ui.horizontal(|ui| {
            for (filter, label) in [(Filter::All, t!("All", "Alles")), (Filter::Favorites, t!("Favorites", "Favorieten")), (Filter::Recent, "Recent")] {
                changed |= choice(ui, &mut list.filter, filter, label);
            }
            if list.languages.is_empty() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let width = ui.available_width().min(260.0);
                let text = match &list.language {
                    Some(code) if width < 190.0 => code.clone(),
                    Some(code) => language::label(code),
                    None if width < 190.0 => t!("Language", "Taal").into(),
                    None => t!("All languages", "Alle talen").into(),
                };
                ui.spacing_mut().interact_size.y = 36.0;
                egui::ComboBox::from_id_salt("language").width(width).height(400.0).truncate().selected_text(text).show_ui(ui, |ui| {
                    ui.set_min_width(200.0);
                    changed |= ui.selectable_value(&mut list.language, None, t!("All languages", "Alle talen")).changed();
                    for code in &list.languages {
                        changed |= ui.selectable_value(&mut list.language, Some(code.clone()), language::label(code)).changed();
                    }
                    remote::follow(ui, remote::CARD);
                });
            });
        });
        let list = &mut self.lists[index];
        if list.filter == Filter::Favorites && (changed || !list.items.is_empty()) {
            ui.horizontal_wrapped(|ui| {
                for (order, label) in [(Order::Liked, t!("Watched most", "Meest bekeken")), (Order::Latest, t!("Watched last", "Laatst bekeken")), (Order::Name, t!("A to Z", "A tot Z"))] {
                    changed |= choice(ui, &mut list.order, order, label);
                }
            });
        }
        ui.add_space(4.0);
        let list = &mut self.lists[index];
        let mut scroll = egui::ScrollArea::vertical().id_salt(("list", index)).auto_shrink(false);
        if changed {
            list.loaded = 0;
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        if self.lists[index].items.is_empty() {
            self.empty_list(ui, index, actions);
            return;
        }

        let list = &self.lists[index];
        let width = ui.available_width();
        let gap = if kind == Kind::Live { 8.0 } else { 0.0 };
        let columns = (width / if kind == Kind::Live { 340.0 } else if width < 560.0 { 125.0 } else { 170.0 }).max(1.0).floor();
        let cell = (width - gap * (columns - 1.0)) / columns;
        // A poster is one and a half times as high as it is wide, with two lines of text below it.
        let (columns, height) = (columns as usize, if kind == Kind::Live { 88.0 } else { (cell - 12.0) * 1.5 + 56.0 });
        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
        let mut need_more = false;
        scroll.show_rows(ui, height, list.items.len().div_ceil(columns), |ui, rows| {
            need_more = rows.end * columns + PAGE / 4 > list.items.len() && !list.at_end;
            for row in rows {
                ui.horizontal(|ui| {
                    let cell = vec2(cell, height);
                    for (i, item) in list.items.iter().enumerate().skip(row * columns).take(columns) {
                        let response = if kind == Kind::Live { self.channel_row(ui, cell, item, actions) } else { self.poster(ui, cell, item, actions) };
                        if i == 0 {
                            remote::start_here(&response);
                        }
                    }
                });
            }
            remote::follow(ui, remote::CARD);
        });
        if need_more {
            self.load_list(index, kind, true);
        }
    }

    fn empty_list(&self, ui: &mut Ui, index: usize, actions: &mut Vec<Action>) {
        let list = &self.lists[index];
        let text = if self.playlist.is_none() {
            t!("No playlist yet. Add one to get started.", "Nog geen afspeellijst. Voeg er een toe om te beginnen.")
        } else if !list.search.trim().is_empty() {
            t!("Nothing found. Try another search or category.", "Niets gevonden. Probeer een andere zoekterm of categorie.")
        } else {
            match list.filter {
                Filter::Favorites => t!("No favorites yet. Choose the star on a title.", "Nog geen favorieten. Kies de ster bij een titel."),
                Filter::Recent => t!("You haven't watched anything here yet.", "Je hebt hier nog niets bekeken."),
                Filter::All => t!("This playlist has nothing here.", "Deze afspeellijst heeft hier niets."),
            }
        };
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(RichText::new(text).color(MUTED));
            if self.playlist.is_none() {
                ui.add_space(12.0);
                if primary_button(ui, t!("Add playlist", "Afspeellijst toevoegen")).clicked() {
                    actions.push(Action::OpenAddForm);
                }
            }
        });
    }

    fn channel_row(&self, ui: &mut Ui, size: Vec2, item: &Item, actions: &mut Vec<Action>) -> egui::Response {
        let (rect, response) = clickable(ui, size, &item.name);
        let card = rect.shrink2(vec2(0.0, 4.0));
        panel(ui, card, 12.0, if response.hovered() { RAISED } else { SURFACE });
        if self.is_beside() && self.player.as_ref().is_some_and(|p| p.key() == item.key) {
            ui.painter().rect_stroke(card, 12.0, egui::Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
        }
        focus_ring(ui, &response);
        let logo = Rect::from_min_size(card.min + vec2(12.0, 12.0), Vec2::splat(56.0));
        if !picture(ui, logo, item.logo.as_deref(), None) {
            ui.painter().rect_filled(logo, 10.0, RAISED);
            ui.painter().text(logo.center(), egui::Align2::CENTER_CENTER, icons::TV, glyph_font(20.0), DIM);
        }
        let text = Rect::from_min_max(pos2(logo.right() + 14.0, card.top()), pos2(card.right() - 54.0, card.bottom()));
        if let Some(p) = self.now_on(item) {
            line(ui, text.translate(vec2(0.0, 9.0)), &item.name, 16.0, TEXT);
            line(ui, text.translate(vec2(0.0, 33.0)), &format!("{}  {}", time_of(p.start), p.title), 13.0, MUTED);
            bar(ui, Rect::from_min_size(pos2(text.left(), card.bottom() - 19.0), vec2(text.width(), 4.0)), p.part(now()));
        } else {
            line(ui, text.translate(vec2(0.0, 28.0)), &item.name, 16.0, TEXT);
        }
        self.star(ui, Rect::from_center_size(pos2(card.right() - 30.0, card.center().y), Vec2::splat(44.0)), &item.key, actions);
        if response.clicked() {
            actions.push(Action::Open(item.clone()));
        }
        response
    }

    fn poster(&self, ui: &mut Ui, size: Vec2, item: &Item, actions: &mut Vec<Action>) -> egui::Response {
        let (rect, response) = clickable(ui, size, &item.name);
        let image = Rect::from_min_max(rect.min + Vec2::splat(6.0), pos2(rect.right() - 6.0, rect.bottom() - 50.0));
        // Grows a little under the pointer.
        let image = image.expand(4.0 * ui.ctx().animate_bool(response.id, response.hovered()));
        ui.painter().rect_filled(image, 12.0, SURFACE);
        if !picture(ui, image, item.logo.as_deref(), Some(12.0)) {
            ui.painter().text(image.center(), egui::Align2::CENTER_CENTER, icons::FILM, glyph_font(28.0), RAISED);
        }
        if let Some(watched) = self.watched.get(&item.key) {
            watched_bar(ui, image, *watched);
        }
        if response.hovered() || (response.has_focus() && !remote::active()) {
            ui.painter().rect_stroke(image, 12.0, egui::Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
        }
        let text = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 42.0), pos2(rect.right() - 8.0, rect.bottom()));
        let galley = ui.painter().layout_job(text_job(&item.name, FontId::proportional(14.0), TEXT, text.width(), 2));
        ui.painter().galley(text.min, galley, TEXT);
        if response.hovered() || self.favorites.contains(&item.key) {
            let star = Rect::from_min_size(pos2(image.right() - 46.0, image.top() + 2.0), Vec2::splat(44.0));
            ui.painter().circle_filled(star.center(), 18.0, Color32::from_black_alpha(150));
            self.star(ui, star, &item.key, actions);
        }
        if response.clicked() {
            actions.push(Action::Open(item.clone()));
        }
        response
    }

    fn star(&self, ui: &mut Ui, rect: Rect, key: &str, actions: &mut Vec<Action>) {
        let on = self.favorites.contains(key);
        let (color, label) = if on { (GOLD, t!("Remove from favorites", "Verwijderen uit favorieten")) } else { (DIM, t!("Add to favorites", "Toevoegen aan favorieten")) };
        // Lies on its card, so it must not move the next one.
        let mut star = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(key));
        if icon_button_colored(&mut star, icons::STAR, label, color).clicked() {
            actions.push(Action::Favorite(key.to_owned()));
        }
    }

    /// Gives the season and the part of it that the viewer chose.
    fn detail_screen(&self, ui: &mut Ui, detail: &Detail, bottom: f32, actions: &mut Vec<Action>) -> Option<(usize, usize)> {
        let (item, area) = (&detail.item, ui.max_rect());
        let (wide, margin) = (area.width() > 700.0, side_margin(area.width()));
        let mut chosen = None;
        let next = self.next_up(&detail.info);
        // On a large screen the picture stays put behind the whole page and darkens while you scroll.
        if wide {
            backdrop(ui, area, detail);
        }
        let shade = ui.painter().add(egui::Shape::Noop);
        let scrolled = egui::ScrollArea::vertical().id_salt(&item.key).auto_shrink(false).show(ui, |ui| {
            let height = if wide { (area.height() * if item.url.is_empty() { 0.54 } else { 0.66 }).clamp(area.height().min(360.0), 620.0) } else { (area.width() * 1.05).min(area.height() * 0.6) };
            let (rect, _) = ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
            if !wide {
                backdrop(ui, rect, detail);
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(margin, 12.0))).layout(Layout::bottom_up(Align::Min)), |ui| {
                facts(ui, detail);
                title(ui, &item.name, if wide { 48.0 } else { 32.0 }, ui.available_width() * if wide { 0.6 } else { 1.0 });
            });
            ui.add_space(6.0);
            let inner = egui::Margin::symmetric(margin as i8, 0);
            egui::Frame::new().inner_margin(inner).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let play = |item: &Item, parent, from_start| Action::Play { item: item.clone(), parent, from_start };
                    if !item.url.is_empty() {
                        let label = if detail.resume > 0 { tf!("Resume from {}", "Verder vanaf {}", clock(detail.resume)) } else { t!("Play", "Afspelen").into() };
                        if play_button(ui, &label).clicked() {
                            actions.push(play(item, None, false));
                        }
                        if detail.resume > 0 && soft_button(ui, t!("From the beginning", "Vanaf het begin")).clicked() {
                            actions.push(play(item, None, true));
                        }
                    } else if let Some(episode) = next.or(detail.info.episodes.first()) {
                        let position = self.watched.get(&episode.key).filter(|w| !w.is_finished()).map_or(0, |w| w.position);
                        let label = match next {
                            Some(_) if position > 0 => tf!("Resume from {}", "Verder vanaf {}", clock(position)),
                            Some(_) => t!("Next episode", "Volgende aflevering").into(),
                            None => t!("First episode", "Eerste aflevering").into(),
                        };
                        if play_button(ui, &label).clicked() {
                            actions.push(play(episode, Some(item.clone()), false));
                        }
                    }
                    let (_, rect) = ui.allocate_space(Vec2::splat(46.0));
                    ui.painter().add(glass::shape(rect.shrink(1.0), 22.0, glass_tint(), 1.0));
                    self.star(ui, rect.shrink(1.0), &item.key, actions);
                });
                if let Some(episode) = next {
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.episode_place(episode, item)).size(16.0).family(semibold()));
                }
                ui.add_space(10.0);
                if let Some(text) = detail.info.description.as_ref().or(item.description.as_ref()) {
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width().min(area.width() - 2.0 * margin).min(720.0));
                        ui.label(RichText::new(text).size(16.0).color(Color32::from_white_alpha(215)));
                    });
                }
                if detail.busy {
                    ui.spinner();
                }
                if let Some(error) = &detail.error {
                    ui.colored_label(ERROR, error);
                }
                ui.add_space(14.0);
            });
            let seasons = seasons(&detail.info);
            if seasons.is_empty() {
                return;
            }
            // The mouse wheel moves the seasons sideways; at their end it scrolls the page again.
            ui.style_mut().always_scroll_the_only_direction = true;
            ui.spacing_mut().interact_size.y = 44.0;
            let season = detail.season.min(seasons.len() - 1);
            let mut row = egui::ScrollArea::horizontal().id_salt("seasons").auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            if detail.jump.take() {
                // About as wide as "Season 12".
                row = row.horizontal_scroll_offset((season as f32 * 112.0 - area.width() * 0.3).max(0.0));
            }
            row.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(margin);
                    for (i, name) in seasons.iter().enumerate() {
                        let mut current = detail.season;
                        if choice(ui, &mut current, i, name) {
                            chosen = Some((i, 0));
                        }
                    }
                });
                remote::follow(ui, remote::CARD);
            });
            ui.style_mut().always_scroll_the_only_direction = false;
            let episodes: Vec<&Item> = detail.info.episodes.iter().filter(|e| e.group == seasons[season]).collect();
            let parts = parts(episodes.len());
            let shown = parts[detail.part.min(parts.len() - 1)].clone();
            egui::Frame::new().inner_margin(inner).show(ui, |ui| {
                if parts.len() > 1 {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, part) in parts.iter().enumerate() {
                            let mut current = detail.part;
                            if choice(ui, &mut current, i, &format!("{} - {}", part.start + 1, part.end)) {
                                chosen = Some((season, i));
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                // In rows and columns: a season can have hundreds.
                let width = ui.available_width();
                let columns = episode_columns(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for row in episodes[shown].chunks(columns) {
                    ui.horizontal_top(|ui| {
                        for episode in row {
                            let title = if self.full_names { episode.name.clone() } else { episode_title(&episode.name, &item.name) };
                            if episode_card(ui, width / columns as f32, episode, &title, self.watched.get(&episode.key)).clicked() {
                                actions.push(Action::Play { item: (*episode).clone(), parent: Some(item.clone()), from_start: false });
                            }
                        }
                    });
                }
            });
            ui.add_space(bottom + 30.0);
            remote::follow_page(ui, under_bar(80.0));
        });
        swipe::to_page(ui, &scrolled);
        self.detail_scrolled.set(scrolled.state.clamped_offset().y > 24.0);
        if wide {
            let alpha = (scrolled.state.clamped_offset().y * 0.8).min(190.0) as u8;
            ui.painter().set(shade, egui::epaint::RectShape::filled(area, 0.0, Color32::from_black_alpha(alpha)));
        }
        chosen
    }

    /// "Season 2, 5. Title".
    fn episode_place(&self, episode: &Item, series: &Item) -> String {
        if self.full_names { episode.name.clone() } else { format!("{}, {}", episode.group, episode_title(&episode.name, &series.name)) }
    }

    /// A timeline: channels on the left, the day from left to right.
    fn guide_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        const HOUR: f32 = 260.0;
        const HEIGHT: f32 = 66.0;
        const HEADER: f32 = 32.0;
        if self.guide.loaded != self.version {
            let result = self.playlist.as_ref().map_or(Ok(vec![]), |p| self.db.with_guide(p.id));
            self.guide = GuideState { channels: self.check(result), day: self.guide.day, loaded: self.version, ..Default::default() };
            if let Some((channel, program)) = self.guide.channels.iter().find_map(|c| Some((c.clone(), self.now_on(c)?.clone()))) {
                self.guide.selected = Some((channel, program));
            }
        }
        if self.guide.channels.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                ui.label(RichText::new(t!("No program guide. Add a playlist that has one, or refresh yours in Settings.", "Geen programmagids. Voeg een afspeellijst met een gids toe, of vernieuw de lijst bij Beheer.")).color(MUTED));
            });
            return;
        }
        let wide = ui.available_width() > 700.0;
        let day = Local::now().date_naive() + chrono::Duration::days(self.guide.day);
        let new_day = self.guide.shown != Some(day);
        if new_day {
            self.guide.programs.clear();
            self.guide.shown = Some(day);
        }

        let chosen = std::mem::take(&mut self.guide.chosen);
        if let Some((channel, p)) = &self.guide.selected.clone() {
            let docked = self.is_beside();
            let height = if docked { 190.0 } else if wide { 150.0 } else { 136.0 };
            let (mut rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            if docked {
                let screen = Rect::from_min_size(rect.min, vec2(height * 16.0 / 9.0, height));
                self.docked_picture(ui, screen, actions);
                rect.min.x = screen.right() + 12.0;
            }
            panel(ui, rect, 14.0, SURFACE);
            let mut text = rect.shrink(16.0);
            if wide {
                let logo = Rect::from_min_size(text.min, vec2(150.0, text.height()));
                if picture(ui, logo, channel.logo.as_deref(), None) {
                    text.min.x = logo.right() + 20.0;
                }
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(text.with_max_x(text.right() - 158.0)), |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.add(egui::Label::new(RichText::new(&channel.name).size(14.0).color(ACCENT)).truncate());
                ui.add(egui::Label::new(RichText::new(&p.title).size(20.0).family(semibold())).truncate());
                program_bar(ui, p);
                let width = ui.available_width();
                paragraph(ui, &p.description, 14.0, MUTED, width, if docked { 4 } else if wide { 2 } else { 1 });
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Max)), |ui| {
                let watch = play_button(ui, t!("Watch live", "Kijk live"));
                if watch.clicked() {
                    actions.push(Action::Open(channel.clone()));
                }
                ui.add_space(8.0 - ui.spacing().item_spacing.y);
                let record = self.record_button(ui, channel, p, actions);
                if chosen {
                    record.filter(|_| p.start > now()).unwrap_or(watch).request_focus();
                }
            });
            ui.advance_cursor_after_rect(rect);
            ui.add_space(6.0);
        }

        let (guide, planned) = (&mut self.guide, &self.planned);
        ui.horizontal(|ui| {
            for (offset, label) in [(-1, t!("Yesterday", "Gisteren").into()), (0, t!("Today", "Vandaag").into()), (1, t!("Tomorrow", "Morgen").into())].into_iter().chain((2..=3).map(|n| {
                let day = Local::now().date_naive() + chrono::Duration::days(n);
                (n, format!("{} {}", weekday(day), day.day()))
            })) {
                if wide || offset < 2 {
                    choice(ui, &mut guide.day, offset, &label);
                }
            }
        });

        let side = if wide { 200.0 } else { 104.0 };
        let (from, to) = (midnight(day), midnight(day + Days::new(1)));
        let x_of = |t: i64| side + (t.clamp(from, to) - from) as f32 / 3600.0 * HOUR;
        let size = vec2(x_of(to), HEADER + guide.channels.len() as f32 * HEIGHT);
        let mut scroll = egui::ScrollArea::both().id_salt("guide").auto_shrink(false);
        if new_day {
            let start = if guide.day == 0 { now() - 1800 } else { from + 18 * 3600 };
            scroll = scroll.scroll_offset(vec2(x_of(start) - side, 0.0));
        }
        let (db, playlist) = (&self.db, self.playlist.as_ref().map_or(0, |p| p.id));
        let mut failed = None;
        scroll.show_viewport(ui, |ui, view| {
            ui.set_min_size(size);
            let origin = ui.min_rect().min;
            let clip = ui.clip_rect();
            let first = ((view.top() / HEIGHT) as usize).min(guide.channels.len());
            let last = (((view.bottom() - HEADER) / HEIGHT).ceil().max(0.0) as usize).min(guide.channels.len());
            let grid = clip.with_min_x(clip.left() + side).with_min_y(clip.top() + HEADER);
            ui.scope(|ui| {
                ui.set_clip_rect(grid);
                for (i, channel) in guide.channels.iter().enumerate().take(last).skip(first) {
                    let id = channel.tvg_id.clone().unwrap_or_default();
                    let programs = guide.programs.entry(id.clone()).or_insert_with(|| {
                        db.programs(playlist, &id, from, to).unwrap_or_else(|error| {
                            failed = Some(error);
                            vec![]
                        })
                    });
                    let top = origin.y + HEADER + i as f32 * HEIGHT;
                    for p in programs.iter() {
                        let rect = Rect::from_min_max(pos2(origin.x + x_of(p.start), top), pos2(origin.x + x_of(p.end), top + HEIGHT)).shrink(2.0);
                        if !rect.intersects(grid) || rect.width() < 2.0 {
                            continue;
                        }
                        let response = ui.interact(rect, ui.scope_id().with((i, p.start)), Sense::click());
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}, {}", time_of(p.start), p.title, channel.name)));
                        let is_now = p.start <= now() && now() < p.end;
                        if is_now && i == first {
                            remote::start_here(&response);
                        }
                        panel(ui, rect, 8.0, if response.hovered() { RAISED } else { SURFACE });
                        if is_now {
                            let done = rect.with_max_x(rect.left() + rect.width() * p.part(now()));
                            ui.painter().rect_filled(done, 8.0, ACCENT.gamma_multiply(0.36));
                        }
                        let selected = guide.selected.as_ref().is_some_and(|(c, s)| c.key == channel.key && s.start == p.start);
                        if selected || response.has_focus() {
                            ui.painter().rect_stroke(rect, 8.0, egui::Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
                        }
                        // The title stays readable when its start is out of view.
                        let text = Rect::from_min_max(pos2(rect.left().max(grid.left()) + 10.0, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
                        if text.width() > 24.0 {
                            line(ui, text.translate(vec2(0.0, 9.0)), &time_of(p.start), 12.0, if is_now { TEXT } else { DIM });
                            if plan_for(planned, channel, p).is_some() {
                                ui.painter().circle_filled(text.left_top() + vec2(46.0, 17.0), 4.0, ACCENT);
                            }
                            line(ui, text.translate(vec2(0.0, 28.0)), &p.title, 15.0, TEXT);
                        }
                        if response.clicked() {
                            guide.selected = Some((channel.clone(), p.clone()));
                            // With a remote it is a long way to the buttons for it.
                            guide.chosen = remote::active();
                        }
                    }
                }
                // Beside the channels and below the hours; a long programme only needs its beginning.
                remote::follow_to(ui, egui::epaint::MarginF32 { left: side + 70.0, right: 70.0, top: HEADER + 24.0, bottom: 24.0 }, 240.0);
                if guide.day == 0 {
                    let x = origin.x + x_of(now());
                    ui.painter().vline(x, grid.y_range(), egui::Stroke::new(2.0, ACCENT));
                }
            });
            let today = [t!("Yesterday", "Gisteren"), t!("Today", "Vandaag"), t!("Tomorrow", "Morgen")].get((guide.day + 1) as usize).copied().unwrap_or(weekday(day));
            ui.painter().text(pos2(clip.left() + 12.0, clip.top() + HEADER / 2.0), egui::Align2::LEFT_CENTER, today, FontId::new(13.0, semibold()), ACCENT);
            // Hours and channels stay in place while the rest scrolls.
            let hours = ui.painter().with_clip_rect(clip.with_min_x(clip.left() + side).with_max_y(clip.top() + HEADER));
            for half in 0..=(to - from) / 1800 {
                let t = from + half * 1800;
                let color = if half % 2 == 0 { TEXT } else { DIM };
                hours.text(pos2(origin.x + x_of(t) + 4.0, clip.top() + HEADER / 2.0), egui::Align2::LEFT_CENTER, time_of(t), FontId::proportional(13.0), color);
            }
            ui.scope(|ui| {
                ui.set_clip_rect(clip.with_min_y(clip.top() + HEADER).with_max_x(clip.left() + side));
                for (i, channel) in guide.channels.iter().enumerate().take(last).skip(first) {
                    let rect = Rect::from_min_size(pos2(clip.left(), origin.y + HEADER + i as f32 * HEIGHT), vec2(side, HEIGHT)).shrink(2.0);
                    let response = ui.interact(rect, ui.scope_id().with(("channel", i)), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tf!("Watch {}", "Kijk {}", channel.name)));
                    ui.painter().rect_filled(rect, 8.0, if response.hovered() { RAISED } else { SURFACE });
                    focus_ring(ui, &response);
                    let logo = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(52.0, rect.height() - 16.0));
                    let has_logo = picture(ui, logo, channel.logo.as_deref(), None);
                    if wide || !has_logo {
                        let left = if has_logo { logo.right() + 10.0 } else { rect.left() + 12.0 };
                        line(ui, Rect::from_min_max(pos2(left, rect.center().y - 10.0), rect.max - vec2(8.0, 0.0)), &channel.name, 14.0, TEXT);
                    }
                    if response.clicked() {
                        actions.push(Action::Open(channel.clone()));
                    }
                }
            });
        });
        if let Some(error) = failed {
            self.check::<()>(Err(error));
        }
    }

    /// Plans or cancels a recording; nothing for what is over.
    fn record_button(&self, ui: &mut Ui, channel: &Item, p: &Program, actions: &mut Vec<Action>) -> Option<egui::Response> {
        if p.end <= now() {
            return None;
        }
        let (label, action) = match plan_for(&self.planned, channel, p) {
            Some(plan) if plan.state == PlanState::Busy => (t!("Stop recording", "Stop opname"), Action::CancelPlan(plan.id)),
            Some(plan) => (t!("Don't record", "Niet opnemen"), Action::CancelPlan(plan.id)),
            None => match self.on_server.iter().flatten().find(|r| r.covers(channel, p.start, p.end)) {
                // Somebody else's: it will be there to watch.
                Some(r) if !r.mine => {
                    return Some(ui.add_enabled_ui(false, |ui| soft_button(ui, t!("Will be recorded", "Wordt opgenomen"))).inner);
                }
                Some(r) => (if r.state == server::State::Busy { t!("Stop recording", "Stop opname") } else { t!("Don't record", "Niet opnemen") }, Action::ServerStop(r.id.clone(), false)),
                None if self.records_on_server() && channel.remote_id.is_some() => (t!("Record", "Opnemen"), Action::ServerRecord(channel.clone(), Some(p.clone()))),
                None => (t!("Record", "Opnemen"), Action::Plan(channel.clone(), p.clone())),
            },
        };
        let response = soft_button(ui, label);
        if response.clicked() {
            actions.push(action);
        }
        Some(response)
    }

    /// Programmes on TV now and later.
    fn found_programs(&self, ui: &mut Ui, actions: &mut Vec<Action>) -> bool {
        const FEW: usize = 4;
        let found = &self.search.programs;
        if found.is_empty() {
            return false;
        }
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.heading(t!("On TV", "Op tv"));
        for (channel, p) in found.iter().take(if self.search.all_programs { usize::MAX } else { FEW }) {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
            panel(ui, rect, 12.0, SURFACE);
            let text = Rect::from_min_max(rect.min + vec2(16.0, 11.0), rect.max - vec2(168.0, 0.0));
            line(ui, text, &p.title, 16.0, TEXT);
            line(ui, text.translate(vec2(0.0, 23.0)), &format!("{}, {}", moment(p.start), channel.name), 13.0, MUTED);
            let button = Rect::from_min_max(pos2(rect.right() - 160.0, rect.top() + 10.0), rect.max - vec2(12.0, 10.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(button).id_salt((&channel.key, p.start)).layout(Layout::right_to_left(Align::Center)), |ui| self.record_button(ui, channel, p, actions));
        }
        let more = !self.search.all_programs && found.len() > FEW && soft_button(ui, &tf!("Show all {}", "Toon alle {}", found.len())).clicked();
        ui.add_space(16.0);
        more
    }

    fn recordings_screen(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().id_salt("recordings").auto_shrink(false).show(ui, |ui| {
            self.server_recordings(ui, actions);
            if !self.planned.is_empty() {
                ui.heading(t!("Planned", "Gepland"));
            }
            for p in &self.planned {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
                panel(ui, rect, 12.0, SURFACE);
                let busy = p.state == PlanState::Busy;
                if busy {
                    ui.painter().circle_filled(rect.left_center() + vec2(32.0, 0.0), 8.0, ACCENT);
                } else {
                    ui.painter().text(rect.left_center() + vec2(32.0, 0.0), egui::Align2::CENTER_CENTER, icons::CALENDAR, glyph_font(18.0), MUTED);
                }
                let text = Rect::from_min_max(pos2(rect.left() + 64.0, rect.top() + 12.0), pos2(rect.right() - 60.0, rect.bottom()));
                line(ui, text, &p.title, 16.0, TEXT);
                let (info, color) = match p.state {
                    PlanState::Busy => (tf!("Recording now, until {}. {}", "Wordt nu opgenomen, tot {}. {}", time_of(p.end), p.channel), TEXT),
                    PlanState::Waiting => (format!("{} - {}, {}", moment(p.start), time_of(p.end), p.channel), MUTED),
                    PlanState::Missed => (tf!("Not recorded: PulseTv was closed or {} gave no picture", "Niet opgenomen: PulseTv was dicht of {} gaf geen beeld", p.channel), ERROR),
                };
                line(ui, text.translate(vec2(0.0, 23.0)), &info, 13.0, color);
                let cancel = Rect::from_center_size(rect.right_center() - vec2(30.0, 0.0), Vec2::splat(44.0));
                let mut cancel = ui.new_child(egui::UiBuilder::new().max_rect(cancel).id_salt(("plan", p.id)).layout(Layout::top_down(Align::Center)));
                if icon_button(&mut cancel, icons::CLOSE, if busy { t!("Stop recording", "Opname stoppen") } else { t!("Remove from the list", "Van de lijst halen") }).clicked() {
                    actions.push(Action::CancelPlan(p.id));
                }
            }
            if !self.planned.is_empty() {
                ui.add_space(16.0);
            }
            if self.on_server.is_none() {
                ui.heading(t!("Recordings", "Opnames"));
            } else if !self.recordings.is_empty() {
                ui.heading(t!("On this device", "Op dit apparaat"));
            }
            if self.recordings.is_empty() && self.on_server.is_none() {
                ui.label(RichText::new(t!("No recordings yet. Press the red button while you watch a channel, or choose Record for a programme in Guide or Search.", "Nog geen opnames. Druk op de rode knop terwijl je een zender kijkt, of kies Opnemen bij een programma in Gids of Zoeken.")).color(MUTED));
            }
            for recording in &self.recordings {
                let item = &recording.item;
                let (rect, response) = clickable(ui, vec2(ui.available_width(), 72.0), &item.name);
                panel(ui, rect, 12.0, if response.hovered() { RAISED } else { SURFACE });
                focus_ring(ui, &response);
                ui.painter().text(rect.left_center() + vec2(32.0, 0.0), egui::Align2::CENTER_CENTER, icons::PLAY, glyph_font(18.0), TEXT);
                let text = Rect::from_min_max(pos2(rect.left() + 64.0, rect.top() + 12.0), pos2(rect.right() - 60.0, rect.bottom()));
                line(ui, text, &item.name, 16.0, TEXT);
                // Without the seconds.
                let at = item.group.rsplit_once('.').map_or(item.group.as_str(), |a| a.0).replace('.', ":");
                line(ui, text.translate(vec2(0.0, 23.0)), &format!("{at}, {} MB", recording.size.div_ceil(1_000_000)), 13.0, MUTED);
                if let Some(watched) = self.watched.get(&item.key) {
                    bar(ui, Rect::from_min_max(pos2(text.left(), rect.bottom() - 10.0), pos2(text.right(), rect.bottom() - 6.0)), watched.part());
                }
                let delete = Rect::from_center_size(rect.right_center() - vec2(30.0, 0.0), Vec2::splat(44.0));
                let mut delete = ui.new_child(egui::UiBuilder::new().max_rect(delete).id_salt(&item.key).layout(Layout::top_down(Align::Center)));
                if icon_button(&mut delete, icons::TRASH, t!("Delete recording", "Opname verwijderen")).clicked() {
                    actions.push(Action::Ask(Question::DeleteRecording(item.name.clone(), recording.dir.clone())));
                } else if response.clicked() {
                    actions.push(Action::Play { item: item.clone(), parent: None, from_start: false });
                }
            }
            ui.add_space(8.0);
            if self.on_server.is_none() || !self.recordings.is_empty() {
                ui.label(RichText::new(tf!("Saved in {}", "Bewaard in {}", platform::recordings_dir().display())).size(13.0).color(DIM));
            }
            remote::follow_page(ui, under_bar(0.0));
        });
    }

    /// What the server recorded, and what it will.
    fn server_recordings(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(found) = &self.on_server else { return };
        ui.heading(t!("On the server", "Op de server"));
        let here = self.record_here;
        let mut on = !here;
        if ui.checkbox(&mut on, t!("Record on the server; PulseTv may be closed", "Op de server opnemen; PulseTv mag dan dicht")).changed() {
            actions.push(Action::Switch("record_here", !on));
        }
        ui.add_space(4.0);
        if found.is_empty() {
            ui.label(RichText::new(t!("No recordings yet. Press the red button while you watch a channel, or choose Record for a programme in Guide or Search.", "Nog geen opnames. Druk op de rode knop terwijl je een zender kijkt, of kies Opnemen bij een programma in Gids of Zoeken.")).color(MUTED));
        }
        for r in found {
            let (rect, response) = if r.film.is_some() { clickable(ui, vec2(ui.available_width(), 72.0), &r.title) } else { ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover()) };
            panel(ui, rect, 12.0, if r.film.is_some() && response.hovered() { RAISED } else { SURFACE });
            let mark = rect.left_center() + vec2(32.0, 0.0);
            match r.state {
                server::State::Busy => {
                    ui.painter().circle_filled(mark, 8.0, ACCENT);
                }
                state => {
                    let (glyph, color) = if state == server::State::Ready { (icons::PLAY, TEXT) } else { (icons::CALENDAR, MUTED) };
                    ui.painter().text(mark, egui::Align2::CENTER_CENTER, glyph, glyph_font(18.0), color);
                }
            }
            let text = Rect::from_min_max(pos2(rect.left() + 64.0, rect.top() + 12.0), pos2(rect.right() - 60.0, rect.bottom()));
            line(ui, text, &r.title, 16.0, TEXT);
            let (info, color) = match r.state {
                server::State::Planned => (format!("{} - {}, {}", moment(r.start), time_of(r.end), r.channel), MUTED),
                server::State::Busy => (tf!("Recording now, until {}. {}", "Wordt nu opgenomen, tot {}. {}", time_of(r.end), r.channel), TEXT),
                server::State::Finishing => (t!("Almost ready to watch", "Bijna klaar om te kijken").into(), MUTED),
                server::State::Ready => (format!("{}, {}, {} MB", moment(r.start), r.channel, r.size.div_ceil(1_000_000)), MUTED),
                server::State::Failed => (tf!("Not recorded: {}", "Niet opgenomen: {}", r.error.as_deref().unwrap_or("?")), ERROR),
            };
            line(ui, text.translate(vec2(0.0, 23.0)), &info, 13.0, color);
            if let Some(film) = &r.film {
                focus_ring(ui, &response);
                if let Some(watched) = self.watched.get(&film.key) {
                    bar(ui, Rect::from_min_max(pos2(text.left(), rect.bottom() - 10.0), pos2(text.right(), rect.bottom() - 6.0)), watched.part());
                }
            }
            let mut pressed = false;
            if r.mine && r.state != server::State::Finishing {
                let button = Rect::from_center_size(rect.right_center() - vec2(30.0, 0.0), Vec2::splat(44.0));
                let mut button = ui.new_child(egui::UiBuilder::new().max_rect(button).id_salt(("server", &r.id)).layout(Layout::top_down(Align::Center)));
                let (glyph, label, action) = match r.state {
                    server::State::Busy => (icons::CLOSE, t!("Stop recording", "Opname stoppen"), Action::ServerStop(r.id.clone(), false)),
                    server::State::Planned => (icons::CLOSE, t!("Remove from the list", "Van de lijst halen"), Action::ServerStop(r.id.clone(), false)),
                    _ => (icons::TRASH, t!("Delete recording", "Opname verwijderen"), Action::Ask(Question::DeleteServerRecording(r.title.clone(), r.id.clone()))),
                };
                if icon_button(&mut button, glyph, label).clicked() {
                    actions.push(action);
                    pressed = true;
                }
            }
            if let Some(film) = r.film.as_ref().filter(|_| !pressed && response.clicked()) {
                actions.push(Action::Play { item: film.clone(), parent: None, from_start: false });
            }
        }
        ui.add_space(16.0);
    }

    fn manage_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(720.0));
            ui.heading(t!("Playlists", "Afspeellijsten"));
            for p in &self.playlists {
                let active = self.playlist.as_ref().is_some_and(|a| a.id == p.id);
                let kind = if p.is_xtream { "Xtream Codes" } else { "M3U" };
                let date = Local.timestamp_opt(p.refreshed, 0).single().map_or(String::new(), |t| t.format("%d-%m-%Y %H:%M").to_string());
                let chosen = manage_row(ui, &p.name, &tf!("{}, refreshed {}", "{}, vernieuwd op {}", kind, date), active, |ui| {
                    if icon_button(ui, icons::TRASH, t!("Delete playlist", "Afspeellijst verwijderen")).clicked() {
                        actions.push(Action::Ask(Question::DeletePlaylist(p.clone())));
                    }
                    if icon_button(ui, icons::REFRESH, t!("Refresh playlist", "Afspeellijst vernieuwen")).clicked() && self.busy.is_none() {
                        actions.push(Action::Import(p.clone()));
                    }
                }, Action::UsePlaylist(p.id));
                actions.extend(chosen);
            }
            if let Some(text) = &self.busy {
                busy_line(ui, text);
            }
            ui.add_space(4.0);
            if primary_button(ui, t!("Add playlist", "Afspeellijst toevoegen")).clicked() {
                actions.push(Action::OpenAddForm);
            }

            ui.add_space(28.0);
            ui.heading(t!("Profiles", "Profielen"));
            ui.label(RichText::new(t!("Each profile has its own favorites and watch progress.", "Elk profiel heeft eigen favorieten en kijkvoortgang.")).color(MUTED));
            for p in &self.profiles {
                let chosen = manage_row(ui, &p.name, "", p.id == self.profile, |ui| {
                    if icon_button(ui, icons::TRASH, t!("Delete profile", "Profiel verwijderen")).clicked() {
                        actions.push(Action::Ask(Question::DeleteProfile(p.clone())));
                    }
                }, Action::UseProfile(p.id));
                actions.extend(chosen);
            }
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 160.0).min(320.0);
                remote::name_field(ui.ctx(), t!("Name of new profile", "Naam van nieuw profiel"));
                let field = remote::text_field(ui, [width, 40.0], &mut self.new_profile, remote::Kind::Text, |text| text_field(text).hint_text(t!("Name of new profile", "Naam van nieuw profiel")));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let add = ui.add(egui::Button::new(t!("Add profile", "Profiel toevoegen")).min_size(vec2(0.0, 40.0))).clicked();
                if (enter || add) && !self.new_profile.trim().is_empty() {
                    actions.push(Action::AddProfile(std::mem::take(&mut self.new_profile).trim().to_owned()));
                }
            });
            ui.add_space(28.0);
            ui.heading(t!("Language", "Taal"));
            ui.horizontal(|ui| {
                let mut dutch = text::is_dutch();
                for (value, label) in [(false, "English"), (true, "Nederlands")] {
                    if choice(ui, &mut dutch, value, label) {
                        actions.push(Action::Dutch(value));
                    }
                }
            });

            ui.add_space(28.0);
            ui.heading(t!("Size on the screen", "Grootte op het scherm"));
            ui.label(RichText::new(t!("Smaller shows more at once, for example on a large television.", "Kleiner toont meer tegelijk, bijvoorbeeld op een grote tv.")).color(MUTED));
            ui.horizontal_wrapped(|ui| {
                let mut size = self.size;
                for value in SIZES {
                    if choice(ui, &mut size, value, &format!("{value}%")) {
                        actions.push(Action::Size(value));
                    }
                }
            });

            ui.add_space(28.0);
            ui.heading(t!("Episode names", "Namen van afleveringen"));
            let example = if self.full_names { t!("As your provider sends them, for example: Show (EN) - S01E02 - Title", "Zoals je aanbieder ze stuurt, bijvoorbeeld: Serie (NL) - S01E02 - Titel") } else { t!("Only number and title, for example: 2. Title", "Alleen nummer en titel, bijvoorbeeld: 2. Titel") };
            ui.label(RichText::new(example).color(MUTED));
            ui.horizontal(|ui| {
                let mut full = self.full_names;
                for (value, label) in [(false, t!("Short", "Kort")), (true, t!("Full", "Volledig"))] {
                    if choice(ui, &mut full, value, label) {
                        actions.push(Action::FullNames(value));
                    }
                }
            });
            ui.add_space(28.0);
            ui.heading(t!("Sound", "Geluid"));
            if !self.sound_devices.is_empty() && !cfg!(target_os = "android") {
                let chosen = &self.player_settings.sound_device;
                let default = (String::new(), t!("Default device", "Standaardapparaat").to_owned());
                let devices = || std::iter::once(&default).chain(&self.sound_devices);
                let name = &devices().find(|d| d.0 == *chosen).unwrap_or(&default).1;
                ui.label(RichText::new(t!("Play on", "Afspelen op")).color(MUTED));
                egui::ComboBox::from_id_salt("sound device").width(360.0).truncate().selected_text(name).show_ui(ui, |ui| {
                    for (id, name) in devices() {
                        if ui.selectable_label(id == chosen, name).clicked() {
                            actions.push(Action::SoundDevice(id.clone()));
                        }
                    }
                });
                ui.add_space(8.0);
            }
            ui.label(RichText::new(t!("Direct sound sends Dolby and DTS untouched to a receiver or soundbar. Leave it off for normal speakers and headphones.", "Direct geluid stuurt Dolby en DTS onbewerkt naar een receiver of soundbar. Laat het uit voor gewone speakers en een koptelefoon.")).color(MUTED));
            if let Some(on) = on_off(ui, self.player_settings.direct_sound) {
                actions.push(Action::DirectSound(on));
            }

            ui.add_space(28.0);
            ui.heading(t!("Play the next episode automatically", "Volgende aflevering automatisch afspelen"));
            if let Some(on) = on_off(ui, self.player_settings.autoplay) {
                actions.push(Action::Switch("no_autoplay", !on));
            }
            if platform::tv() {
                ui.add_space(28.0);
                ui.heading(t!("Match the screen to the video", "Scherm aanpassen aan de video"));
                ui.label(RichText::new(t!("Makes movies run more smoothly. The television can go black for a moment when a video starts or stops.", "Hierdoor lopen films vloeiender. De tv kan even zwart worden als een video start of stopt.")).color(MUTED));
                if let Some(on) = on_off(ui, self.player_settings.match_rate) {
                    actions.push(Action::Switch("no_match_rate", !on));
                }
            }
            if cfg!(target_os = "android") {
                ui.add_space(28.0);
                ui.heading(t!("Use the video chip", "Videochip gebruiken"));
                ui.label(RichText::new(t!("Needed for smooth pictures. Turn it off only when the picture stays black or has wrong colors.", "Nodig voor vloeiend beeld. Zet dit alleen uit als het beeld zwart blijft of verkeerde kleuren heeft.")).color(MUTED));
                if let Some(on) = on_off(ui, crate::vlc::HARDWARE.load(Ordering::Relaxed)) {
                    actions.push(Action::Switch("no_video_chip", !on));
                }
            }
            self.update_section(ui, actions);
            remote::follow_page(ui, under_bar(0.0));
        });
    }

    fn update_section(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(28.0);
        ui.heading(t!("Version", "Versie"));
        let text = match &self.update {
            UpdateState::Checking => t!("Looking for a new version…", "Zoeken naar een nieuwe versie…").into(),
            UpdateState::Current => t!("You have the latest version.", "Je hebt de nieuwste versie.").into(),
            UpdateState::Available(update) => tf!("Version {} is available.", "Versie {} is beschikbaar.", update.version),
            UpdateState::Installing if cfg!(target_os = "android") => t!("Downloading the new version…", "Nieuwe versie ophalen…").into(),
            UpdateState::Installing => t!("Downloading the new version. The app restarts afterwards.", "Nieuwe versie downloaden. De app start daarna opnieuw.").into(),
            UpdateState::Ready(update, _) => tf!("Version {} is ready to install.", "Versie {} staat klaar.", update.version),
            UpdateState::Failed(error) => error.clone(),
        };
        ui.label(RichText::new(format!("{} {}. {text}", update::NAME, update::VERSION)).color(MUTED));
        match &self.update {
            UpdateState::Checking | UpdateState::Installing => {
                ui.spinner();
            }
            UpdateState::Available(update) => {
                if primary_button(ui, t!("Update", "Bijwerken")).clicked() {
                    actions.push(Action::Update(update.clone()));
                }
            }
            UpdateState::Ready(..) => {
                if primary_button(ui, t!("Install", "Installeren")).clicked() {
                    actions.push(Action::InstallReady);
                }
            }
            UpdateState::Current | UpdateState::Failed(_) => {
                if ui.add(egui::Button::new(t!("Check for updates", "Zoeken naar updates")).min_size(vec2(0.0, 40.0))).clicked() {
                    actions.push(Action::CheckUpdate);
                }
            }
        }
        if cfg!(target_os = "android") {
            ui.add_space(8.0);
            ui.label(RichText::new(t!("Get new versions by itself. It never asks while something plays, and you can always postpone.", "Nieuwe versies vanzelf ophalen. De vraag komt nooit tijdens het kijken, en uitstellen kan altijd.")).color(MUTED));
            if let Some(on) = on_off(ui, self.auto_update) {
                actions.push(Action::Switch("no_auto_update", !on));
            }
        }
        if SELF_UPDATING {
            ui.add_space(8.0);
            ui.label(RichText::new(t!("Install updates automatically when the app starts", "Updates automatisch installeren als de app start")).color(MUTED));
            if let Some(on) = on_off(ui, self.auto_update) {
                actions.push(Action::Switch("auto_update", on));
            }
        }
        ui.add_space(24.0);
    }

    /// Shown above every list while an update is waiting.
    fn update_bar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let UpdateState::Available(update) = &self.update else { return };
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, t!("Update", "Bijwerken")).clicked() {
                    actions.push(Action::Update(update.clone()));
                }
                if ui.add(egui::Button::new("Later").fill(RAISED).min_size(vec2(0.0, 40.0))).clicked() {
                    actions.push(Action::HideUpdate);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(tf!("New version {}", "Nieuwe versie {}", update.version)).truncate());
                });
            });
        });
        ui.add_space(8.0);
    }

    fn add_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(form) = &mut self.add else { return };
        let sender = &self.sender;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(560.0));
            ui.heading(t!("Add playlist", "Afspeellijst toevoegen"));
            ui.horizontal_wrapped(|ui| {
                for (source, label) in [(Source::Url, t!("M3U address", "M3U-adres")), (Source::File, t!("M3U file", "M3U-bestand")), (Source::Xtream, "Xtream Codes")] {
                    if choice(ui, &mut form.source, source, label) {
                        form.error = None;
                    }
                }
            });
            match form.source {
                Source::Url => field(ui, t!("Playlist address", "Adres van de afspeellijst"), &mut form.address, remote::Kind::Address),
                Source::File => file_choice(ui, form, sender),
                Source::Xtream => {
                    field(ui, t!("Server address, with port", "Serveradres, met poort"), &mut form.address, remote::Kind::Address);
                    field(ui, t!("Username (optional)", "Gebruikersnaam (mag leeg blijven)"), &mut form.username, remote::Kind::Text);
                    field(ui, t!("Password (optional)", "Wachtwoord (mag leeg blijven)"), &mut form.password, remote::Kind::Password);
                }
            }
            field(ui, t!("Name (optional)", "Naam (mag leeg blijven)"), &mut form.name, remote::Kind::Text);
            field(ui, t!("Program guide address, XMLTV (optional)", "Adres van de programmagids, XMLTV (mag leeg blijven)"), &mut form.epg, remote::Kind::Address);
            if let Some(error) = &form.error {
                ui.add_space(8.0);
                ui.colored_label(ERROR, error);
            }
            ui.add_space(16.0);
            if let Some(text) = &self.busy {
                busy_line(ui, text);
            } else if primary_button(ui, t!("Add", "Toevoegen")).clicked() {
                match new_playlist(form) {
                    Ok(playlist) => {
                        form.error = None;
                        actions.push(Action::Import(playlist));
                    }
                    Err(error) => form.error = Some(error.to_string()),
                }
            }
            ui.add_space(24.0);
            remote::follow_page(ui, under_bar(0.0));
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.ask_update(ctx);
        if let Some((title, text)) = &self.notice {
            let modal = egui::Modal::new(egui::Id::unique("notice")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.heading(title);
                ui.label(text);
                ui.add_space(12.0);
                primary_button(ui, t!("OK", "Oké")).clicked()
            });
            if modal.inner || modal.should_close() {
                self.notice = None;
            }
        }
        if let Some(question) = &self.question {
            let (title, text) = match question {
                Question::DeletePlaylist(p) => {
                    (t!("Delete playlist?", "Afspeellijst verwijderen?"), tf!("This removes {} with the favorites and watch progress of all profiles.", "{} verdwijnt, met de favorieten en kijkvoortgang van alle profielen.", p.name))
                }
                Question::DeleteRecording(name, _) => (t!("Delete recording?", "Opname verwijderen?"), tf!("{} will be deleted from this device.", "{} wordt van dit apparaat verwijderd.", name)),
                Question::DeleteServerRecording(name, _) => (t!("Delete recording?", "Opname verwijderen?"), tf!("{} will be deleted from the server, for everyone.", "{} wordt van de server verwijderd, voor iedereen.", name)),
                Question::DeleteProfile(p) => (t!("Delete profile?", "Profiel verwijderen?"), tf!("This removes the favorites and watch progress of {}.", "De favorieten en kijkvoortgang van {} verdwijnen.", p.name)),
            };
            let modal = egui::Modal::new(egui::Id::unique("question")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.heading(title);
                ui.label(text);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let cancel = ui.add(egui::Button::new(t!("Cancel", "Annuleren")).fill(RAISED).min_size(vec2(0.0, 40.0))).clicked();
                    (primary_button(ui, t!("Delete", "Verwijderen")).clicked(), cancel)
                })
                .inner
            });
            let (delete, cancel) = modal.inner;
            if delete {
                let result = self.delete();
                self.check(result);
            }
            if delete || cancel || modal.should_close() {
                self.question = None;
            }
        }
    }

    fn delete(&mut self) -> Result<()> {
        match &self.question {
            Some(Question::DeletePlaylist(p)) => {
                self.db.delete_playlist(p.id)?;
                // Our own copy of a picked file.
                if self.db_path.parent().is_some_and(|dir| PathBuf::from(&p.source).starts_with(dir)) {
                    std::fs::remove_file(&p.source)?;
                }
            }
            Some(Question::DeleteProfile(_)) if self.profiles.len() == 1 => anyhow::bail!(t!("There must be at least one profile.", "Er moet minstens één profiel zijn.")),
            Some(Question::DeleteRecording(_, dir)) => {
                if self.player.as_ref().is_some_and(|p| url::Url::parse(&p.item().url).is_ok_and(|u| u.to_file_path().is_ok_and(|f| f.starts_with(dir)))) {
                    // Windows can't delete a file that is playing.
                    anyhow::bail!(t!("This recording is playing. Stop it first.", "Deze opname speelt nu af. Stop hem eerst."));
                }
                std::fs::remove_dir_all(dir)?;
            }
            Some(Question::DeleteServerRecording(_, id)) => {
                let id = id.clone();
                self.ask_server(Some(Box::new(move |p| server::stop(p, &id, true))));
                return Ok(());
            }
            Some(Question::DeleteProfile(p)) => self.db.delete_profile(p.id)?,
            None => {}
        }
        self.reload()
    }
}

impl eframe::App for App {
    /// egui only scrolls with a finger after it has seen one, so the first swipe would do nothing.
    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if !ctx.input(|i| i.has_touch_screen()) {
            input.events.push(egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(0), phase: egui::TouchPhase::End, pos: egui::Pos2::ZERO, force: None });
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_messages();
        self.follow_server();
        self.refresh_old_list();
        let server = self.records_on_server();
        if let Some(player) = &mut self.player {
            let id = player.item().remote_id.clone();
            // Only your own: what somebody else records is not yours to stop.
            let busy = self.on_server.iter().flatten().find(|r| r.state == server::State::Busy && r.mine && r.channel_id.is_some() && r.channel_id == id);
            player.on_server = (server && id.is_some()).then(|| busy.map(|r| r.id.clone()));
        }
        let ctx = ui.ctx().clone();
        self.refresh_on_now();
        if self.docked && !is_wide(&ctx) {
            self.docked = false;
        }
        platform::immersive(self.player.is_some() && !self.docked);
        // Not in between two channels: most televisions are black for a moment when it changes.
        if let Some(fps) = self.player.as_ref().filter(|_| !self.docked).map_or(Some(0.0), PlayerScreen::fps) {
            platform::match_rate(fps);
        }
        // The same size on every television: 540 points high, as Android TV itself does it.
        // The viewer may want it smaller: on a large television there is room for more.
        if platform::tv() {
            let (now, wanted) = (ctx.content_rect().height(), tv_height(self.size));
            if (now - wanted).abs() > wanted * 0.02 {
                ctx.set_pixels_per_point(now * ctx.pixels_per_point() / wanted);
            }
        } else if self.drawn_size != self.size {
            self.drawn_size = self.size;
            ctx.set_zoom_factor(self.size as f32 / 100.0);
        }
        if ctx.input(|i| i.key_pressed(Key::BrowserBack)) && remote::back(&ctx) {
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack));
        }
        let full = self.player.as_ref().filter(|_| !self.docked);
        let place = (full.map(|p| p.key().to_owned()), self.tab, self.add.is_some(), self.detail.as_ref().map(|d| d.item.key.clone()));
        self.remote.steer(&ctx, place, full.is_none_or(PlayerScreen::shows_controls));
        if let Some(player) = self.player.as_mut().filter(|_| !self.docked) {
            let Some(vlc) = &self.vlc else { return };
            let on_now = player.item().tvg_id.as_ref().and_then(|id| self.on_now.get(&id.to_ascii_lowercase()));
            for outcome in player.ui(ui, vlc, on_now) {
                self.act_on(outcome);
            }
            remote::show(&ctx);
            return;
        }
        if self.docked && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::MediaStop)) {
            self.close_player();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack))
            || (!ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            self.go_back();
        }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BACKGROUND)).show(ui, |ui| {
            let (screen, taken) = (ui.max_rect(), platform::insets(&ctx));
            let mut area = screen - taken;
            let wide = area.width() > 700.0;
            let (row_height, margin) = if wide { (78.0, side_margin(area.width())) } else { (56.0, 14.0) };
            // The window buttons share the navigation's row, or get their own above it in a narrow window.
            let framed = window::has_frame(&ctx);
            let shared = framed && area.width() >= 1080.0;
            let mut bar_height = if framed && !shared { row_height + 36.0 } else { row_height };
            let mut actions = vec![];
            // Not above the keyboard.
            let tabs = !wide && self.detail.is_none() && self.add.is_none() && taken.bottom < 150.0;
            let bottom = if tabs { BOTTOM_ROOM } else { 0.0 };
            // These two draw their picture behind the navigation.
            let full = self.add.is_none() && (self.detail.is_some() || self.tab == Tab::Home);
            let content = if full {
                // Their picture also lies behind the clock, and the last rows behind the tabs.
                area.min.y = screen.top();
                bar_height += taken.top;
                area.with_max_y(screen.bottom())
            } else {
                Rect::from_min_max(area.min + vec2(margin, bar_height), area.max - vec2(margin, bottom))
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(content).id_salt("content"), |ui| {
                if self.add.is_some() {
                    self.add_screen(ui, &mut actions);
                } else if let Some(mut detail) = self.detail.take() {
                    if let Some(chosen) = self.detail_screen(ui, &detail, taken.bottom, &mut actions) {
                        (detail.season, detail.part) = chosen;
                    }
                    self.detail = Some(detail);
                } else {
                    match self.tab {
                        Tab::Home => self.home_screen(ui, bar_height, bottom + taken.bottom, &mut actions),
                        Tab::List(Kind::Live) if wide && is_wide(&ctx) => self.live_screen(ui, &mut actions),
                        Tab::List(kind) => self.list_screen(ui, kind, &mut actions),
                        Tab::Guide => self.guide_screen(ui, &mut actions),
                        Tab::Search => self.search_screen(ui, &mut actions),
                        Tab::Manage => self.manage_screen(ui, &mut actions),
                        Tab::Recordings => self.recordings_screen(ui, &mut actions),
                    }
                }
            });
            let bar = area.with_max_y(area.top() + bar_height);
            if full {
                // What scrolls behind the clock and the back button must not be read through them.
                let scrolled = if self.detail.is_some() { self.detail_scrolled.get() } else { self.home.scrolled };
                let (dark, clear) = (Color32::from_black_alpha(if scrolled { 250 } else if wide { 110 } else { 200 }), Color32::TRANSPARENT);
                let solid = if scrolled { bar.bottom() - 10.0 } else { bar.top() };
                ui.painter().rect_filled(bar.with_max_y(solid), 0.0, dark);
                fade(ui.painter(), bar.with_min_y(solid).with_max_y(bar.bottom() + 16.0), [dark, dark, clear, clear]);
            }
            window::drag_area(ui, bar);
            let row = bar.with_min_y(bar.bottom() - row_height).shrink2(vec2(margin, 0.0));
            let inner = egui::UiBuilder::new().max_rect(row).id_salt("navigation").layout(Layout::left_to_right(Align::Center));
            ui.scope_builder(inner, |ui| self.navigation(ui, wide, if shared { window::BUTTONS_WIDTH + 10.0 - margin } else { 0.0 }));
            window::buttons(ui, area, if shared { row.center().y } else { area.top() + 19.0 });
            if tabs {
                let bar = Rect::from_center_size(pos2(area.center().x, area.bottom() - 8.0 - BOTTOM_BAR / 2.0), vec2((area.width() - 24.0).min(480.0), BOTTOM_BAR));
                self.bottom_bar(ui, bar);
            }
            if !self.update_hidden && self.add.is_none() && self.detail.is_none() && self.tab != Tab::Manage {
                let size = vec2((area.width() - 24.0).min(520.0), 56.0);
                let rect = Rect::from_center_size(pos2(area.center().x, area.bottom() - bottom - 44.0), size);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt("update"), |ui| {
                    if matches!(self.update, UpdateState::Available(_)) {
                        ui.painter().add(glass::shape(rect, 16.0, glass_tint(), 1.0));
                    }
                    self.update_bar(ui, &mut actions);
                });
            }
            window::resize_edges(ui, area);
            if self.docked && !self.is_beside() {
                remote::show(&ctx);
                self.corner_picture(ui, area, &mut actions);
            }
            for action in actions {
                self.act(action);
                ui.ctx().request_repaint();
            }
        });
        self.dialogs(&ctx);
        remote::show_keyboard(&ctx);
        remote::show(&ctx);
        // Keeps "now on" and the guide current.
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
    }

    /// Called on exit, and on Android whenever the app goes to the background.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if let Some((position, length)) = self.player.as_ref().and_then(PlayerScreen::progress) {
            self.save_progress(position, length);
        }
        let result = self.db.set_setting("last_place", self.last_place());
        self.check(result);
        if let Some(player) = &mut self.player {
            player.suspend();
        }
    }

    /// `save` stops playback, so it must not run on a timer.
    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(3600 * 24 * 365)
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BACKGROUND.to_normalized_gamma_f32()
    }
}

// ---- Building blocks ----

fn midnight(day: NaiveDate) -> i64 {
    let time = day.and_time(chrono::NaiveTime::MIN);
    // Some countries change their clocks at midnight, so that moment may not exist.
    Local.from_local_datetime(&time).earliest().map_or(time.and_utc().timestamp(), |t| t.timestamp())
}

/// Reserves a full-width clickable row that also reacts to the keyboard.
fn clickable(ui: &mut Ui, size: Vec2, label: &str) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, SURFACE);
    }
    focus_ring(ui, &response);
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    (rect, response)
}

fn focus_ring(ui: &Ui, response: &egui::Response) {
    // remote::show draws one for everything.
    if remote::active() {
        return;
    }
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect.shrink(1.0), 6.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
    }
}

pub fn line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(rect.min, galley, color);
}

/// Draws a picture from the internet; false while there is none (yet).
/// With a radius it fills `rect` and loses its edges, without one it is shown whole.
fn picture(ui: &Ui, rect: Rect, url: Option<&str>, radius: Option<f32>) -> bool {
    let Some(url) = url.filter(|_| ui.is_rect_visible(rect)) else { return false };
    let loaded = ui.ctx().try_load_texture(url, egui::TextureOptions::LINEAR, egui::SizeHint::default());
    let Ok(egui::load::TexturePoll::Ready { texture }) = loaded else { return false };
    let scale = rect.size() / texture.size;
    let (area, uv) = if radius.is_some() {
        let shown = scale / scale.max_elem();
        // Faces are usually in the upper part of a poster.
        (rect, Rect::from_min_size(pos2((1.0 - shown.x) * 0.5, (1.0 - shown.y) * 0.25), shown))
    } else {
        (Rect::from_center_size(rect.center(), texture.size * scale.min_elem()), FULL)
    };
    ui.painter().add(egui::epaint::RectShape::filled(area, radius.unwrap_or(0.0), Color32::WHITE).with_texture(texture.id, uv));
    true
}

/// A rectangle that runs between the colors of its corners: top left, top right, bottom left, bottom right.
pub fn fade(painter: &egui::Painter, rect: Rect, colors: [Color32; 4]) {
    let mut mesh = egui::Mesh::default();
    for (corner, color) in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()].into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(mesh);
}

/// The large picture behind a title. A poster is too narrow for that, so it goes to the right.
fn backdrop(ui: &Ui, rect: Rect, detail: &Detail) {
    let (dark, half, clear) = (Color32::BLACK, Color32::from_black_alpha(170), Color32::TRANSPARENT);
    let wide = rect.width() > 700.0;
    if !picture(ui, rect, detail.info.backdrop.as_deref(), Some(0.0)) {
        let poster = if wide { rect.with_min_x(rect.right() - rect.height() * 0.95) } else { rect };
        if picture(ui, poster, detail.item.logo.as_deref(), Some(0.0)) && wide {
            fade(ui.painter(), poster.with_max_x(poster.center().x), [dark, clear, dark, clear]);
        }
    }
    if wide {
        fade(ui.painter(), rect.with_max_x(rect.left() + rect.width() * 0.6), [half, clear, half, clear]);
    }
    fade(ui.painter(), rect.with_min_y(rect.top() + rect.height() * 0.4), [clear, clear, dark, dark]);
}

pub fn text_job(text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = rows;
    job
}

fn paragraph(ui: &mut Ui, text: &str, size: f32, color: Color32, width: f32, rows: usize) {
    let galley = ui.painter().layout_job(text_job(text, FontId::proportional(size), color, width, rows));
    ui.label(galley);
}

fn title(ui: &mut Ui, text: &str, size: f32, width: f32) {
    let galley = ui.painter().layout_job(text_job(text, FontId::new(size, semibold()), Color32::WHITE, width, 2));
    ui.label(galley);
}

fn facts(ui: &mut Ui, detail: &Detail) {
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, family, color| {
        let gap = if job.sections.is_empty() { 0.0 } else { 14.0 };
        job.append(text, gap, egui::TextFormat::simple(FontId::new(14.0, family), color));
    };
    let group = (!detail.item.group.is_empty() && detail.info.facts.is_empty()).then_some(&detail.item.group);
    for fact in group.into_iter().chain(&detail.info.facts) {
        add(fact, FontFamily::Proportional, MUTED);
    }
    if let Some(rating) = &detail.info.rating {
        add(icons::STAR, FontFamily::Name("icons".into()), GOLD);
        add(rating, semibold(), GOLD);
    }
    if !job.sections.is_empty() {
        job.wrap.max_width = ui.available_width();
        ui.label(job);
    }
}

/// The seasons in the order of the provider.
fn seasons(info: &Info) -> Vec<&str> {
    let mut seasons: Vec<&str> = info.episodes.iter().map(|e| e.group.as_str()).collect();
    seasons.dedup();
    seasons
}

/// Names a season in the same way in every language of the app.
fn season_key(series: &Item, episode: &Item) -> String {
    format!("{}|{}", series.key, episode.group.rsplit(' ').next().unwrap_or_default())
}

/// How far you are, at the bottom of a picture; a check mark when it is finished.
fn watched_bar(ui: &Ui, image: Rect, watched: Watched) {
    let clear = Color32::TRANSPARENT;
    let dark = Color32::from_black_alpha(190);
    fade(ui.painter(), image.with_min_y(image.bottom() - 44.0).shrink2(vec2(4.0, 1.0)), [clear, clear, dark, dark]);
    let line = Rect::from_min_max(pos2(image.left() + 10.0, image.bottom() - 14.0), pos2(image.right() - 10.0, image.bottom() - 9.0));
    bar(ui, line, watched.part());
    if watched.is_finished() {
        let center = image.right_top() + vec2(-20.0, 20.0);
        ui.painter().circle_filled(center, 12.0, ACCENT);
        ui.painter().text(center, egui::Align2::CENTER_CENTER, icons::CHECK, glyph_font(12.0), Color32::WHITE);
    }
}

/// "Dark (DE) - S01E02 - Lügen" becomes "2. Lügen" on the page of "Dark (DE)".
fn episode_title(name: &str, series: &str) -> String {
    let separators = [' ', '-', ':', '|', '.', '_'];
    let rest = name.strip_prefix(series).unwrap_or(name).trim_matches(separators);
    let number = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let parsed = (|| {
        let after = rest.strip_prefix(['S', 's'])?;
        let digits = number(after);
        let after = after[digits..].trim_start().strip_prefix(['E', 'e']).filter(|_| digits > 0)?;
        let digits = number(after);
        Some((after[..digits].parse::<u32>().ok()?, after[digits..].trim_matches(separators)))
    })();
    match parsed {
        Some((n, "")) => tf!("Episode {}", "Aflevering {}", n),
        Some((n, title)) => format!("{n}. {title}"),
        None if rest.is_empty() => name.to_owned(),
        None => rest.to_owned(),
    }
}

/// A longer season is shown in parts of this many, which fills whole rows of two, three, four and six.
const PART: usize = 24;

/// A rest of a few episodes stays with the part before it.
fn parts(episodes: usize) -> Vec<std::ops::Range<usize>> {
    let count = (episodes.saturating_sub(6) / PART + usize::from(episodes.saturating_sub(6) % PART > 0)).max(1);
    (0..count).map(|i| i * PART..if i + 1 == count { episodes } else { (i + 1) * PART }).collect()
}

fn episode_columns(width: f32) -> usize {
    (width / if width < 560.0 { 165.0 } else { 185.0 }).floor().max(1.0) as usize
}

fn episode_card(ui: &mut Ui, width: f32, episode: &Item, title: &str, watched: Option<&Watched>) -> egui::Response {
    let picture_height = (width - 12.0) * 9.0 / 16.0;
    // Without a description there is nothing below the name.
    let text_height = if episode.description.as_deref().unwrap_or_default().trim().is_empty() { 42.0 } else { 84.0 };
    let (rect, response) = clickable(ui, vec2(width, picture_height + text_height), &episode.name);
    let image = Rect::from_min_size(rect.min + Vec2::splat(6.0), vec2(width - 12.0, picture_height));
    ui.painter().rect_filled(image, 12.0, SURFACE);
    picture(ui, image, episode.logo.as_deref(), Some(12.0));
    if let Some(watched) = watched {
        watched_bar(ui, image, *watched);
    }
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(image, 12.0, egui::Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
        ui.painter().circle_filled(image.center(), 24.0, Color32::from_black_alpha(160));
        ui.painter().text(image.center() + vec2(2.0, 0.0), egui::Align2::CENTER_CENTER, icons::PLAY, glyph_font(18.0), Color32::WHITE);
    }
    let text = Rect::from_min_max(pos2(image.left() + 2.0, image.bottom() + 8.0), image.max + vec2(-2.0, 90.0));
    line(ui, text, title, 15.0, TEXT);
    let galley = ui.painter().layout_job(text_job(episode.description.as_deref().unwrap_or_default(), FontId::proportional(13.0), MUTED, text.width(), 2));
    ui.painter().galley(text.min + vec2(0.0, 24.0), galley, MUTED);
    response
}

pub fn bar(ui: &Ui, rect: Rect, part: f32) {
    ui.painter().rect_filled(rect, rect.height() / 2.0, Color32::from_white_alpha(40));
    ui.painter().rect_filled(rect.with_max_x(rect.left() + rect.width() * part), rect.height() / 2.0, ACCENT);
}

fn program_bar(ui: &mut Ui, p: &Program) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tf!("{} to {}", "{} tot {}", time_of(p.start), time_of(p.end))).size(13.0).color(MUTED));
        if p.start <= now() && now() < p.end {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(260.0), 4.0), Sense::hover());
            bar(ui, rect, p.part(now()));
        }
    });
}

fn plan_for<'a>(planned: &'a [Planned], channel: &Item, p: &Program) -> Option<&'a Planned> {
    planned.iter().find(|plan| plan.key == channel.key && plan.start == p.start && plan.state != PlanState::Missed)
}

/// Such as "Tomorrow 20:30".
fn moment(t: i64) -> String {
    let Some(at) = Local.timestamp_opt(t, 0).single() else { return String::new() };
    let day = match (at.date_naive() - Local::now().date_naive()).num_days() {
        0 => t!("Today", "Vandaag").into(),
        1 => t!("Tomorrow", "Morgen").into(),
        2..=6 => weekday(at.date_naive()).to_owned(),
        _ => at.format("%d-%m").to_string(),
    };
    format!("{day} {}", at.format("%H:%M"))
}

pub fn time_of(t: i64) -> String {
    Local.timestamp_opt(t, 0).single().map_or(String::new(), |t| t.format("%H:%M").to_string())
}

fn is_wide(ctx: &egui::Context) -> bool {
    // A phone on its side is wide, but not high enough to show something next to the video.
    ctx.content_rect().width() > 700.0 && ctx.content_rect().height() > 480.0
}

fn side_margin(width: f32) -> f32 {
    if width > 700.0 { 40.0 } else { 16.0 }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn glyph_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

/// How dark the glass is: enough for white letters over a bright picture.
pub fn glass_tint() -> Color32 {
    Color32::from_rgba_unmultiplied(18, 18, 20, 118)
}

fn panel(ui: &Ui, rect: Rect, radius: f32, fill: Color32) {
    ui.painter().rect(rect, radius, fill, egui::Stroke::new(1.0, Color32::from_white_alpha(20)), egui::StrokeKind::Inside);
}

/// Adds a button without a background of its own, on glass.
fn on_glass(ui: &mut Ui, button: egui::Button<'_>, radius: f32) -> egui::Response {
    let behind = ui.painter().add(egui::Shape::Noop);
    let response = ui.add(button.fill(Color32::TRANSPARENT).corner_radius(radius));
    let tint = if response.hovered() { Color32::from_rgba_unmultiplied(120, 120, 126, 110) } else { glass_tint() };
    ui.painter().set(behind, glass::shape(response.rect, radius, tint, ui.opacity()));
    response
}

fn section(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(4.0, 18.0), Sense::hover());
        ui.painter().rect_filled(rect, 2.0, ACCENT);
        ui.add(egui::Label::new(RichText::new(text).size(15.0).family(semibold())).truncate());
    });
}

fn dialog_frame() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).corner_radius(18.0).inner_margin(24.0)
}

pub fn primary_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).family(semibold()).color(Color32::BLACK)).fill(TEXT).corner_radius(22.0).min_size(vec2(0.0, 44.0)))
}

fn play_button(ui: &mut Ui, label: &str) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(icons::PLAY, 4.0, egui::TextFormat { valign: Align::Center, ..egui::TextFormat::simple(glyph_font(14.0), Color32::BLACK) });
    job.append(label, 10.0, egui::TextFormat { valign: Align::Center, ..egui::TextFormat::simple(FontId::new(16.0, semibold()), Color32::BLACK) });
    let response = ui.add(egui::Button::new(job).fill(TEXT).corner_radius(23.0).min_size(vec2(0.0, 46.0)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

fn soft_button(ui: &mut Ui, label: &str) -> egui::Response {
    on_glass(ui, egui::Button::new(RichText::new(label).size(16.0)).min_size(vec2(0.0, 46.0)), 23.0)
}

fn round_button(ui: &mut Ui, glyph: &str, label: &str) -> egui::Response {
    let button = egui::Button::new(icon(glyph).size(17.0).color(TEXT)).min_size(Vec2::splat(40.0));
    let response = on_glass(ui, button, 20.0).on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

/// One of a few options next to each other. Returns whether it was just chosen.
/// What was clicked, if anything.
fn on_off(ui: &mut Ui, mut on: bool) -> Option<bool> {
    ui.horizontal(|ui| [(true, t!("On", "Aan")), (false, t!("Off", "Uit"))].into_iter().filter(|(value, label)| choice(ui, &mut on, *value, label)).last().map(|c| c.0)).inner
}

fn choice<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, label: &str) -> bool {
    let selected = *current == value;
    let button = egui::Button::new(RichText::new(label).color(if selected { Color32::BLACK } else { TEXT })).min_size(vec2(0.0, 36.0));
    let response = if selected { ui.add(button.fill(TEXT).corner_radius(18.0)) } else { on_glass(ui, button, 18.0) };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    let chosen = response.clicked() && !selected;
    if chosen {
        *current = value;
    }
    chosen
}

fn text_field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(vec2(10.0, 8.0)).align(egui::Align2::LEFT_CENTER)
}

fn field(ui: &mut Ui, name: &str, text: &mut String, kind: remote::Kind) {
    ui.add_space(8.0);
    let label = ui.label(name);
    remote::name_field(ui.ctx(), name);
    ui.horizontal(|ui| {
        #[cfg(target_os = "android")]
        let width = ui.available_width() - 96.0;
        #[cfg(not(target_os = "android"))]
        let width = ui.available_width();
        remote::text_field(ui, [width, 40.0], text, kind, |text| text_field(text).password(kind == remote::Kind::Password)).labelled_by(label.id);
        // Android has no paste menu for this kind of interface.
        #[cfg(target_os = "android")]
        if ui.add(egui::Button::new(t!("Paste", "Plakken")).min_size(vec2(0.0, 40.0))).clicked()
            && let Some(pasted) = platform::clipboard()
        {
            *text = pasted.trim().to_owned();
        }
    });
}

#[cfg(not(target_os = "android"))]
fn file_choice(ui: &mut Ui, form: &mut AddForm, sender: &Sender<Message>) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.add(egui::Button::new(t!("Choose file", "Bestand kiezen")).min_size(vec2(0.0, 40.0))).clicked() {
            let (sender, ctx) = (sender.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                if let Some(path) = rfd::FileDialog::new().add_filter(t!("Playlist", "Afspeellijst"), &["m3u", "m3u8"]).pick_file() {
                    let _ = sender.send(Message::PickedFile(path));
                    ctx.request_repaint();
                }
            });
        }
        let name = form.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy());
        ui.label(name.as_deref().unwrap_or(t!("No file chosen yet", "Nog geen bestand gekozen")));
    });
}

/// The system file picker needs Java code; a folder that is reachable over USB does not.
#[cfg(target_os = "android")]
fn file_choice(ui: &mut Ui, form: &mut AddForm, _sender: &Sender<Message>) {
    ui.add_space(8.0);
    let files: Vec<PathBuf> = platform::shared_dir()
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8")))
        .collect();
    if files.is_empty() {
        let folder = if update::TEST { "nl.mijniptv.test" } else { "nl.mijniptv.app" };
        ui.label(tf!("Copy the file over USB to the folder Android/data/{}/files. It will then appear here.", "Zet het bestand via USB in de map Android/data/{}/files. Het verschijnt dan hier.", folder));
    }
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        choice(ui, &mut form.file, Some(file), &name);
    }
}

fn busy_line(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

/// Returns the action when "Gebruik" was chosen.
fn manage_row(ui: &mut Ui, name: &str, info: &str, active: bool, buttons: impl FnOnce(&mut Ui), choose: Action) -> Option<Action> {
    let mut chosen = None;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 56.0), Layout::right_to_left(Align::Center), |ui| {
        buttons(ui);
        if active {
            ui.label(RichText::new(t!("Active", "Actief")).color(ACCENT));
        } else if ui.add(egui::Button::new(t!("Use", "Gebruik")).min_size(vec2(0.0, 36.0))).clicked() {
            chosen = Some(choose);
        }
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.add_space(if info.is_empty() { 16.0 } else { 6.0 });
            ui.add(egui::Label::new(RichText::new(name).size(16.0)).truncate());
            if !info.is_empty() {
                ui.add(egui::Label::new(RichText::new(info).size(13.0).color(MUTED)).truncate());
            }
        });
    });
    chosen
}

fn new_playlist(form: &AddForm) -> Result<Playlist> {
    let mut playlist = Playlist { is_xtream: form.source == Source::Xtream, ..Default::default() };
    if !form.epg.trim().is_empty() {
        playlist.epg_url = Some(import::normalize_url(&form.epg)?);
    }
    let mut name = String::new();
    if form.source == Source::File {
        let Some(file) = &form.file else { anyhow::bail!(t!("Choose a file first.", "Kies eerst een bestand.")) };
        name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        playlist.source = file.to_string_lossy().into_owned();
    } else {
        playlist.source = import::normalize_url(&form.address)?;
        if let Some(host) = url::Url::parse(&playlist.source)?.host_str() {
            name = host.to_owned();
        }
    }
    if playlist.is_xtream {
        playlist.username = form.username.trim().to_owned();
        playlist.password = form.password.clone();
    }
    playlist.name = if form.name.trim().is_empty() { name } else { form.name.trim().to_owned() };
    Ok(playlist)
}

fn apply_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    add("open-sans", include_bytes!("../assets/OpenSans-Regular.ttf"));
    add("open-sans-semibold", include_bytes!("../assets/OpenSans-Semibold.ttf"));
    add("icons", include_bytes!("../assets/fa-solid-900.ttf"));
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let family = |name: &str| std::iter::once(name.to_owned()).chain(fallback.clone()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, family("open-sans"));
    fonts.families.insert(FontFamily::Name("semibold".into()), family("open-sans-semibold"));
    fonts.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 6.0);
        style.interaction.selectable_labels = false;
        let v = &mut style.visuals;
        v.panel_fill = BACKGROUND;
        v.window_fill = Color32::from_rgba_unmultiplied(28, 28, 31, 225);
        v.window_stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(30));
        v.text_edit_bg_color = Some(SURFACE);
        v.selection.bg_fill = RAISED;
        v.selection.stroke = egui::Stroke::new(2.0, ACCENT);
        v.hyperlink_color = ACCENT;
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        w.noninteractive.fg_stroke.color = TEXT;
        for (state, fill) in [(&mut w.inactive, SURFACE), (&mut w.hovered, RAISED), (&mut w.active, RAISED), (&mut w.open, RAISED)] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = egui::Stroke::NONE;
            state.fg_stroke = egui::Stroke::new(1.0, TEXT);
            state.corner_radius = 10.into();
        }
        w.inactive.bg_fill = RAISED;
        w.hovered.fg_stroke.color = Color32::WHITE;
    });
}

#[cfg(test)]
mod tests {
    use super::{good_moment, AddForm, PART, SIZES, Source, episode_columns, episode_title, parts, new_playlist, tv_height};

    /// At 100% a television looks as it always did, and every smaller size shows more.
    #[test]
    fn a_smaller_size_shows_more_on_a_television() {
        assert_eq!(tv_height(100), 540.0);
        assert!(SIZES.windows(2).all(|s| tv_height(s[0]) > tv_height(s[1])));
    }

    #[test]
    fn needs_an_address_but_no_login() {
        let mut form = AddForm { source: Source::Xtream, ..Default::default() };
        assert!(new_playlist(&form).is_err());
        form.address = "http://tv.example:8080".into();
        let playlist = new_playlist(&form).unwrap();
        assert!(playlist.is_xtream && playlist.username.is_empty() && playlist.password.is_empty());
    }

    #[test]
    fn a_long_season_comes_in_parts() {
        assert_eq!(parts(0), [0..0]);
        assert_eq!(parts(30), [0..30], "a few more stay together");
        assert_eq!(parts(31), [0..24, 24..31]);
        for episodes in 1..400 {
            let parts = parts(episodes);
            assert!(parts.iter().enumerate().all(|(i, p)| p.start == i * PART && !p.is_empty()), "{episodes}");
            assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), episodes);
            // Where the viewer was is in the part that opens, which is the last one for the rest.
            assert!((0..episodes).all(|e| parts[(e / PART).min(parts.len() - 1)].contains(&e)));
        }
        assert_eq!([300.0, 360.0, 880.0, 1160.0].map(episode_columns), [1, 2, 4, 6]);
    }

    #[test]
    fn never_updates_while_watching_or_recording() {
        assert!(good_moment(100, 0, false, false) && good_moment(100, 100, false, false));
        assert!(!good_moment(100, 101, false, false), "postponed");
        assert!(!good_moment(100, 0, true, false) && !good_moment(100, 0, false, true));
    }

    #[test]
    fn shortens_episode_names() {
        for (name, expected) in [
            ("Dark (DE) - S01E02 - Lügen", "2. Lügen"),
            ("Dark (DE) - S01E02", "Episode 2"),
            ("S01 E12 Ende", "12. Ende"),
            ("3. Gestern", "3. Gestern"),
            ("Special", "Special"),
            ("Dark (DE)", "Dark (DE)"),
        ] {
            assert_eq!(episode_title(name, "Dark (DE)"), expected);
        }
    }
}

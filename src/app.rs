//! De interface: lijsten, gids, details en beheer.

use crate::db::{Db, Filter, Item, Kind, Playlist, Profile, Program, Query, now};
use crate::player::{self, Outcome, PlayerScreen, clock};
use crate::vlc::Vlc;
use crate::update::{self, Update};
use crate::{import, platform, xtream};
use anyhow::Result;
use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Key, Layout, Rect, RichText, Sense, TextStyle, Ui, Vec2, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

pub const ACCENT: Color32 = Color32::from_rgb(0xF2, 0xA9, 0x3B);
const ON_ACCENT: Color32 = Color32::from_rgb(0x1B, 0x12, 0x04);
const BACKGROUND: Color32 = Color32::from_rgb(0x0E, 0x23, 0x28);
const SURFACE: Color32 = Color32::from_rgb(0x17, 0x34, 0x3B);
const RAISED: Color32 = Color32::from_rgb(0x2C, 0x4C, 0x54);
const TEXT: Color32 = Color32::from_rgb(0xE4, 0xEC, 0xEB);
const MUTED: Color32 = Color32::from_rgb(0xA3, 0xB8, 0xB8);
const DIM: Color32 = Color32::from_rgb(0x6F, 0x8A, 0x8C);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0xB4, 0xA8);

const PAGE: usize = 200;
const MONTHS: [&str; 12] =
    ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"];
const WEEKDAYS: [&str; 7] = ["maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag", "zondag"];

/// Glyphs from Font Awesome Free (OFL 1.1).
pub mod icons {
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
}

pub fn icon(glyph: &str) -> RichText {
    RichText::new(glyph).family(FontFamily::Name("icons".into()))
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

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    List(Kind),
    Guide,
    Manage,
}

const TABS: [(Tab, &str, &str); 5] = [
    (Tab::List(Kind::Live), "Live", icons::TV),
    (Tab::List(Kind::Movie), "Films", icons::FILM),
    (Tab::List(Kind::Series), "Series", icons::SERIES),
    (Tab::Guide, "Gids", icons::CALENDAR),
    (Tab::Manage, "Beheer", icons::GEAR),
];

#[derive(Default)]
struct ListState {
    search: String,
    group: Option<String>,
    filter: Filter,
    groups: Vec<String>,
    items: Vec<Item>,
    /// App::version this was loaded at; 0 means reload.
    loaded: u64,
    at_end: bool,
}

#[derive(Default)]
struct GuideState {
    channels: Vec<Item>,
    selected: usize,
    /// Days from today; the importer stores yesterday up to three days ahead.
    day: i64,
    programs: Vec<Program>,
    loaded: u64,
    /// What `programs` belongs to.
    shown: Option<(String, NaiveDate)>,
}

struct Detail {
    item: Item,
    episodes: Vec<Item>,
    resume: i64,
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

// Only a few exist at a time.
#[expect(clippy::large_enum_variant)]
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
}

enum UpdateState {
    Checking,
    Current,
    Available(Update),
    Installing,
    Failed(String),
}

enum Question {
    DeletePlaylist(Playlist),
    DeleteProfile(Profile),
}

/// Results from background threads.
enum Message {
    Imported { playlist: Playlist, is_new: bool, result: Result<(usize, Result<usize>)> },
    GuideRefreshed,
    UpdateChecked(Result<Option<Update>>),
    UpdateInstalled(Result<()>),
    Details { key: String, result: Result<(Vec<Item>, Option<String>)> },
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
    on_now: HashMap<String, String>,
    on_now_at: i64,
    /// Goes up whenever the lists are out of date.
    version: u64,

    tab: Tab,
    lists: [ListState; 3],
    guide: GuideState,
    detail: Option<Detail>,
    add: Option<AddForm>,
    player: Option<PlayerScreen>,
    new_profile: String,
    busy: Option<String>,
    question: Option<Question>,
    notice: Option<(String, String)>,
    update: UpdateState,
    /// "Later" hides the bar until the next start; Beheer keeps showing the update.
    update_hidden: bool,
}

pub fn run(options: eframe::NativeOptions) -> eframe::Result {
    let dir = platform::data_dir();
    let options = eframe::NativeOptions { persistence_path: Some(dir.join("window.ron")), ..options };
    eframe::run_native("mijn-iptv", options, Box::new(move |cc| Ok(Box::new(App::new(cc.egui_ctx.clone(), dir)?))))
}

impl App {
    fn new(ctx: egui::Context, dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let db_path = dir.join("mijn-iptv.db");
        let db = Db::open(&db_path)?;
        egui_extras::install_image_loaders(&ctx);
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
            version: 0,
            tab: Tab::List(Kind::Live),
            lists: Default::default(),
            guide: Default::default(),
            detail: None,
            add: None,
            player: None,
            new_profile: String::new(),
            busy: None,
            question: None,
            notice: None,
            update: UpdateState::Checking,
            update_hidden: false,
        };
        app.reload()?;
        update::clean_up();
        app.check_update();
        app.refresh_old_guide();
        Ok(app)
    }

    /// Reads playlists, profiles and favorites again and marks all lists as out of date.
    fn reload(&mut self) -> Result<()> {
        self.playlists = self.db.playlists()?;
        self.profiles = self.db.profiles()?;
        let (playlist, profile) = (self.db.setting("playlist")?, self.db.setting("profile")?);
        self.playlist = self.playlists.iter().find(|p| p.id == playlist).or(self.playlists.first()).cloned();
        self.profile = self.profiles.iter().find(|p| p.id == profile).or(self.profiles.first()).map_or(0, |p| p.id);
        self.favorites = self.db.favorites(self.profile)?;
        self.on_now_at = 0;
        self.version += 1;
        Ok(())
    }

    /// Shows a database error instead of losing it.
    fn check<T: Default>(&mut self, result: Result<T>) -> T {
        result.unwrap_or_else(|error| {
            log::error!("{error:#}");
            self.notice = Some(("Er ging iets mis".into(), error.to_string()));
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

    fn check_update(&mut self) {
        self.update = UpdateState::Checking;
        self.spawn(|| Message::UpdateChecked(update::check()));
    }

    fn install_update(&mut self, update: Update) {
        if cfg!(target_os = "android") {
            // The browser downloads the APK; Android itself asks whether to install it.
            self.ctx.open_url(egui::OpenUrl::new_tab(update.url));
        } else {
            self.update = UpdateState::Installing;
            self.spawn(move || Message::UpdateInstalled(update::install(&update)));
        }
    }

    fn handle_messages(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::GuideRefreshed => {
                    let result = self.reload();
                    self.check(result);
                }
                Message::UpdateChecked(result) => {
                    self.update = match result {
                        Ok(Some(update)) => UpdateState::Available(update),
                        Ok(None) => UpdateState::Current,
                        Err(error) => UpdateState::Failed(error.to_string()),
                    }
                }
                Message::UpdateInstalled(Ok(())) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Message::UpdateInstalled(Err(error)) => {
                    self.notice = Some(("Bijwerken mislukt".into(), error.to_string()));
                    self.update = UpdateState::Failed(error.to_string());
                }
                Message::PickedFile(path) => {
                    if let Some(form) = &mut self.add {
                        form.file = Some(path);
                    }
                }
                Message::Details { key, result } => {
                    if let Some(detail) = self.detail.as_mut().filter(|d| d.item.key == key) {
                        detail.busy = false;
                        match result {
                            Ok((episodes, description)) => {
                                detail.episodes = episodes;
                                detail.item.description = description.or(detail.item.description.take());
                            }
                            Err(error) => detail.error = Some(error.to_string()),
                        }
                    }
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
                        self.notice = Some(("Vernieuwd".into(), format!("{items} titels en {programs} programma's in de gids.")));
                    }
                    Ok(_) => {}
                    Err(error) => self.notice = Some(("De zenders zijn opgehaald, de gids niet".into(), error.to_string())),
                }
                let result = self.reload();
                self.check(result);
            }
            Err(error) => match &mut self.add {
                Some(form) if is_new => form.error = Some(error.to_string()),
                _ => self.notice = Some(("Ophalen mislukt".into(), error.to_string())),
            },
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Open(item) if item.kind == Kind::Live => self.play(item, None, false),
            Action::Open(item) => self.open_detail(item),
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
            Action::Update(update) => self.install_update(update),
            Action::HideUpdate => self.update_hidden = true,
        }
    }

    fn choose(&mut self, setting: &str, id: i64) {
        let result = self.db.set_setting(setting, id).and_then(|()| self.reload());
        self.check(result);
    }

    fn import(&mut self, mut playlist: Playlist) {
        self.busy = Some("Zenders en gids ophalen…".into());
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

    fn open_detail(&mut self, item: Item) {
        let result = self.db.resume_position(self.profile, &item.key);
        let resume = self.check(result);
        let busy = item.remote_id.is_some();
        if let (true, Some(playlist)) = (busy, self.playlist.clone()) {
            let item = item.clone();
            self.spawn(move || {
                let result = if item.kind == Kind::Series {
                    xtream::episodes(&playlist, &item).map(|episodes| (episodes, None))
                } else {
                    xtream::movie_description(&playlist, item.remote_id.as_deref().unwrap_or_default()).map(|text| (vec![], text))
                };
                Message::Details { key: item.key, result }
            });
        }
        self.detail = Some(Detail { item, episodes: vec![], resume, busy, error: None });
    }

    fn play(&mut self, item: Item, parent: Option<Item>, from_start: bool) {
        let result = if from_start { Ok(0) } else { self.db.resume_position(self.profile, &item.key) };
        let start = self.check(result);
        let vlc = self.vlc.get_or_insert_with(|| {
            Vlc::load().inspect_err(|error| log::error!("{error:#}"))
        });
        self.player = Some(PlayerScreen::new(item, parent, start, vlc, &self.ctx));
    }

    fn save_progress(&mut self, position: i64, length: i64) {
        let Some(player) = &self.player else { return };
        let mut result = self.db.save_progress(self.profile, player.key(), position, length);
        if let Some(parent) = &player.parent {
            // Puts the series itself in "recent"; its episodes are not in the list.
            result = result.and_then(|()| self.db.save_progress(self.profile, &parent.key, 0, 0));
        }
        self.check(result);
        for list in self.lists.iter_mut().filter(|l| l.filter == Filter::Recent) {
            list.loaded = 0;
        }
    }

    fn close_player(&mut self) {
        if let Some((position, length)) = self.player.as_ref().and_then(PlayerScreen::progress) {
            self.save_progress(position, length);
        }
        self.player = None;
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
        } else if cfg!(target_os = "android") {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // ---- Screens ----

    fn navigation(&mut self, ui: &mut Ui, wide: bool) {
        let size = if wide { vec2(76.0, 64.0) } else { vec2(ui.available_width() / TABS.len() as f32, 60.0) };
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for (tab, label, glyph) in TABS {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let selected = self.tab == tab;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
            let color = if selected { ACCENT } else if response.hovered() { TEXT } else { MUTED };
            focus_ring(ui, &response);
            let painter = ui.painter();
            painter.text(rect.center() - vec2(0.0, 9.0), egui::Align2::CENTER_CENTER, glyph, FontId::new(20.0, FontFamily::Name("icons".into())), color);
            painter.text(rect.center() + vec2(0.0, 15.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(13.0), color);
            if response.clicked() {
                self.tab = tab;
                self.detail = None;
                self.add = None;
                // Decoded posters take a lot of memory; what is still visible is read again from the network cache.
                ui.ctx().forget_all_images();
            }
        }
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
                list.groups = self.db.groups(playlist, kind)?;
                if list.group.as_ref().is_some_and(|g| !list.groups.contains(g)) {
                    list.group = None;
                }
            }
            let query = Query { playlist, profile: self.profile, kind, search: &list.search, group: list.group.as_deref(), filter: list.filter };
            self.db.find(&query, offset, PAGE)
        })();
        list.loaded = self.version;
        let found = self.check(result);
        let list = &mut self.lists[index];
        list.at_end = found.len() < PAGE;
        list.items.truncate(offset);
        list.items.extend(found);
    }

    fn list_screen(&mut self, ui: &mut Ui, kind: Kind, actions: &mut Vec<Action>) {
        let index = kind as usize;
        self.load_list(index, kind, false);
        if kind == Kind::Live && now() - self.on_now_at > 30 {
            self.on_now_at = now();
            let result = self.playlist.as_ref().map_or(Ok(HashMap::new()), |p| self.db.on_now(p.id, now()));
            self.on_now = self.check(result);
        }
        let list = &mut self.lists[index];
        let mut changed = false;
        ui.horizontal(|ui| {
            let hint = match kind {
                Kind::Live => "Zoek een zender",
                Kind::Movie => "Zoek een film",
                _ => "Zoek een serie",
            };
            let group_width = (ui.available_width() * 0.4).min(260.0);
            let width = ui.available_width() - group_width - ui.spacing().item_spacing.x;
            changed |= ui.add_sized([width, 40.0], text_field(&mut list.search).hint_text(hint)).changed();
            ui.style_mut().spacing.interact_size.y = 40.0;
            egui::ComboBox::from_id_salt("group")
                .width(ui.available_width())
                .height(400.0)
                .truncate()
                .selected_text(list.group.as_deref().unwrap_or("Alle categorieën"))
                .show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut list.group, None, "Alle categorieën").changed();
                    for group in &list.groups {
                        changed |= ui.selectable_value(&mut list.group, Some(group.clone()), group).changed();
                    }
                });
        });
        ui.horizontal(|ui| {
            for (filter, label) in [(Filter::All, "Alles"), (Filter::Favorites, "Favorieten"), (Filter::Recent, "Recent")] {
                changed |= choice(ui, &mut list.filter, filter, label);
            }
        });
        ui.add_space(4.0);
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
        let (columns, height) = if kind == Kind::Live { (1, 60.0) } else { (((width / 170.0) as usize).max(2), 280.0) };
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut need_more = false;
        scroll.show_rows(ui, height, list.items.len().div_ceil(columns), |ui, rows| {
            need_more = rows.end * columns + PAGE / 4 > list.items.len() && !list.at_end;
            for row in rows {
                ui.horizontal(|ui| {
                    let cell = vec2(ui.available_width() / columns as f32, height);
                    for item in list.items.iter().skip(row * columns).take(columns) {
                        if kind == Kind::Live {
                            let on_now = item.tvg_id.as_ref().and_then(|id| self.on_now.get(&id.to_ascii_lowercase()));
                            self.channel_row(ui, cell, item, on_now, actions);
                        } else {
                            self.poster(ui, cell, item, actions);
                        }
                    }
                });
            }
        });
        if need_more {
            self.load_list(index, kind, true);
        }
    }

    fn empty_list(&self, ui: &mut Ui, index: usize, actions: &mut Vec<Action>) {
        let list = &self.lists[index];
        let text = if self.playlist.is_none() {
            "Nog geen afspeellijst. Voeg er een toe om te beginnen."
        } else if !list.search.trim().is_empty() {
            "Niets gevonden. Probeer een andere zoekterm of categorie."
        } else {
            match list.filter {
                Filter::Favorites => "Nog geen favorieten. Kies de ster bij een titel.",
                Filter::Recent => "Je hebt hier nog niets bekeken.",
                Filter::All => "Deze afspeellijst heeft hier niets.",
            }
        };
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(RichText::new(text).color(MUTED));
            if self.playlist.is_none() {
                ui.add_space(12.0);
                if primary_button(ui, "Afspeellijst toevoegen").clicked() {
                    actions.push(Action::OpenAddForm);
                }
            }
        });
    }

    fn channel_row(&self, ui: &mut Ui, size: Vec2, item: &Item, on_now: Option<&String>, actions: &mut Vec<Action>) {
        let (rect, response) = clickable(ui, size, &item.name);
        let logo = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(56.0, 44.0));
        if !picture(ui, logo, item.logo.as_deref(), false) {
            ui.painter().text(logo.center(), egui::Align2::CENTER_CENTER, icons::TV, FontId::new(20.0, FontFamily::Name("icons".into())), RAISED);
        }
        let text = Rect::from_min_max(pos2(logo.right() + 12.0, rect.top()), pos2(rect.right() - 52.0, rect.bottom()));
        let y = if on_now.is_some() { 9.0 } else { 19.0 };
        line(ui, text.translate(vec2(0.0, y)), &item.name, 16.0, TEXT);
        if let Some(title) = on_now {
            line(ui, text.translate(vec2(0.0, 32.0)), title, 13.0, MUTED);
        }
        self.star(ui, Rect::from_min_size(pos2(rect.right() - 50.0, rect.top() + 8.0), Vec2::splat(44.0)), &item.key, actions);
        if response.clicked() {
            actions.push(Action::Open(item.clone()));
        }
    }

    fn poster(&self, ui: &mut Ui, size: Vec2, item: &Item, actions: &mut Vec<Action>) {
        let (rect, response) = clickable(ui, size, &item.name);
        let image = Rect::from_min_max(rect.min + Vec2::splat(6.0), pos2(rect.right() - 6.0, rect.bottom() - 48.0));
        ui.painter().rect_filled(image, 6.0, SURFACE);
        if !picture(ui, image, item.logo.as_deref(), true) {
            ui.painter().text(image.center(), egui::Align2::CENTER_CENTER, icons::FILM, FontId::new(28.0, FontFamily::Name("icons".into())), RAISED);
        }
        let text = Rect::from_min_max(pos2(image.left() + 2.0, image.bottom() + 5.0), pos2(image.right(), rect.bottom()));
        let mut job = egui::text::LayoutJob::simple(item.name.clone(), FontId::proportional(14.0), TEXT, text.width());
        job.wrap.max_rows = 2;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(text.min, galley, TEXT);
        let star = Rect::from_min_size(pos2(image.right() - 40.0, image.top()), Vec2::splat(40.0));
        ui.painter().rect_filled(star, 6.0, Color32::from_black_alpha(110));
        self.star(ui, star, &item.key, actions);
        if response.clicked() {
            actions.push(Action::Open(item.clone()));
        }
    }

    fn star(&self, ui: &mut Ui, rect: Rect, key: &str, actions: &mut Vec<Action>) {
        let on = self.favorites.contains(key);
        let (color, label) = if on { (ACCENT, "Verwijderen uit favorieten") } else { (DIM, "Toevoegen aan favorieten") };
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(key), |ui| icon_button_colored(ui, icons::STAR, label, color).clicked())
            .inner;
        if clicked {
            actions.push(Action::Favorite(key.to_owned()));
        }
    }

    fn detail_screen(&self, ui: &mut Ui, detail: &Detail, actions: &mut Vec<Action>) {
        let item = &detail.item;
        let play = |item: &Item, parent, from_start| Action::Play { item: item.clone(), parent, from_start };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(140.0, 210.0), Sense::hover());
                ui.painter().rect_filled(rect, 6.0, SURFACE);
                if !picture(ui, rect, item.logo.as_deref(), true) {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icons::FILM, FontId::new(28.0, FontFamily::Name("icons".into())), RAISED);
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&item.name).text_style(TextStyle::Heading));
                    ui.label(RichText::new(&item.group).color(MUTED));
                    ui.add_space(8.0);
                    if !item.url.is_empty() {
                        if detail.resume > 0 && primary_button(ui, &format!("Verder kijken vanaf {}", clock(detail.resume))).clicked() {
                            actions.push(play(item, None, false));
                        }
                        let label = if detail.resume > 0 { "Vanaf het begin" } else { "Afspelen" };
                        let button = if detail.resume > 0 { ui.add(egui::Button::new(label).min_size(vec2(0.0, 40.0))) } else { primary_button(ui, label) };
                        if button.clicked() {
                            actions.push(play(item, None, true));
                        }
                    }
                    let rect = ui.allocate_space(Vec2::splat(44.0)).1;
                    self.star(ui, rect, &item.key, actions);
                });
            });
            ui.add_space(12.0);
            if let Some(text) = &item.description {
                ui.scope(|ui| {
                    ui.set_max_width(720.0);
                    ui.label(text);
                });
            }
            if detail.busy {
                ui.spinner();
            }
            if let Some(error) = &detail.error {
                ui.colored_label(ERROR, error);
            }
            ui.add_space(8.0);
            for episode in &detail.episodes {
                let (rect, response) = clickable(ui, vec2(ui.available_width(), 56.0), &episode.name);
                let text = rect.shrink2(vec2(12.0, 0.0));
                line(ui, text.translate(vec2(0.0, 8.0)), &episode.name, 16.0, TEXT);
                line(ui, text.translate(vec2(0.0, 31.0)), &episode.group, 13.0, MUTED);
                if response.clicked() {
                    actions.push(play(episode, Some(item.clone()), false));
                }
            }
        });
    }

    fn guide_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if self.guide.loaded != self.version {
            let selected = self.guide.channels.get(self.guide.selected).map(|c| c.key.clone());
            let result = self.playlist.as_ref().map_or(Ok(vec![]), |p| self.db.with_guide(p.id));
            let channels = self.check(result);
            let selected = channels.iter().position(|c| Some(&c.key) == selected.as_ref()).unwrap_or(0);
            self.guide = GuideState { channels, selected, day: self.guide.day, loaded: self.version, ..Default::default() };
        }
        let Some(channel) = self.guide.channels.get(self.guide.selected).cloned() else {
            ui.vertical_centered(|ui| {
                ui.add_space(48.0);
                ui.label(RichText::new("Geen programmagids. Voeg een afspeellijst met een gids toe, of vernieuw de lijst bij Beheer.").color(MUTED));
            });
            return;
        };
        let day = Local::now().date_naive() + chrono::Duration::days(self.guide.day);
        let wanted = Some((channel.key.clone(), day));
        if self.guide.shown != wanted {
            let id = channel.tvg_id.as_deref().unwrap_or_default();
            let playlist = self.playlist.as_ref().map_or(0, |p| p.id);
            let result = self.db.programs(playlist, id, midnight(day), midnight(day + Days::new(1)));
            self.guide.programs = self.check(result);
            self.guide.shown = wanted;
        }

        let guide = &mut self.guide;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(guide.day > -1, |ui| {
                if icon_button(ui, icons::LEFT, "Vorige dag").clicked() {
                    guide.day -= 1;
                }
            });
            let text = match guide.day {
                -1 => "Gisteren".into(),
                0 => "Vandaag".into(),
                1 => "Morgen".into(),
                _ => format!("{} {} {}", WEEKDAYS[day.weekday().num_days_from_monday() as usize], day.day(), MONTHS[day.month0() as usize]),
            };
            ui.add_sized([130.0, 40.0], egui::Label::new(RichText::new(text).size(18.0)));
            ui.add_enabled_ui(guide.day < 3, |ui| {
                if icon_button(ui, icons::RIGHT, "Volgende dag").clicked() {
                    guide.day += 1;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, "Kijk live").clicked() {
                    actions.push(Action::Open(channel.clone()));
                }
            });
        });
        let area = ui.available_rect_before_wrap();
        let split = area.left() + (area.width() * 0.38).min(300.0);
        let (left, right) = area.split_left_right_at_x(split);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical().id_salt("channels").auto_shrink(false).show_rows(ui, 52.0, guide.channels.len(), |ui, rows| {
                for i in rows {
                    let name = &guide.channels[i].name;
                    let (rect, response) = clickable(ui, vec2(ui.available_width(), 52.0), name);
                    if i == guide.selected {
                        ui.painter().rect_filled(rect, 6.0, RAISED);
                    }
                    line(ui, rect.shrink2(vec2(10.0, 0.0)).translate(vec2(0.0, 15.0)), name, 15.0, TEXT);
                    if response.clicked() {
                        guide.selected = i;
                    }
                }
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right.with_min_x(right.left() + 12.0)), |ui| {
            // A new salt per channel and day starts at the top again.
            egui::ScrollArea::vertical().id_salt((&channel.key, day)).auto_shrink(false).show(ui, |ui| {
                if guide.programs.is_empty() {
                    ui.label(RichText::new("Geen programma's voor deze dag.").color(MUTED));
                }
                let now = now();
                for p in &guide.programs {
                    let is_now = p.start <= now && now < p.end;
                    let time = |t| Local.timestamp_opt(t, 0).single().map_or(String::new(), |t| t.format("%H:%M").to_string());
                    let label = format!("{} – {}{}", time(p.start), time(p.end), if is_now { ", nu" } else { "" });
                    ui.label(RichText::new(label).size(13.0).color(if is_now { ACCENT } else { MUTED }));
                    let title = ui.label(RichText::new(&p.title).size(16.0).color(if is_now { ACCENT } else { TEXT }));
                    if is_now && guide.day == 0 && ui.memory(|m| m.data.get_temp::<bool>(title.id.with(&channel.key)).is_none()) {
                        ui.memory_mut(|m| m.data.insert_temp(title.id.with(&channel.key), true));
                        title.scroll_to_me(Some(Align::Center));
                    }
                    if !p.description.is_empty() {
                        ui.label(RichText::new(&p.description).size(13.0).color(MUTED));
                    }
                    ui.add_space(12.0);
                }
            });
        });
    }

    fn manage_screen(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(720.0));
            ui.heading("Afspeellijsten");
            for p in &self.playlists {
                let active = self.playlist.as_ref().is_some_and(|a| a.id == p.id);
                let kind = if p.is_xtream { "Xtream Codes" } else { "M3U" };
                let date = Local.timestamp_opt(p.refreshed, 0).single().map_or(String::new(), |t| t.format("%d-%m-%Y %H:%M").to_string());
                let chosen = manage_row(ui, &p.name, &format!("{kind}, vernieuwd op {date}"), active, |ui| {
                    if icon_button(ui, icons::TRASH, "Afspeellijst verwijderen").clicked() {
                        actions.push(Action::Ask(Question::DeletePlaylist(p.clone())));
                    }
                    if icon_button(ui, icons::REFRESH, "Afspeellijst vernieuwen").clicked() && self.busy.is_none() {
                        actions.push(Action::Import(p.clone()));
                    }
                }, Action::UsePlaylist(p.id));
                actions.extend(chosen);
            }
            if let Some(text) = &self.busy {
                busy_line(ui, text);
            }
            ui.add_space(4.0);
            if primary_button(ui, "Afspeellijst toevoegen").clicked() {
                actions.push(Action::OpenAddForm);
            }

            ui.add_space(28.0);
            ui.heading("Profielen");
            ui.label(RichText::new("Elk profiel heeft eigen favorieten en kijkvoortgang.").color(MUTED));
            for p in &self.profiles {
                let chosen = manage_row(ui, &p.name, "", p.id == self.profile, |ui| {
                    if icon_button(ui, icons::TRASH, "Profiel verwijderen").clicked() {
                        actions.push(Action::Ask(Question::DeleteProfile(p.clone())));
                    }
                }, Action::UseProfile(p.id));
                actions.extend(chosen);
            }
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 160.0).min(320.0);
                let field = ui.add_sized([width, 40.0], text_field(&mut self.new_profile).hint_text("Naam van nieuw profiel"));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let add = ui.add(egui::Button::new("Profiel toevoegen").min_size(vec2(0.0, 40.0))).clicked();
                if (enter || add) && !self.new_profile.trim().is_empty() {
                    actions.push(Action::AddProfile(std::mem::take(&mut self.new_profile).trim().to_owned()));
                }
            });
            self.update_section(ui, actions);
        });
    }

    fn update_section(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(28.0);
        ui.heading("Versie");
        let text = match &self.update {
            UpdateState::Checking => "Zoeken naar een nieuwe versie…".into(),
            UpdateState::Current => "Je hebt de nieuwste versie.".into(),
            UpdateState::Available(update) => format!("Versie {} is beschikbaar.", update.version),
            UpdateState::Installing => "Nieuwe versie downloaden. De app start daarna opnieuw.".into(),
            UpdateState::Failed(error) => error.clone(),
        };
        ui.label(RichText::new(format!("Mijn IPTV {}. {text}", update::VERSION)).color(MUTED));
        match &self.update {
            UpdateState::Checking | UpdateState::Installing => {
                ui.spinner();
            }
            UpdateState::Available(update) => {
                if primary_button(ui, "Bijwerken").clicked() {
                    actions.push(Action::Update(update.clone()));
                }
            }
            UpdateState::Current | UpdateState::Failed(_) => {
                if ui.add(egui::Button::new("Zoeken naar updates").min_size(vec2(0.0, 40.0))).clicked() {
                    actions.push(Action::CheckUpdate);
                }
            }
        }
        ui.add_space(24.0);
    }

    /// Shown above every list while an update is waiting.
    fn update_bar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let UpdateState::Available(update) = &self.update else { return };
        egui::Frame::new().fill(SURFACE).corner_radius(6.0).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, "Bijwerken").clicked() {
                    actions.push(Action::Update(update.clone()));
                }
                if ui.add(egui::Button::new("Later").fill(RAISED).min_size(vec2(0.0, 40.0))).clicked() {
                    actions.push(Action::HideUpdate);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(format!("Nieuwe versie {}", update.version)).truncate());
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
            ui.heading("Afspeellijst toevoegen");
            ui.horizontal_wrapped(|ui| {
                for (source, label) in [(Source::Url, "M3U-adres"), (Source::File, "M3U-bestand"), (Source::Xtream, "Xtream Codes")] {
                    if choice(ui, &mut form.source, source, label) {
                        form.error = None;
                    }
                }
            });
            match form.source {
                Source::Url => field(ui, "Adres van de afspeellijst", &mut form.address, false),
                Source::File => file_choice(ui, form, sender),
                Source::Xtream => {
                    field(ui, "Serveradres, met poort", &mut form.address, false);
                    field(ui, "Gebruikersnaam", &mut form.username, false);
                    field(ui, "Wachtwoord", &mut form.password, true);
                }
            }
            field(ui, "Naam (mag leeg blijven)", &mut form.name, false);
            field(ui, "Adres van de programmagids, XMLTV (mag leeg blijven)", &mut form.epg, false);
            if let Some(error) = &form.error {
                ui.add_space(8.0);
                ui.colored_label(ERROR, error);
            }
            ui.add_space(16.0);
            if let Some(text) = &self.busy {
                busy_line(ui, text);
            } else if primary_button(ui, "Toevoegen").clicked() {
                match new_playlist(form) {
                    Ok(playlist) => {
                        form.error = None;
                        actions.push(Action::Import(playlist));
                    }
                    Err(error) => form.error = Some(error.to_string()),
                }
            }
            // Room to scroll the last fields above an on-screen keyboard.
            ui.add_space(if cfg!(target_os = "android") { 320.0 } else { 24.0 });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some((title, text)) = &self.notice {
            let modal = egui::Modal::new(egui::Id::unique("notice")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.heading(title);
                ui.label(text);
                ui.add_space(12.0);
                primary_button(ui, "Oké").clicked()
            });
            if modal.inner || modal.should_close() {
                self.notice = None;
            }
        }
        if let Some(question) = &self.question {
            let (title, text) = match question {
                Question::DeletePlaylist(p) => {
                    ("Afspeellijst verwijderen?", format!("{} verdwijnt, met de favorieten en kijkvoortgang van alle profielen.", p.name))
                }
                Question::DeleteProfile(p) => ("Profiel verwijderen?", format!("De favorieten en kijkvoortgang van {} verdwijnen.", p.name)),
            };
            let modal = egui::Modal::new(egui::Id::unique("question")).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.heading(title);
                ui.label(text);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let cancel = ui.add(egui::Button::new("Annuleren").fill(RAISED).min_size(vec2(0.0, 40.0))).clicked();
                    (primary_button(ui, "Verwijderen").clicked(), cancel)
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
            Some(Question::DeleteProfile(_)) if self.profiles.len() == 1 => anyhow::bail!("Er moet minstens één profiel zijn."),
            Some(Question::DeleteProfile(p)) => self.db.delete_profile(p.id)?,
            None => {}
        }
        self.reload()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_messages();
        let ctx = ui.ctx().clone();
        if let Some(player) = &mut self.player {
            let Some(vlc) = &self.vlc else { return };
            for outcome in player.ui(ui, vlc) {
                match outcome {
                    Outcome::Save(position, length) => self.save_progress(position, length),
                    Outcome::Close => {
                        self.close_player();
                        break;
                    }
                }
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack))
            || (!ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            self.go_back();
        }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BACKGROUND).inner_margin(platform::insets(&ctx))).show(ui, |ui| {
            let wide = ui.available_width() > 700.0;
            let frame = egui::Frame::new().fill(SURFACE);
            if wide {
                egui::Panel::left("nav").frame(frame).resizable(false).exact_size(76.0).show_separator_line(false).show(ui, |ui| {
                    ui.vertical(|ui| self.navigation(ui, true));
                });
            } else {
                egui::Panel::bottom("nav").frame(frame).resizable(false).exact_size(60.0).show_separator_line(false).show(ui, |ui| {
                    ui.horizontal(|ui| self.navigation(ui, false));
                });
            }
            let margin = if wide { 20 } else { 12 };
            egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { bottom: 0, ..egui::Margin::same(margin) })).show(ui, |ui| {
                let mut actions = vec![];
                if (self.add.is_some() || self.detail.is_some()) && icon_button(ui, icons::BACK, "Terug").clicked() {
                    self.go_back();
                    return;
                }
                if self.add.is_some() {
                    self.add_screen(ui, &mut actions);
                } else if let Some(detail) = &self.detail {
                    self.detail_screen(ui, detail, &mut actions);
                } else {
                    if !self.update_hidden && self.tab != Tab::Manage {
                        self.update_bar(ui, &mut actions);
                    }
                    match self.tab {
                        Tab::List(kind) => self.list_screen(ui, kind, &mut actions),
                        Tab::Guide => self.guide_screen(ui, &mut actions),
                        Tab::Manage => self.manage_screen(ui, &mut actions),
                    }
                }
                for action in actions {
                    self.act(action);
                    ui.ctx().request_repaint();
                }
            });
        });
        self.dialogs(&ctx);
        // Keeps "now on" and the guide current.
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
    }

    /// Called on exit, and on Android whenever the app goes to the background.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if let Some((position, length)) = self.player.as_ref().and_then(PlayerScreen::progress) {
            self.save_progress(position, length);
        }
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
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect.shrink(1.0), 6.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
    }
}

fn line(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(rect.min, galley, color);
}

/// Draws a picture from the internet; false while there is none (yet).
fn picture(ui: &Ui, rect: Rect, url: Option<&str>, fill: bool) -> bool {
    let Some(url) = url else { return false };
    let loaded = ui.ctx().try_load_texture(url, egui::TextureOptions::LINEAR, egui::SizeHint::default());
    let Ok(egui::load::TexturePoll::Ready { texture }) = loaded else { return false };
    let scale = rect.size() / texture.size;
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let (area, uv) = if fill {
        let shown = scale / scale.max_elem();
        (rect, Rect::from_center_size(full.center(), shown))
    } else {
        (Rect::from_center_size(rect.center(), texture.size * scale.min_elem()), full)
    };
    ui.painter().add(egui::epaint::RectShape::filled(area, if fill { 6.0 } else { 0.0 }, Color32::WHITE).with_texture(texture.id, uv));
    true
}

fn dialog_frame() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).corner_radius(10.0).inner_margin(20.0)
}

fn primary_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).color(ON_ACCENT)).fill(ACCENT).min_size(vec2(0.0, 40.0)))
}

/// One of a few options next to each other. Returns whether it was just chosen.
fn choice<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, label: &str) -> bool {
    let selected = *current == value;
    let (fill, color) = if selected { (ACCENT, ON_ACCENT) } else { (SURFACE, TEXT) };
    let response = ui.add(egui::Button::new(RichText::new(label).color(color)).fill(fill).min_size(vec2(0.0, 36.0)));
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

fn field(ui: &mut Ui, label: &str, text: &mut String, password: bool) {
    ui.add_space(8.0);
    let label = ui.label(label);
    ui.horizontal(|ui| {
        #[cfg(target_os = "android")]
        let width = ui.available_width() - 96.0;
        #[cfg(not(target_os = "android"))]
        let width = ui.available_width();
        ui.add_sized([width, 40.0], text_field(text).password(password)).labelled_by(label.id);
        // Android has no paste menu for this kind of interface.
        #[cfg(target_os = "android")]
        if ui.add(egui::Button::new("Plakken").min_size(vec2(0.0, 40.0))).clicked()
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
        if ui.add(egui::Button::new("Bestand kiezen").min_size(vec2(0.0, 40.0))).clicked() {
            let (sender, ctx) = (sender.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                if let Some(path) = rfd::FileDialog::new().add_filter("Afspeellijst", &["m3u", "m3u8"]).pick_file() {
                    let _ = sender.send(Message::PickedFile(path));
                    ctx.request_repaint();
                }
            });
        }
        let name = form.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy());
        ui.label(name.as_deref().unwrap_or("Nog geen bestand gekozen"));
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
        ui.label("Zet het bestand via USB in de map Android/data/nl.mijniptv.app/files. Het verschijnt dan hier.");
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
            ui.label(RichText::new("Actief").color(ACCENT));
        } else if ui.add(egui::Button::new("Gebruik").min_size(vec2(0.0, 36.0))).clicked() {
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
        let Some(file) = &form.file else { anyhow::bail!("Kies eerst een bestand.") };
        name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        playlist.source = file.to_string_lossy().into_owned();
    } else {
        playlist.source = import::normalize_url(&form.address)?;
        if let Some(host) = url::Url::parse(&playlist.source)?.host_str() {
            name = host.to_owned();
        }
    }
    if playlist.is_xtream {
        if form.username.trim().is_empty() || form.password.is_empty() {
            anyhow::bail!("Vul je gebruikersnaam en wachtwoord in.");
        }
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
        v.window_fill = SURFACE;
        v.window_stroke = egui::Stroke::NONE;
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
            state.corner_radius = 6.into();
        }
        w.inactive.bg_fill = RAISED;
        w.hovered.fg_stroke.color = Color32::WHITE;
    });
}

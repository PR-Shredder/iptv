//! Kleine koppeling met libvlc 3. De bibliotheek wordt bij het afspelen geladen, dus bouwen kan zonder VLC.

use crate::enhance::{Enhancer, Wanted};
use anyhow::{Context, Result, bail};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

type Ptr = *mut c_void;

macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* _library: Library }
        impl Api {
            /// The signatures below must match libvlc 3.
            unsafe fn load(library: Library) -> Result<Self> {
                unsafe { Ok(Self { $($name: *library.get(concat!("libvlc_", stringify!($name)))?,)* _library: library }) }
            }
        }
    };
}

api! {
    new(c_int, *const *const c_char) -> Ptr;
    set_user_agent(Ptr, *const c_char, *const c_char);
    media_new_location(Ptr, *const c_char) -> Ptr;
    media_add_option(Ptr, *const c_char);
    media_release(Ptr);
    media_tracks_get(Ptr, *mut *mut *mut Track) -> c_uint;
    media_tracks_release(*mut *mut Track, c_uint);
    media_player_new_from_media(Ptr) -> Ptr;
    media_player_get_media(Ptr) -> Ptr;
    media_player_release(Ptr);
    media_player_play(Ptr) -> c_int;
    media_player_set_pause(Ptr, c_int);
    media_player_stop(Ptr);
    media_player_get_state(Ptr) -> c_int;
    media_player_get_time(Ptr) -> i64;
    media_player_set_time(Ptr, i64);
    media_player_get_length(Ptr) -> i64;
    media_player_new(Ptr) -> Ptr;
    media_player_get_full_chapter_descriptions(Ptr, c_int, *mut *mut *mut Chapter) -> c_int;
    chapter_descriptions_release(*mut *mut Chapter, c_uint);
    audio_get_volume(Ptr) -> c_int;
    audio_set_volume(Ptr, c_int) -> c_int;
    audio_output_device_enum(Ptr) -> *mut Device;
    audio_output_device_list_release(*mut Device);
    audio_output_device_set(Ptr, *const c_char, *const c_char);
    audio_get_track_description(Ptr) -> *mut Choice;
    audio_get_track(Ptr) -> c_int;
    audio_set_track(Ptr, c_int) -> c_int;
    video_get_spu_description(Ptr) -> *mut Choice;
    video_get_spu(Ptr) -> c_int;
    video_set_spu(Ptr, c_int) -> c_int;
    track_description_list_release(*mut Choice);
    video_set_callbacks(Ptr, Lock, Option<Unlock>, Display, Ptr);
    video_set_format_callbacks(Ptr, Setup, Option<Cleanup>);
}

/// Parts of libvlccore, for what libvlc 3 itself does not offer: recording.
struct Core {
    list_children: unsafe extern "C" fn(Ptr) -> *mut List,
    list_release: unsafe extern "C" fn(*mut List),
    create: unsafe extern "C" fn(Ptr, *const c_char, c_int) -> c_int,
    set: unsafe extern "C" fn(Ptr, *const c_char, c_int, Value) -> c_int,
    get: unsafe extern "C" fn(Ptr, *const c_char, c_int, *mut Value) -> c_int,
    _library: Library,
}

impl Core {
    unsafe fn load(library: Library) -> Result<Self> {
        unsafe {
            Ok(Self {
                list_children: *library.get("vlc_list_children")?,
                list_release: *library.get("vlc_list_release")?,
                create: *library.get("var_Create")?,
                set: *library.get("var_SetChecked")?,
                get: *library.get("var_GetChecked")?,
                _library: library,
            })
        }
    }
}

/// `vlc_value_t`
#[repr(C)]
#[derive(Clone, Copy)]
union Value {
    integer: i64,
    boolean: bool,
    pointer: Ptr,
}

/// `vlc_list_t`
#[repr(C)]
struct List {
    _type: c_int,
    count: c_int,
    values: *mut Value,
}

const BOOL: c_int = 0x20;
const STRING: c_int = 0x40;

type Lock = unsafe extern "C" fn(Ptr, *mut Ptr) -> Ptr;
type Unlock = unsafe extern "C" fn(Ptr, Ptr, *const Ptr);
type Display = unsafe extern "C" fn(Ptr, Ptr);
type Setup = unsafe extern "C" fn(*mut Ptr, *mut c_char, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_uint;
type Cleanup = unsafe extern "C" fn(Ptr);

#[repr(C)]
struct Track {
    codec: u32,
    original_fourcc: u32,
    id: c_int,
    kind: c_int,
    profile: c_int,
    level: c_int,
    video: *const VideoTrack,
    // More fields follow; they are not used here.
}

#[repr(C)]
struct VideoTrack {
    height: c_uint,
    width: c_uint,
    sar_num: c_uint,
    sar_den: c_uint,
}

#[repr(C)]
struct Chapter {
    start: i64,
    length: i64,
    name: *const c_char,
}

/// One entry of a linked list of speakers, headphones and screens with sound.
#[repr(C)]
struct Device {
    next: *mut Device,
    id: *const c_char,
    name: *const c_char,
}

/// One entry of a linked list of sound or subtitle tracks.
#[repr(C)]
struct Choice {
    id: c_int,
    name: *const c_char,
    next: *mut Choice,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tracks {
    Audio,
    Subtitles,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
}

pub struct Vlc {
    api: &'static Api,
    /// Missing when this VLC can't record.
    core: Option<&'static Core>,
    instance: Ptr,
    direct: bool,
}

// libvlc is thread-safe.
unsafe impl Send for Vlc {}
unsafe impl Sync for Vlc {}

impl Vlc {
    /// Never unloaded: libvlc's own threads and plugins may outlive a player.
    /// With `direct`, a receiver or soundbar gets Dolby and DTS as they are in the stream.
    pub fn load(direct: bool) -> Result<&'static Self> {
        static LOADED: Mutex<(Option<&Api>, [Option<&Vlc>; 2])> = Mutex::new((None, [None; 2]));
        let mut loaded = LOADED.lock().unwrap();
        if let Some(vlc) = loaded.1[direct as usize] {
            return Ok(vlc);
        }
        unsafe {
            let api = match loaded.0 {
                Some(api) => api,
                None => {
                    let library = open_library().map_err(|error| {
                        log::error!("libvlc: {error:#}");
                        // On Windows a missing folder has its own message; the rest is technical.
                        if error.is::<libloading::Error>() {
                            error.context(t!("The video library (libvlc) could not be loaded.", "De videobibliotheek (libvlc) kon niet worden geladen."))
                        } else {
                            error
                        }
                    })?;
                    Box::leak(Box::new(Api::load(library).context(t!("This version of libvlc is not supported.", "Deze versie van libvlc wordt niet ondersteund."))?))
                }
            };
            loaded.0 = Some(api);
            static CORE: std::sync::OnceLock<Option<Core>> = std::sync::OnceLock::new();
            let core = CORE.get_or_init(|| open_core().and_then(|library| Core::load(library)).inspect_err(|error| log::warn!("no recording: {error:#}")).ok()).as_ref();
            let mut args = vec![c"--quiet", c"--no-video-title-show", c"--network-caching=1500"];
            let normal = args.len();
            if direct {
                args.push(c"--spdif");
                if cfg!(windows) {
                    // Dolby TrueHD and DTS-HD too.
                    args.push(c"--mmdevice-passthrough=2");
                }
            }
            let new = |args: &[&CStr]| {
                let args: Vec<_> = args.iter().map(|a| a.as_ptr()).collect();
                (api.new)(args.len() as c_int, args.as_ptr())
            };
            let mut instance = new(&args);
            if instance.is_null() && direct {
                log::warn!("no direct sound");
                instance = new(&args[..normal]);
            }
            if instance.is_null() {
                bail!(t!("The video library (libvlc) could not start.", "De videobibliotheek (libvlc) kon niet starten."));
            }
            (api.set_user_agent)(instance, c"PulseTv".as_ptr(), concat!("PulseTv/", env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast());
            let vlc = Box::leak(Box::new(Self { api, core, instance, direct }));
            loaded.1[direct as usize] = Some(vlc);
            Ok(vlc)
        }
    }

    /// Where the sound can go: id and name.
    pub fn sound_devices(&self) -> Vec<(String, String)> {
        unsafe {
            let player = (self.api.media_player_new)(self.instance);
            if player.is_null() {
                return vec![];
            }
            let devices = self.devices_of(player);
            (self.api.media_player_release)(player);
            devices
        }
    }

    unsafe fn devices_of(&self, player: Ptr) -> Vec<(String, String)> {
        let mut found = vec![];
        unsafe {
            let first = (self.api.audio_output_device_enum)(player);
            let mut next = first;
            while let Some(device) = next.as_ref() {
                let [id, name] = [device.id, device.name].map(|text| if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() });
                // The one without an id is the default, which the app offers itself.
                if !id.is_empty() && !name.is_empty() {
                    found.push((id, name));
                }
                next = device.next;
            }
            if !first.is_null() {
                (self.api.audio_output_device_list_release)(first);
            }
        }
        found
    }

    /// Copies the stream as it is to a .ts file, which stays playable when it is cut off.
    pub fn save(&'static self, url: &str, file: &std::path::Path) -> Result<Saver> {
        // In a quoted part of VLC's stream output these three need a backslash.
        let path = file.to_string_lossy().replace('\\', r"\\").replace('\'', r"\'").replace('"', r#"\""#);
        let output = CString::new(format!(":sout=#std{{access=file,mux=ts,dst='{path}'}}"))?;
        let url = CString::new(url)?;
        unsafe {
            let api = self.api;
            let media = (api.media_new_location)(self.instance, url.as_ptr());
            for option in [output.as_c_str(), c":sout-all"] {
                (api.media_add_option)(media, option.as_ptr());
            }
            let player = (api.media_player_new_from_media)(media);
            (api.media_release)(media);
            (api.media_player_play)(player);
            Ok(Saver { vlc: self, player })
        }
    }

    fn state_of(&self, player: Ptr) -> State {
        match unsafe { (self.api.media_player_get_state)(player) } {
            3 => State::Playing,
            4 => State::Paused,
            5 | 6 => State::Ended,
            7 => State::Failed,
            _ => State::Loading,
        }
    }

    /// `on_frame` is called from a VLC thread for every new picture.
    pub fn play(&'static self, url: &str, start_ms: i64, device: &str, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Player> {
        let url = CString::new(url)?;
        let screen = Box::into_raw(Box::new(Screen {
            back: vec![],
            size: [0; 2],
            enhancer: Enhancer::default(),
            front: Arc::default(),
            on_frame: Box::new(on_frame),
        }));
        unsafe {
            let api = self.api;
            let front = (*screen).front.clone();
            let media = (api.media_new_location)(self.instance, url.as_ptr());
            if start_ms > 0 {
                let option = CString::new(format!(":start-time={}", start_ms / 1000))?;
                (api.media_add_option)(media, option.as_ptr());
            }
            let player = (api.media_player_new_from_media)(media);
            (api.media_release)(media);
            (api.video_set_callbacks)(player, lock, None, display, screen.cast());
            (api.video_set_format_callbacks)(player, setup, None);
            let started = Player { vlc: self, player, screen, front, has_recorded: Default::default() };
            started.set_sound_device(device);
            (api.media_player_play)(player);
            Ok(started)
        }
    }
}

/// Writes a stream to a file without showing it, until it is dropped.
pub struct Saver {
    vlc: &'static Vlc,
    player: Ptr,
}

// libvlc is thread-safe.
unsafe impl Send for Saver {}

impl Saver {
    pub fn state(&self) -> State {
        self.vlc.state_of(self.player)
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        unsafe {
            (self.vlc.api.media_player_stop)(self.player);
            (self.vlc.api.media_player_release)(self.player);
        }
    }
}

#[cfg(windows)]
unsafe fn open_library() -> Result<Library> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as WindowsLibrary};
    let mut path = std::env::current_exe()?.with_file_name("libvlc").join("libvlc.dll");
    if !path.exists() {
        // A loose mijn-iptv.exe can use the VLC of an installed PulseTv, see windows/setup.nsi.
        path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\PulseTv\libvlc\libvlc.dll");
    }
    if !path.exists() {
        bail!(t!(
            "This file can't play video on its own. Close the app, then download and run PulseTv-setup.exe from pulsetv.ondaylit.nl. Your playlists stay.",
            "Dit bestand kan zelf geen video afspelen. Sluit de app en download en start PulseTv-setup.exe van pulsetv.ondaylit.nl. Je afspeellijsten blijven staan."
        ));
    }
    // The flag makes Windows look for libvlccore.dll next to libvlc.dll.
    Ok(unsafe { WindowsLibrary::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH)? }.into())
}

/// libvlccore, which libvlc brought along.
unsafe fn open_core() -> Result<Library> {
    #[cfg(windows)]
    return Ok(libloading::os::windows::Library::open_already_loaded("libvlccore.dll")?.into());
    #[cfg(target_os = "android")]
    return Ok(unsafe { Library::new("libvlc.so")? });
    #[cfg(target_os = "macos")]
    return Ok(libloading::os::unix::Library::this().into());
    #[cfg(not(any(windows, target_os = "android", target_os = "macos")))]
    Ok(unsafe { Library::new("libvlccore.so.9")? })
}

#[cfg(target_os = "android")]
unsafe fn open_library() -> Result<Library> {
    unsafe {
        let library = Library::new("libvlc.so")?;
        // Normally called by System.loadLibrary in Java.
        let on_load: libloading::Symbol<unsafe extern "C" fn(Ptr, Ptr) -> c_int> = library.get("JNI_OnLoad")?;
        on_load(crate::platform::java_vm(), null_mut());
        Ok(library)
    }
}

#[cfg(target_os = "macos")]
unsafe fn open_library() -> Result<Library> {
    use libloading::os::unix::{Library as UnixLibrary, RTLD_GLOBAL, RTLD_NOW};
    // Inside the app; tests and `cargo run` point to another copy.
    let dir = match std::env::var_os("MIJN_IPTV_VLC") {
        Some(dir) => dir.into(),
        None => std::env::current_exe()?.parent().and_then(|p| p.parent()).context("app")?.join("Resources/libvlc"),
    };
    unsafe {
        // Runs once, before VLC starts any thread.
        std::env::set_var("VLC_PLUGIN_PATH", dir.join("plugins"));
        // libvlc finds its core by name, so that has to be in memory already.
        std::mem::forget(UnixLibrary::open(Some(dir.join("lib/libvlccore.dylib")), RTLD_NOW | RTLD_GLOBAL)?);
        Ok(UnixLibrary::open(Some(dir.join("lib/libvlc.dylib")), RTLD_NOW | RTLD_GLOBAL)?.into())
    }
}

#[cfg(not(any(windows, target_os = "android", target_os = "macos")))]
unsafe fn open_library() -> Result<Library> {
    Ok(unsafe { Library::new("libvlc.so.5")? })
}

/// The most recent picture as RGBA, taken by the interface.
#[derive(Default)]
struct Front {
    pixels: Vec<u8>,
    size: [usize; 2],
    /// Size in the stream, before the graphics card enlarged it.
    source: [usize; 2],
    is_new: bool,
    wanted: Wanted,
}

/// Owned by VLC's video thread while playing. VLC handles one picture at a time: lock, fill, display.
struct Screen {
    back: Vec<u8>,
    size: [usize; 2],
    enhancer: Enhancer,
    front: Arc<Mutex<Front>>,
    on_frame: Box<dyn Fn() + Send + Sync>,
}

unsafe extern "C" fn setup(
    opaque: *mut Ptr, chroma: *mut c_char, width: *mut c_uint, height: *mut c_uint, pitches: *mut c_uint, lines: *mut c_uint,
) -> c_uint {
    unsafe {
        let screen = &mut *(*opaque).cast::<Screen>();
        // VLC 3 passes the decoder's size, such as 1920x1090, and would stretch the picture to it. The real size is in
        // the same struct (video_format_t): width, height, x and y offset, visible width, visible height.
        if height == width.add(1) {
            let visible = [*width.add(4), *width.add(5)];
            if visible.iter().zip([*width, *height]).all(|(v, size)| *v > 0 && *v <= size && size - *v <= 128) {
                [*width, *height] = visible;
            }
        }
        // Every picture is copied by the processor; larger than Full HD is scaled down by VLC to keep that affordable.
        let scale = (1920.0 / *width as f64).min(1080.0 / *height as f64).min(1.0);
        *width = (*width as f64 * scale) as c_uint;
        *height = (*height as f64 * scale) as c_uint;
        std::ptr::copy_nonoverlapping(c"RGBA".as_ptr(), chroma, 4);
        *pitches = *width * 4;
        *lines = *height;
        screen.size = [*width as usize, *height as usize];
        1
    }
}

unsafe extern "C" fn lock(opaque: Ptr, planes: *mut Ptr) -> Ptr {
    unsafe {
        let screen = &mut *opaque.cast::<Screen>();
        // VLC's converters may write a little past the last line.
        screen.back.resize(screen.size[0] * screen.size[1] * 4 + 64, 0);
        *planes = screen.back.as_mut_ptr().cast();
        null_mut()
    }
}

unsafe extern "C" fn display(opaque: Ptr, _picture: Ptr) {
    let screen = unsafe { &mut *opaque.cast::<Screen>() };
    let wanted = screen.front.lock().unwrap().wanted;
    let size = screen.enhancer.run(&mut screen.back, screen.size, wanted);
    {
        let mut front = screen.front.lock().unwrap();
        std::mem::swap(&mut front.pixels, &mut screen.back);
        front.size = size;
        front.source = screen.size;
        front.is_new = true;
    }
    (screen.on_frame)();
}

pub struct Player {
    vlc: &'static Vlc,
    player: Ptr,
    screen: *mut Screen,
    front: Arc<Mutex<Front>>,
    has_recorded: std::cell::Cell<bool>,
}

impl Player {
    /// For the pictures from now on.
    pub fn enhance(&self, wanted: Wanted) {
        self.front.lock().unwrap().wanted = wanted;
    }

    /// Hands the newest picture to `show`, if there is one that was not shown before: its size in the stream, its size now and its pixels.
    pub fn take_frame(&self, show: impl FnOnce([usize; 2], [usize; 2], &[u8])) {
        let mut front = self.front.lock().unwrap();
        if std::mem::take(&mut front.is_new) {
            show(front.source, front.size, &front.pixels[..front.size[0] * front.size[1] * 4]);
        }
    }

    pub fn state(&self) -> State {
        self.vlc.state_of(self.player)
    }

    /// The part of VLC that reads the stream, as long as `work` runs.
    fn with_input<T>(&self, work: impl FnOnce(&Core, Ptr, bool) -> T) -> Option<T> {
        let core = self.vlc.core?;
        unsafe {
            let list = (core.list_children)(self.player);
            let children = list.as_ref().filter(|l| l.count > 0).map_or(&[][..], |l| std::slice::from_raw_parts(l.values, l.count as usize));
            let found = children.iter().find_map(|child| {
                // Only the input has this variable.
                let mut on = Value { integer: 0 };
                ((core.get)(child.pointer, c"record".as_ptr(), BOOL, &mut on) == 0).then_some((child.pointer, on.boolean))
            });
            let result = found.map(|(input, on)| work(core, input, on));
            if !list.is_null() {
                (core.list_release)(list);
            }
            result
        }
    }

    pub fn can_record(&self) -> bool {
        self.vlc.core.is_some()
    }

    pub fn is_recording(&self) -> bool {
        self.with_input(|_, _, on| on).unwrap_or(false)
    }

    /// Also writes what plays from now on to a file in this folder, without a second connection.
    pub fn record(&self, dir: &std::path::Path) -> bool {
        let Ok(path) = CString::new(dir.to_string_lossy().as_bytes()) else { return false };
        let started = self.with_input(|core, input, _| unsafe {
            let name = c"input-record-path".as_ptr();
            (core.create)(input, name, STRING);
            (core.set)(input, name, STRING, Value { pointer: path.as_ptr().cast_mut().cast() }) == 0
                && (core.set)(input, c"record".as_ptr(), BOOL, Value { boolean: true }) == 0
        });
        self.has_recorded.set(true);
        started.unwrap_or(false)
    }

    pub fn stop_recording(&self) {
        self.with_input(|core, input, _| unsafe { (core.set)(input, c"record".as_ptr(), BOOL, Value { integer: 0 }) });
    }

    pub fn set_paused(&self, paused: bool) {
        unsafe { (self.vlc.api.media_player_set_pause)(self.player, paused as c_int) }
    }

    pub fn time(&self) -> i64 {
        unsafe { (self.vlc.api.media_player_get_time)(self.player) }.max(0)
    }

    pub fn seek(&self, ms: i64) {
        unsafe { (self.vlc.api.media_player_set_time)(self.player, ms) }
    }

    /// 0 for live streams.
    pub fn length(&self) -> i64 {
        unsafe { (self.vlc.api.media_player_get_length)(self.player) }.max(0)
    }

    /// Id and name of every track the stream has now; a live stream can add some later.
    pub fn tracks(&self, kind: Tracks) -> Vec<(i32, String)> {
        let api = &self.vlc.api;
        let mut found: Vec<(i32, String)> = vec![];
        unsafe {
            let first = match kind {
                Tracks::Audio => (api.audio_get_track_description)(self.player),
                Tracks::Subtitles => (api.video_get_spu_description)(self.player),
            };
            let mut next = first;
            while let Some(track) = next.as_ref() {
                // VLC lists "off" as track -1.
                if track.id >= 0 {
                    let name = if track.name.is_null() { "".into() } else { CStr::from_ptr(track.name).to_string_lossy() };
                    let name = track_name(&name, found.len() + 1);
                    let same = found.iter().filter(|(_, n)| *n == name || n.starts_with(&format!("{name} #"))).count();
                    found.push((track.id, if same > 0 { format!("{name} #{}", same + 1) } else { name }));
                }
                next = track.next;
            }
            if !first.is_null() {
                (api.track_description_list_release)(first);
            }
        }
        found
    }

    /// Id and name.
    pub fn sound_devices(&self) -> Vec<(String, String)> {
        unsafe { self.vlc.devices_of(self.player) }
    }

    /// Empty for the default. A device that is no longer there is ignored.
    pub fn set_sound_device(&self, id: &str) {
        // On Android direct sound is a device, not a setting.
        let id = if cfg!(target_os = "android") && self.vlc.direct { "encoded" } else { id };
        if !id.is_empty() && !cfg!(target_os = "android") && !self.sound_devices().iter().any(|d| d.0 == id) {
            return;
        }
        if let Ok(id) = CString::new(id)
            && (!id.is_empty() || unsafe { (self.vlc.api.media_player_get_state)(self.player) } == 3)
        {
            unsafe { (self.vlc.api.audio_output_device_set)(self.player, std::ptr::null(), id.as_ptr()) }
        }
    }

    /// From 0 to 100, or -1 while there is no sound yet.
    pub fn volume(&self) -> i32 {
        unsafe { (self.vlc.api.audio_get_volume)(self.player) }
    }

    pub fn set_volume(&self, volume: i32) {
        unsafe { (self.vlc.api.audio_set_volume)(self.player, volume) };
    }

    /// Start, end and name of the chapters in the file, if it has any.
    pub fn chapters(&self) -> Vec<(i64, i64, String)> {
        unsafe {
            let mut list = null_mut();
            let count = (self.vlc.api.media_player_get_full_chapter_descriptions)(self.player, -1, &mut list);
            if count <= 0 {
                return vec![];
            }
            let found = (0..count as usize)
                .map(|i| &**list.add(i))
                .filter(|c| !c.name.is_null())
                .map(|c| (c.start, c.start + c.length, CStr::from_ptr(c.name).to_string_lossy().into_owned()))
                .collect();
            (self.vlc.api.chapter_descriptions_release)(list, count as c_uint);
            found
        }
    }

    /// -1 when off.
    pub fn track(&self, kind: Tracks) -> i32 {
        unsafe {
            match kind {
                Tracks::Audio => (self.vlc.api.audio_get_track)(self.player),
                Tracks::Subtitles => (self.vlc.api.video_get_spu)(self.player),
            }
        }
    }

    /// Does nothing while the stream does not have this track.
    pub fn set_track(&self, kind: Tracks, id: i32) {
        unsafe {
            match kind {
                Tracks::Audio => (self.vlc.api.audio_set_track)(self.player, id),
                Tracks::Subtitles => (self.vlc.api.video_set_spu)(self.player, id),
            };
        }
    }

    /// Width of one pixel relative to its height. Standard-definition TV is often broadcast with non-square pixels.
    pub fn pixel_aspect(&self) -> f32 {
        const VIDEO: c_int = 1;
        let api = &self.vlc.api;
        unsafe {
            let media = (api.media_player_get_media)(self.player);
            if media.is_null() {
                return 1.0;
            }
            let mut tracks = null_mut();
            let count = (api.media_tracks_get)(media, &mut tracks);
            let mut aspect = 1.0;
            for i in 0..count as usize {
                let track = &**tracks.add(i);
                if track.kind == VIDEO && !track.video.is_null() {
                    let video = &*track.video;
                    if video.sar_num > 0 && video.sar_den > 0 {
                        aspect = video.sar_num as f32 / video.sar_den as f32;
                    }
                }
            }
            if count > 0 {
                (api.media_tracks_release)(tracks, count);
            }
            (api.media_release)(media);
            aspect
        }
    }
}

struct Stopping(Ptr, *mut Screen);
unsafe impl Send for Stopping {}

impl Drop for Player {
    fn drop(&mut self) {
        let (vlc, stopping) = (self.vlc, Stopping(self.player, self.screen));
        let (done, finished) = std::sync::mpsc::channel();
        // Stopping waits for VLC's threads, which can take seconds on a dead connection.
        std::thread::spawn(move || {
            let Stopping(player, screen) = { stopping };
            unsafe {
                (vlc.api.media_player_stop)(player);
                (vlc.api.media_player_release)(player);
                // No more callbacks after stop, so nobody uses the screen any longer.
                drop(Box::from_raw(screen));
            }
            let _ = done.send(());
        });
        // The app may be closing, and without its last part a recording can't be played.
        if self.has_recorded.get() {
            let _ = finished.recv_timeout(std::time::Duration::from_secs(5));
        }
    }
}

/// VLC says "Track 1 - [English]" or "Commentary - [English]"; the language is what matters.
fn track_name(name: &str, number: usize) -> String {
    let (title, language) = match name.rsplit_once('[') {
        Some((title, language)) => (title.trim_end_matches([' ', '-']), language.trim_end_matches(']')),
        None => (name, ""),
    };
    let is_plain = title.is_empty() || (title.split(' ').count() == 2 && title.ends_with(|c: char| c.is_ascii_digit()));
    match (is_plain, language) {
        (true, "") => tf!("Track {}", "Spoor {}", number),
        (true, language) => language.to_owned(),
        (false, "") => title.to_owned(),
        (false, language) => format!("{language} ({title})"),
    }
}

#[cfg(test)]
mod tests {
    use super::{State, Tracks, Vlc, track_name};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(15), "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Needs VLC; run with `cargo test -- --include-ignored`.
    #[test]
    #[ignore]
    fn plays_and_switches_tracks() {
        let file = url::Url::from_file_path(std::path::absolute("tests/tracks.mp4").unwrap()).unwrap();
        let player = Vlc::load(false).unwrap().play(file.as_str(), 0, "", || ()).unwrap();
        wait("playing", || player.state() == State::Playing && player.time() > 0);
        let size = std::cell::Cell::new([0; 2]);
        wait("picture", || {
            player.take_frame(|s, _, _| size.set(s));
            size.get() != [0; 2]
        });
        assert_eq!(size.get(), [320, 180]);
        for kind in [Tracks::Audio, Tracks::Subtitles] {
            let tracks = player.tracks(kind);
            assert_eq!(tracks.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["English", "Dutch"], "{kind:?}");
            player.set_track(kind, tracks[1].0);
            wait("switched", || player.track(kind) == tracks[1].0);
        }
        player.set_track(Tracks::Subtitles, -1);
        wait("subtitles off", || player.track(Tracks::Subtitles) == -1);
    }

    /// Needs VLC too.
    #[test]
    #[ignore]
    fn records_what_plays() {
        let dir = std::env::temp_dir().join(format!("pulsetv-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = url::Url::from_file_path(std::path::absolute("tests/tracks.mp4").unwrap()).unwrap();
        let play = |url: &str| Vlc::load(false).unwrap().play(url, 0, "", || ()).unwrap();
        let player = play(file.as_str());
        wait("playing", || player.state() == State::Playing && player.time() > 0);
        assert!(!player.is_recording());
        assert!(player.record(&dir));
        // VLC keeps the first half minute in memory, and writes it when the recording stops.
        std::thread::sleep(Duration::from_secs(4));
        assert!(player.is_recording());
        player.stop_recording();
        drop(player);
        let made = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap().path();
        let pictures = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = pictures.clone();
        let on_frame = move || _ = seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let player = Vlc::load(false).unwrap().play(url::Url::from_file_path(&made).unwrap().as_str(), 0, "", on_frame).unwrap();
        wait("the recorded picture", || pictures.load(std::sync::atomic::Ordering::Relaxed) > 5);
        wait("its length", || player.length() > 2000);
        drop(player);
        // Windows keeps the file until VLC has let go of it, in the background.
        wait("removing the recording", || std::fs::remove_dir_all(&dir).is_ok() || !dir.exists());
    }

    #[test]
    fn names_tracks_by_language() {
        for (name, expected) in [
            ("Track 1 - [English]", "English"),
            ("Commentary - [English]", "English (Commentary)"),
            ("Commentary", "Commentary"),
            ("Track 2", "Track 2"),
            ("", "Track 2"),
        ] {
            assert_eq!(track_name(name, 2), expected);
        }
    }
}

//! Alles wat per besturingssysteem verschilt.

#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

#[cfg(target_os = "android")]
mod android {
    use eframe::egui;
    use jni::JNIEnv;
    use jni::objects::{JObject, JString};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};
    use winit::platform::android::activity::{AndroidApp, WindowManagerFlags};

    static APP: OnceLock<AndroidApp> = OnceLock::new();

    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("mijn-iptv"));
        let _ = APP.set(app.clone());
        if let Err(error) = end_with_window() {
            log::error!("{error}");
        }
        let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
        if let Err(error) = crate::app::run(options) {
            log::error!("{error}");
        }
    }

    /// Ends the process once Android has closed the window for good. The event loop never hears of that and would stay,
    /// and every next start in the same process would close at once: an event loop can't be made twice.
    fn end_with_window() -> jni::errors::Result<()> {
        unsafe extern "C" {
            fn _exit(status: i32) -> !;
        }
        let activity = java(|env, activity| env.new_global_ref(activity))?;
        std::thread::spawn(move || {
            let closed = || {
                let vm = unsafe { jni::JavaVM::from_raw(app().vm_as_ptr().cast())? };
                let mut env = vm.attach_current_thread_permanently()?;
                env.call_method(&activity, "isDestroyed", "()Z", &[])?.z()
            };
            while !closed().unwrap_or(false) {
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            // Not `exit`: that cleans up what VLC's threads are still using.
            unsafe { _exit(0) }
        });
        Ok(())
    }

    fn app() -> &'static AndroidApp {
        APP.get().expect("android_main sets it")
    }

    pub fn java_vm() -> *mut c_void {
        app().vm_as_ptr()
    }

    pub fn data_dir() -> PathBuf {
        app().internal_data_path().unwrap_or_default()
    }

    /// Reachable over USB: Android/data/nl.mijniptv.app/files.
    pub fn shared_dir() -> Option<PathBuf> {
        app().external_data_path()
    }

    pub fn keep_awake(on: bool) {
        let (flag, none) = (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
        app().set_window_flags(if on { flag } else { none }, if on { none } else { flag });
    }

    /// Runs Java calls; the objects they give are freed afterwards.
    fn java<T>(call: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> jni::errors::Result<T> {
        let vm = unsafe { jni::JavaVM::from_raw(app().vm_as_ptr().cast())? };
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app().activity_as_ptr().cast()) };
        let result = env.with_local_frame(16, |env| call(env, &activity));
        // Do not leave a Java exception behind.
        let _ = env.exception_clear();
        result
    }

    fn sdk(env: &mut JNIEnv) -> jni::errors::Result<i32> {
        env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()
    }

    /// A television, or a box for one: no finger, but a remote.
    pub fn tv() -> bool {
        static TV: OnceLock<bool> = OnceLock::new();
        *TV.get_or_init(|| {
            let found = java(|env, activity| {
                let manager = env.call_method(activity, "getPackageManager", "()Landroid/content/pm/PackageManager;", &[])?.l()?;
                let mut has = |feature: &str| {
                    let name = env.new_string(feature)?;
                    env.call_method(&manager, "hasSystemFeature", "(Ljava/lang/String;)Z", &[(&name).into()])?.z()
                };
                Ok(has("android.software.leanback")? || has("android.hardware.type.television")? || !has("android.hardware.touchscreen")?)
            });
            found.unwrap_or_else(|error| {
                log::warn!("{error}");
                false
            })
        })
    }

    /// While a video fills the screen: no clock and no navigation bar, and the picture turns along with the device.
    pub fn immersive(on: bool) {
        static IS_ON: AtomicBool = AtomicBool::new(false);
        if IS_ON.swap(on, Ordering::Relaxed) == on {
            return;
        }
        let (flag, none) = (WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());
        app().set_window_flags(if on { flag } else { none }, if on { none } else { flag });
        app().run_on_java_main_thread(Box::new(move || {
            let result = java(|env, activity| {
                // Both ways up, also when the phone itself is locked to one.
                const FULL_SENSOR: i32 = 10;
                const UNSPECIFIED: i32 = -1;
                let orientation = if on && !tv() { FULL_SENSOR } else { UNSPECIFIED };
                env.call_method(activity, "setRequestedOrientation", "(I)V", &[orientation.into()])?;
                if sdk(env)? >= 30 {
                    let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
                    let bars = env.call_method(&window, "getInsetsController", "()Landroid/view/WindowInsetsController;", &[])?.l()?;
                    // A swipe from the edge shows them for a moment.
                    const TRANSIENT_BY_SWIPE: i32 = 2;
                    env.call_method(&bars, "setSystemBarsBehavior", "(I)V", &[TRANSIENT_BY_SWIPE.into()])?;
                    env.call_method(&bars, if on { "hide" } else { "show" }, "(I)V", &[SYSTEM_BARS.into()])?;
                }
                Ok(())
            });
            if let Err(error) = result {
                log::warn!("{error}");
            }
        }));
    }

    // The bits of android.view.WindowInsets.Type.
    const SYSTEM_BARS: i32 = 1 | 2 | 4;
    const KEYBOARD: i32 = 8;
    const CUTOUT: i32 = 128;

    /// Space in pixels taken by the clock, the navigation bar, a camera in the screen and the keyboard: left, top, right, bottom.
    /// From Android 15 on, an app is always drawn behind them and `content_rect` no longer leaves them out.
    fn taken() -> jni::errors::Result<[i32; 4]> {
        java(|env, activity| {
            if sdk(env)? < 30 {
                return Err(jni::errors::Error::JavaException);
            }
            let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
            let view = env.call_method(&window, "getDecorView", "()Landroid/view/View;", &[])?.l()?;
            let all = env.call_method(&view, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?.l()?;
            let insets = env.call_method(&all, "getInsets", "(I)Landroid/graphics/Insets;", &[(SYSTEM_BARS | KEYBOARD | CUTOUT).into()])?.l()?;
            let mut side = |name| env.get_field(&insets, name, "I")?.i();
            Ok([side("left")?, side("top")?, side("right")?, side("bottom")?])
        })
    }

    /// The part of the edges that the system covers.
    pub fn insets(ctx: &egui::Context) -> egui::epaint::MarginF32 {
        static LAST: Mutex<([i32; 4], [i32; 2])> = Mutex::new(([0; 4], [0; 2]));
        let scale = ctx.pixels_per_point();
        let size = ctx.content_rect().size() * scale;
        let sides = taken().unwrap_or_else(|_| {
            let area = app().content_rect();
            if area.right <= area.left { [0; 4] } else { [area.left, area.top, size.x as i32 - area.right, size.y as i32 - area.bottom] }
        });
        // Nobody tells when they change, and after turning the screen they come late.
        let current = (sides, [size.x as i32, size.y as i32]);
        if std::mem::replace(&mut *LAST.lock().unwrap(), current) != current {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        let [left, top, right, bottom] = sides.map(|side| side.max(0) as f32 / scale);
        egui::epaint::MarginF32 { left, right, top, bottom }
    }

    pub fn clipboard() -> Option<String> {
        // An empty clipboard gives a null pointer, and so an error.
        let text = java(|env, activity| {
            let name = env.new_string("clipboard")?;
            let manager = env.call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?.l()?;
            let clip = env.call_method(&manager, "getPrimaryClip", "()Landroid/content/ClipData;", &[])?.l()?;
            let item = env.call_method(&clip, "getItemAt", "(I)Landroid/content/ClipData$Item;", &[0.into()])?.l()?;
            let text = env.call_method(&item, "coerceToText", "(Landroid/content/Context;)Ljava/lang/CharSequence;", &[activity.into()])?.l()?;
            let text: JString = env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?.l()?.into();
            Ok(env.get_string(&text)?.into())
        });
        text.ok()
    }
}

#[cfg(target_os = "android")]
pub use android::*;

#[cfg(not(target_os = "android"))]
pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
    };
    base.unwrap_or_default().join(if crate::update::TEST { "mijn-iptv-test" } else { "mijn-iptv" })
}

#[cfg(not(target_os = "android"))]
pub fn insets(_ctx: &eframe::egui::Context) -> eframe::egui::epaint::MarginF32 {
    eframe::egui::epaint::MarginF32::ZERO
}

#[cfg(not(target_os = "android"))]
pub fn immersive(_on: bool) {}

/// To try the remote control on a computer.
#[cfg(not(target_os = "android"))]
pub fn tv() -> bool {
    static TV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TV.get_or_init(|| std::env::var_os("PULSETV_TV").is_some())
}

/// Where recordings are kept: a folder the viewer can find too.
pub fn recordings_dir() -> std::path::PathBuf {
    #[cfg(target_os = "android")]
    return shared_dir().unwrap_or_else(data_dir).join("recordings");
    #[cfg(not(target_os = "android"))]
    {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(data_dir, PathBuf::from);
        home.join(if cfg!(target_os = "macos") { "Movies" } else { "Videos" }).join(crate::update::NAME)
    }
}

#[cfg(windows)]
pub fn keep_awake(on: bool) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_AND_DISPLAY_REQUIRED: u32 = 3;
    unsafe { SetThreadExecutionState(if on { CONTINUOUS | SYSTEM_AND_DISPLAY_REQUIRED } else { CONTINUOUS }) };
}

/// The same for a recording in the background; here it counts per thread, and the recorder has its own.
#[cfg(windows)]
pub fn keep_running(on: bool) {
    keep_awake(on);
}

/// The system's own tool; it also stops by itself when this app does.
#[cfg(target_os = "macos")]
pub fn keep_awake(on: bool) {
    static RUNNING: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    caffeinate(&RUNNING, "-di", on);
}

/// For a recording in the background; the screen may go off.
#[cfg(target_os = "macos")]
pub fn keep_running(on: bool) {
    static RUNNING: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    caffeinate(&RUNNING, "-i", on);
}

#[cfg(target_os = "macos")]
fn caffeinate(running: &std::sync::Mutex<Option<std::process::Child>>, what: &str, on: bool) {
    let mut running = running.lock().unwrap();
    if let Some(mut child) = running.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if on {
        *running = std::process::Command::new("/usr/bin/caffeinate").args([what, "-w", &std::process::id().to_string()]).spawn().ok();
    }
}

#[cfg(not(any(windows, target_os = "android", target_os = "macos")))]
pub fn keep_awake(_on: bool) {}

/// On Android the app keeps the screen on instead, see App::find_recordings.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn keep_running(_on: bool) {}

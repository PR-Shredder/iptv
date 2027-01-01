//! Alles wat per besturingssysteem verschilt.

#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

#[cfg(target_os = "android")]
mod android {
    use eframe::egui;
    use jni::objects::{JObject, JString};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use winit::platform::android::activity::{AndroidApp, WindowManagerFlags};

    static APP: OnceLock<AndroidApp> = OnceLock::new();

    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("mijn-iptv"));
        let _ = APP.set(app.clone());
        let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
        if let Err(error) = crate::app::run(options) {
            log::error!("{error}");
        }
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

    /// Also hides the status bar: this runs while the player is open.
    pub fn keep_awake(on: bool) {
        let flag = WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN;
        let none = WindowManagerFlags::empty();
        app().set_window_flags(if on { flag } else { none }, if on { none } else { flag });
    }

    /// Space taken by the status and navigation bars.
    pub fn insets(ctx: &egui::Context) -> egui::Margin {
        let scale = ctx.pixels_per_point();
        let screen = ctx.content_rect().size();
        let area = app().content_rect();
        if area.right <= area.left {
            return egui::Margin::ZERO;
        }
        let side = |v: f32| v.clamp(0.0, 127.0).ceil() as i8;
        egui::Margin {
            left: side(area.left as f32 / scale),
            top: side(area.top as f32 / scale),
            right: side(screen.x - area.right as f32 / scale),
            bottom: side(screen.y - area.bottom as f32 / scale),
        }
    }

    pub fn clipboard() -> Option<String> {
        let read = || -> jni::errors::Result<String> {
            let vm = unsafe { jni::JavaVM::from_raw(app().vm_as_ptr().cast())? };
            let mut env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(app().activity_as_ptr().cast()) };
            let name = env.new_string("clipboard")?;
            let manager = env
                .call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?
                .l()?;
            let result = (|| {
                let clip = env.call_method(&manager, "getPrimaryClip", "()Landroid/content/ClipData;", &[])?.l()?;
                let item = env.call_method(&clip, "getItemAt", "(I)Landroid/content/ClipData$Item;", &[0.into()])?.l()?;
                let text = env
                    .call_method(&item, "coerceToText", "(Landroid/content/Context;)Ljava/lang/CharSequence;", &[(&activity).into()])?
                    .l()?;
                let text: JString = env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?.l()?.into();
                Ok(env.get_string(&text)?.into())
            })();
            // An empty clipboard gives a null pointer; do not leave a Java exception behind.
            let _ = env.exception_clear();
            result
        };
        read().ok()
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
    base.unwrap_or_default().join("mijn-iptv")
}

#[cfg(not(target_os = "android"))]
pub fn insets(_ctx: &eframe::egui::Context) -> eframe::egui::Margin {
    eframe::egui::Margin::ZERO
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

/// The system's own tool; it also stops by itself when this app does.
#[cfg(target_os = "macos")]
pub fn keep_awake(on: bool) {
    use std::process::{Child, Command};
    static RUNNING: std::sync::Mutex<Option<Child>> = std::sync::Mutex::new(None);
    let mut running = RUNNING.lock().unwrap();
    if let Some(mut child) = running.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if on {
        *running = Command::new("/usr/bin/caffeinate").args(["-di", "-w", &std::process::id().to_string()]).spawn().ok();
    }
}

#[cfg(not(any(windows, target_os = "android", target_os = "macos")))]
pub fn keep_awake(_on: bool) {}

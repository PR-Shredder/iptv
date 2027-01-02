//! Alles wat per besturingssysteem verschilt.

#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

#[cfg(target_os = "android")]
mod android {
    use eframe::{UserEvent, egui};
    use jni::JNIEnv;
    use jni::objects::{JObject, JString};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};
    use winit::application::ApplicationHandler;
    use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::keyboard::{Key, NamedKey};
    use winit::platform::android::activity::{AndroidApp, WindowManagerFlags};
    use winit::window::WindowId;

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

    /// The app, with names that egui knows for the other buttons of a remote.
    struct WithRemote<'a>(eframe::EframeWinitApplication<'a>);

    /// Like `eframe::run_native`.
    pub fn run_native(name: &str, mut options: eframe::NativeOptions, creator: eframe::AppCreator<'_>) -> eframe::Result {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        let mut builder = EventLoop::<UserEvent>::with_user_event();
        if let Some(app) = options.android_app.take() {
            builder.with_android_app(app);
        }
        let event_loop = builder.build()?;
        let mut app = WithRemote(eframe::create_native(name, options, creator, &event_loop));
        event_loop.run_app(&mut app)?;
        Ok(())
    }

    impl ApplicationHandler<UserEvent> for WithRemote<'_> {
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, mut event: WindowEvent) {
            if let WindowEvent::KeyboardInput { event, .. } = &mut event
                && let Key::Named(name) = event.logical_key
            {
                // FASTER and SLOWER of remote.rs are the last two.
                event.logical_key = Key::Named(match name {
                    NamedKey::MediaPlay | NamedKey::MediaPause => NamedKey::MediaPlayPause,
                    NamedKey::ChannelUp => NamedKey::PageUp,
                    NamedKey::ChannelDown => NamedKey::PageDown,
                    NamedKey::MediaFastForward => NamedKey::F31,
                    NamedKey::MediaRewind => NamedKey::F32,
                    other => other,
                });
            }
            self.0.window_event(event_loop, id, event);
        }

        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.0.resumed(event_loop);
        }

        fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
            self.0.new_events(event_loop, cause);
        }

        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
            self.0.user_event(event_loop, event);
        }

        fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
            self.0.device_event(event_loop, id, event);
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.0.about_to_wait(event_loop);
        }

        fn suspended(&mut self, event_loop: &ActiveEventLoop) {
            self.0.suspended(event_loop);
        }

        fn exiting(&mut self, event_loop: &ActiveEventLoop) {
            self.0.exiting(event_loop);
        }

        fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
            self.0.memory_warning(event_loop);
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

    const PACKAGE: &str = "application/vnd.android.package-archive";

    /// Has Android's own download service fetch the new version, and gives the address where its installer can read it.
    /// That needs no code of our own in Java, which this app does not have.
    pub fn fetch_update(url: &str) -> anyhow::Result<String> {
        // An earlier version that was fetched takes 50 MB and has no use any more. Android shows an app only its own downloads.
        let _ = java(|env, activity| {
            let manager = downloads(env, activity)?;
            let query = env.new_object("android/app/DownloadManager$Query", "()V", &[])?;
            let rows = env.call_method(&manager, "query", "(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;", &[(&query).into()])?.l()?;
            let name = env.new_string("_id")?;
            let column = env.call_method(&rows, "getColumnIndex", "(Ljava/lang/String;)I", &[(&name).into()])?.i()?;
            let mut old = vec![];
            while env.call_method(&rows, "moveToNext", "()Z", &[])?.z()? {
                old.push(env.call_method(&rows, "getLong", "(I)J", &[column.into()])?.j()?);
            }
            env.call_method(&rows, "close", "()V", &[])?;
            if !old.is_empty() {
                let ids = env.new_long_array(old.len() as i32)?;
                env.set_long_array_region(&ids, 0, &old)?;
                env.call_method(&manager, "remove", "([J)I", &[(&ids).into()])?;
            }
            Ok(())
        });
        let id = java(|env, activity| {
            let manager = downloads(env, activity)?;
            let uri = uri(env, url)?;
            let request = env.new_object("android/app/DownloadManager$Request", "(Landroid/net/Uri;)V", &[(&uri).into()])?;
            for (setter, text) in [("setMimeType", PACKAGE), ("setTitle", crate::update::NAME)] {
                let text = env.new_string(text)?;
                let kind = if setter == "setTitle" { "(Ljava/lang/CharSequence;)Landroid/app/DownloadManager$Request;" } else { "(Ljava/lang/String;)Landroid/app/DownloadManager$Request;" };
                env.call_method(&request, setter, kind, &[(&text).into()])?;
            }
            env.call_method(&manager, "enqueue", "(Landroid/app/DownloadManager$Request;)J", &[(&request).into()])?.j()
        })?;
        // The bits of DownloadManager.STATUS_*.
        const DONE: i32 = 8;
        const FAILED: i32 = 16;
        for _ in 0..900 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let status = java(|env, activity| {
                let manager = downloads(env, activity)?;
                let ids = env.new_long_array(1)?;
                env.set_long_array_region(&ids, 0, &[id])?;
                let query = env.new_object("android/app/DownloadManager$Query", "()V", &[])?;
                env.call_method(&query, "setFilterById", "([J)Landroid/app/DownloadManager$Query;", &[(&ids).into()])?;
                let rows = env.call_method(&manager, "query", "(Landroid/app/DownloadManager$Query;)Landroid/database/Cursor;", &[(&query).into()])?.l()?;
                let status = if env.call_method(&rows, "moveToFirst", "()Z", &[])?.z()? {
                    let name = env.new_string("status")?;
                    let column = env.call_method(&rows, "getColumnIndex", "(Ljava/lang/String;)I", &[(&name).into()])?.i()?;
                    env.call_method(&rows, "getInt", "(I)I", &[column.into()])?.i()?
                } else {
                    FAILED
                };
                env.call_method(&rows, "close", "()V", &[])?;
                Ok(status)
            })?;
            match status {
                DONE => {
                    return Ok(java(|env, activity| {
                        let manager = downloads(env, activity)?;
                        let uri = env.call_method(&manager, "getUriForDownloadedFile", "(J)Landroid/net/Uri;", &[id.into()])?.l()?;
                        let text: JString = env.call_method(&uri, "toString", "()Ljava/lang/String;", &[])?.l()?.into();
                        Ok(env.get_string(&text)?.into())
                    })?);
                }
                FAILED => break,
                _ => {}
            }
        }
        // Nothing of it stays behind.
        let _ = java(|env, activity| {
            let manager = downloads(env, activity)?;
            let ids = env.new_long_array(1)?;
            env.set_long_array_region(&ids, 0, &[id])?;
            env.call_method(&manager, "remove", "([J)I", &[(&ids).into()])?.i()
        });
        anyhow::bail!(t!("The download failed. Try again later.", "Het downloaden is mislukt. Probeer het later opnieuw."))
    }

    fn downloads<'a>(env: &mut JNIEnv<'a>, activity: &JObject) -> jni::errors::Result<JObject<'a>> {
        let name = env.new_string("download")?;
        env.call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?.l()
    }

    fn uri<'a>(env: &mut JNIEnv<'a>, address: &str) -> jni::errors::Result<JObject<'a>> {
        let address = env.new_string(address)?;
        env.call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[(&address).into()])?.l()
    }

    /// Opens the installer of Android. It refuses a package that was not signed with our key.
    pub fn install_update(file: &str) -> anyhow::Result<()> {
        const MAY_READ: i32 = 1;
        const NEW_TASK: i32 = 0x1000_0000;
        java(|env, activity| {
            let (action, kind) = (env.new_string("android.intent.action.VIEW")?, env.new_string(PACKAGE)?);
            let uri = uri(env, file)?;
            let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[(&action).into()])?;
            env.call_method(&intent, "setDataAndType", "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;", &[(&uri).into(), (&kind).into()])?;
            env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[(MAY_READ | NEW_TASK).into()])?;
            env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[(&intent).into()])?;
            Ok(())
        })?;
        Ok(())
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

    /// On a television: has the screen refresh as often as the video has pictures, or a whole number of times. 0 is as it was.
    /// Without this, 24 pictures on 60 refreshes stay in view for 2 and 3 refreshes in turn, which looks like stuttering.
    pub fn match_rate(fps: f32) {
        static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if !tv() || LAST.swap(fps.to_bits(), Ordering::Relaxed) == fps.to_bits() {
            return;
        }
        app().run_on_java_main_thread(Box::new(move || {
            let result = java(|env, activity| {
                let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?.l()?;
                let chosen = if fps > 0.0 {
                    let display = display(env, activity)?;
                    let modes: jni::objects::JObjectArray = env.call_method(&display, "getSupportedModes", "()[Landroid/view/Display$Mode;", &[])?.l()?.into();
                    let now = env.call_method(&display, "getMode", "()Landroid/view/Display$Mode;", &[])?.l()?;
                    let size = |env: &mut JNIEnv, mode: &JObject| -> jni::errors::Result<(i32, i32)> {
                        Ok((env.call_method(mode, "getPhysicalWidth", "()I", &[])?.i()?, env.call_method(mode, "getPhysicalHeight", "()I", &[])?.i()?))
                    };
                    let wanted = size(env, &now)?;
                    let mut found = vec![];
                    for i in 0..env.get_array_length(&modes)? {
                        // A television can have dozens of these, more than there is room for in the frame around this.
                        let (id, rate, same) = {
                            let mode = env.get_object_array_element(&modes, i)?;
                            let mode = env.auto_local(mode);
                            let id = env.call_method(&mode, "getModeId", "()I", &[])?.i()?;
                            let rate = env.call_method(&mode, "getRefreshRate", "()F", &[])?.f()?;
                            (id, rate, size(env, &mode)? == wanted)
                        };
                        if same {
                            found.push((id, rate));
                        }
                    }
                    log::info!("{fps} pictures per second, screen: {found:?}");
                    super::best_rate(&found, fps).unwrap_or(0)
                } else {
                    0
                };
                let attributes = env.call_method(&window, "getAttributes", "()Landroid/view/WindowManager$LayoutParams;", &[])?.l()?;
                if env.get_field(&attributes, "preferredDisplayModeId", "I")?.i()? != chosen {
                    env.set_field(&attributes, "preferredDisplayModeId", "I", chosen.into())?;
                    env.call_method(&window, "setAttributes", "(Landroid/view/WindowManager$LayoutParams;)V", &[(&attributes).into()])?;
                }
                Ok(())
            });
            if let Err(error) = result {
                log::warn!("{error}");
            }
        }));
    }

    fn display<'a>(env: &mut JNIEnv<'a>, activity: &JObject) -> jni::errors::Result<JObject<'a>> {
        let manager = env.call_method(activity, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        env.call_method(&manager, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()
    }

    /// How often the screen shows a new picture per second.
    pub fn refresh_rate() -> Option<f32> {
        java(|env, activity| {
            let display = display(env, activity)?;
            env.call_method(&display, "getRefreshRate", "()F", &[])?.f()
        })
        .ok()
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
pub use eframe::run_native;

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

/// For Android; elsewhere the module `update` does all of it.
#[cfg(not(target_os = "android"))]
pub fn fetch_update(_url: &str) -> anyhow::Result<String> {
    anyhow::bail!("Android only")
}

#[cfg(not(target_os = "android"))]
pub fn install_update(_file: &str) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn match_rate(_fps: f32) {}

#[cfg(not(target_os = "android"))]
pub fn refresh_rate() -> Option<f32> {
    None
}

/// The screen mode that shows every picture equally long: the closest one, and the fastest of those, for smooth menus.
#[cfg(any(test, target_os = "android"))]
fn best_rate(modes: &[(i32, f32)], fps: f32) -> Option<i32> {
    // 23.976 on 24 repeats one picture in 40 seconds: fine, but 23.976 itself is better.
    let off = |rate: f32| (rate / fps - (rate / fps).round().max(1.0)).abs() * fps / rate;
    let fits = modes.iter().filter(|m| off(m.1) < 0.002);
    fits.min_by(|a, b| (off(a.1) > 0.0005).cmp(&(off(b.1) > 0.0005)).then(b.1.total_cmp(&a.1))).map(|m| m.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_screen_mode_for_a_video() {
        let television = [(1, 60.0), (2, 59.94), (3, 50.0), (4, 24.0), (5, 23.976), (6, 30.0), (7, 25.0)];
        for (fps, mode) in [(24.0, 4), (23.976, 5), (25.0, 3), (50.0, 3), (30.0, 1), (29.97, 2), (60.0, 1)] {
            assert_eq!(super::best_rate(&television, fps), Some(mode), "{fps}");
        }
        assert_eq!(super::best_rate(&[(1, 60.0)], 24.0), None);
        assert_eq!(super::best_rate(&[(1, 60.0), (2, 120.0)], 24.0), Some(2));
    }
}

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

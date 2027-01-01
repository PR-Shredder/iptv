#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    mijn_iptv::app::run(eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(mijn_iptv::update::NAME)
            .with_app_id("mijn-iptv")
            .with_inner_size([1200.0, 780.0])
            .with_decorations(false)
            .with_min_inner_size([360.0, 480.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("valid icon")),
        ..Default::default()
    })
}

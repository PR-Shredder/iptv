#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    kijkluik::app::run(eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Kijkluik")
            .with_app_id("kijkluik")
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([360.0, 480.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("valid icon")),
        ..Default::default()
    })
}

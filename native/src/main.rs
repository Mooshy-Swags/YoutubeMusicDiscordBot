#![allow(dead_code)]
#![allow(deprecated)]

mod api;
mod app;
mod config;
mod covers;
mod events;
mod lyrics_sync;
mod models;
mod mpris;
mod tray;
mod views;
mod views_library;
mod views_player;
mod views_playlists;
mod widgets;
mod ytdlp;

use eframe::egui;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 820.0])
        .with_min_inner_size([720.0, 600.0])
        .with_title("Discord Music Remote")
        .with_app_id("discord-music-remote-native");
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../../client/public/icons/icon-512.png"))
    {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Discord Music Remote",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}

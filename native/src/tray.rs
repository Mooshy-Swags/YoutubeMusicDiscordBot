use std::sync::LazyLock;
use std::sync::mpsc::Sender;
use std::time::Duration;

use async_channel::{Receiver, Sender as AsyncSender};
use ksni::blocking::TrayMethods;
use ksni::menu::{Disposition, StandardItem};
use eframe::egui::Context;
use ksni::{Icon, MenuItem, ToolTip, Tray};

use crate::events::{AppEvent, MprisCommand};

#[derive(Debug, Clone, Default)]
pub struct TrayState {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub in_call: bool,
    pub has_song: bool,
    pub shutdown: bool,
}

struct AppTray {
    tx: Sender<AppEvent>,
    ctx: Context,
    title: String,
    artist: String,
    playing: bool,
    in_call: bool,
    has_song: bool,
    icons: Vec<Icon>,
}

static ICONS: LazyLock<Vec<Icon>> = LazyLock::new(|| {
    let Ok(image) =
        image::load_from_memory(include_bytes!("../../client/public/icons/icon-192.png"))
    else {
        return Vec::new();
    };
    let image = image.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut data = rgba.into_raw();
    for pixel in data.chunks_exact_mut(4) {
        pixel.rotate_right(1); // RGBA -> ARGB (network byte order)
    }
    vec![Icon {
        width: width as i32,
        height: height as i32,
        data,
    }]
});

impl Tray for AppTray {
    fn id(&self) -> String {
        "discord-music-remote-native".to_string()
    }

    fn title(&self) -> String {
        "Discord Music Remote".to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        let detail = if self.has_song && self.in_call {
            if self.artist.trim().is_empty() {
                self.title.clone()
            } else {
                format!("{} — {}", self.title, self.artist)
            }
        } else {
            "Not playing".to_string()
        };
        ToolTip {
            title: format!("Discord Music Remote — {detail}"),
            description: detail,
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(AppEvent::MprisCommand(MprisCommand::Raise));
        self.ctx.request_repaint();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let detail = if self.has_song && self.in_call {
            if self.artist.trim().is_empty() {
                self.title.clone()
            } else {
                format!("{} — {}", self.title, self.artist)
            }
        } else {
            "Not playing".to_string()
        };
        vec![
            StandardItem {
                label: detail,
                enabled: false,
                disposition: Disposition::Informative,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: if self.playing { "Pause" } else { "Play" }.to_string(),
                enabled: self.in_call,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray
                        .tx
                        .send(AppEvent::MprisCommand(MprisCommand::PlayPause));
                    tray.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Next".to_string(),
                enabled: self.in_call,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(AppEvent::MprisCommand(MprisCommand::Next));
                    tray.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Previous".to_string(),
                enabled: self.in_call,
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(AppEvent::MprisCommand(MprisCommand::Previous));
                    tray.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Show window".to_string(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(AppEvent::MprisCommand(MprisCommand::Raise));
                    tray.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.tx.send(AppEvent::MprisCommand(MprisCommand::Quit));
                    tray.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Start the system-tray StatusNotifierItem in a background thread.
/// Returns a sender for updating the tray, or `None` if no tray host is available.
pub fn start(app_tx: Sender<AppEvent>, ctx: Context) -> Option<AsyncSender<TrayState>> {
    let (update_tx, update_rx) = async_channel::unbounded::<TrayState>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
    let tray_app_tx = app_tx.clone();
    let tray_ctx = ctx.clone();
    std::thread::spawn(move || {
        let tray = AppTray {
            tx: app_tx,
            ctx,
            title: String::new(),
            artist: String::new(),
            playing: false,
            in_call: false,
            has_song: false,
            icons: ICONS.clone(),
        };
        let handle = match tray.spawn() {
            Ok(handle) => {
                let _ = ready_tx.send(true);
                handle
            }
            Err(err) => {
                eprintln!("[tray] unavailable: {err}");
                let _ = ready_tx.send(false);
                return;
            }
        };
        run_updates(handle, update_rx, tray_app_tx, tray_ctx);
    });
    match ready_rx.recv_timeout(Duration::from_millis(500)) {
        Ok(true) => Some(update_tx),
        _ => None,
    }
}

fn run_updates(
    handle: ksni::blocking::Handle<AppTray>,
    update_rx: Receiver<TrayState>,
    app_tx: Sender<AppEvent>,
    ctx: Context,
) {
    while let Ok(state) = update_rx.recv_blocking() {
        if state.shutdown {
            handle.shutdown().wait();
            break;
        }
        let alive = handle
            .update(|tray| {
                tray.title = state.title;
                tray.artist = state.artist;
                tray.playing = state.playing;
                tray.in_call = state.in_call;
                tray.has_song = state.has_song;
            })
            .is_some();
        if !alive {
            let _ = app_tx.send(AppEvent::TrayClosed);
            ctx.request_repaint();
            break;
        }
    }
}

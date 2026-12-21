use std::sync::mpsc::Sender;

use eframe::egui::Context;

use async_channel::{Receiver, Sender as AsyncSender};
use futures_util::future::{Either, select};
use mpris_server::{LoopStatus, Metadata, PlaybackStatus, Player, Time, TrackId, zbus};

use crate::events::{AppEvent, MprisCommand};

#[derive(Debug, Clone)]
pub struct MprisState {
    pub status: String,
    pub in_call: bool,
    pub elapsed: f64,
    pub duration: Option<f64>,
    pub song_id: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<String>,
    pub loop_mode: u8,
}

impl Default for MprisState {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            in_call: false,
            elapsed: 0.0,
            duration: None,
            song_id: None,
            title: None,
            artist: None,
            album: None,
            cover: None,
            loop_mode: 0,
        }
    }
}

/// Start the MPRIS D-Bus service in a background thread.
pub fn start(app_tx: Sender<AppEvent>, ctx: Context) -> AsyncSender<MprisState> {
    let (update_tx, update_rx) = async_channel::unbounded::<MprisState>();
    std::thread::spawn(move || {
        if let Err(err) = run_service(app_tx, ctx, update_rx) {
            eprintln!("[mpris] service unavailable: {err}");
        }
    });
    update_tx
}

async fn build_mpris_player(suffix: &str) -> zbus::Result<Player> {
    Player::builder(suffix)
        .identity("Discord Music Remote")
        .desktop_entry("discord-music-remote-native")
        .can_quit(true)
        .can_raise(true)
        .can_control(true)
        .supported_uri_schemes(Vec::<String>::new())
        .supported_mime_types(Vec::<String>::new())
        .build()
        .await
}

fn run_service(
    app_tx: Sender<AppEvent>,
    ctx: Context,
    update_rx: Receiver<MprisState>,
) -> Result<(), String> {
    zbus::block_on(async move {
        let player = match build_mpris_player("discordmusicremote").await {
            Ok(player) => player,
            Err(_) => build_mpris_player("discordmusicremote.native")
                .await
                .map_err(|err| err.to_string())?,
        };

        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_play_pause(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::PlayPause));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_play(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Play));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_pause(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Pause));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_stop(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Stop));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_next(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Next));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_previous(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Previous));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_seek(move |_, offset| {
            let seconds = offset.as_micros() as f64 / 1_000_000.0;
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Seek(seconds)));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_set_position(move |_, _track_id, position| {
            let seconds = position.as_micros() as f64 / 1_000_000.0;
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::SetPosition(seconds)));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_set_loop_status(move |_, loop_status| {
            let mode = match loop_status {
                LoopStatus::Playlist => 1,
                LoopStatus::Track => 2,
                LoopStatus::None => 0,
            };
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::SetLoop(mode)));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_raise(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Raise));
            repaint_ctx.request_repaint();
        });
        let tx = app_tx.clone();
        let repaint_ctx = ctx.clone();
        player.connect_quit(move |_| {
            let _ = tx.send(AppEvent::MprisCommand(MprisCommand::Quit));
            repaint_ctx.request_repaint();
        });

        let mut run_task = Box::pin(player.run());
        loop {
            let next_update = Box::pin(update_rx.recv());
            match select(run_task.as_mut(), next_update).await {
                Either::Left((_, _)) => break,
                Either::Right((Ok(state), _)) => {
                    apply_state(&player, &state).await;
                }
                Either::Right((Err(_), _)) => break,
            }
        }
        Ok(())
    })
}

async fn apply_state(player: &Player, state: &MprisState) {
    let in_call = state.in_call;
    let title = state
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let has_song = in_call && title.is_some();

    let playback_status = if !has_song {
        PlaybackStatus::Stopped
    } else {
        match state.status.as_str() {
            "playing" => PlaybackStatus::Playing,
            "paused" => PlaybackStatus::Paused,
            _ => PlaybackStatus::Stopped,
        }
    };
    let _ = player.set_playback_status(playback_status).await;
    let _ = player.set_can_play(in_call).await;
    let _ = player.set_can_pause(in_call).await;
    let _ = player.set_can_go_next(in_call).await;
    let _ = player.set_can_go_previous(in_call).await;
    let _ = player.set_can_seek(in_call && has_song).await;

    let loop_status = match state.loop_mode {
        1 => LoopStatus::Playlist,
        2 => LoopStatus::Track,
        _ => LoopStatus::None,
    };
    let _ = player.set_loop_status(loop_status).await;

    if let Some(title) = title {
        let artist = state
            .artist
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Unknown artist");
        let safe_id: String = state
            .song_id
            .as_deref()
            .unwrap_or("track")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let track_id = TrackId::try_from(format!("/discordmusicremote/track/{safe_id}"))
            .unwrap_or(TrackId::NO_TRACK);
        let mut metadata = Metadata::new();
        metadata.set_trackid(Some(track_id));
        metadata.set_title(Some(title));
        metadata.set_artist(Some(vec![artist.to_string()]));
        if let Some(album) = state
            .album
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            metadata.set_album(Some(album.to_string()));
        }
        if let Some(duration) = state.duration.filter(|value| *value > 0.0) {
            metadata.set_length(Some(Time::from_millis((duration * 1000.0) as i64)));
        }
        if let Some(cover) = state
            .cover
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            metadata.set_art_url(Some(cover.to_string()));
        }
        if let Some(song_id) = state
            .song_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            metadata.set_url(Some(format!("https://www.youtube.com/watch?v={song_id}")));
        }
        let _ = player.set_metadata(metadata).await;
    } else {
        let mut metadata = Metadata::new();
        metadata.set_trackid(Some(TrackId::NO_TRACK));
        let _ = player.set_metadata(metadata).await;
    }
    let millis = (state.elapsed.max(0.0) * 1000.0) as i64;
    player.set_position(Time::from_millis(millis));
}

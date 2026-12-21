use serde_json::Value;

use crate::api::ApiError;
use crate::config::PlaylistSong;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsStatus {
    Connecting,
    Online,
    Reconnecting,
    Offline,
}

impl WsStatus {
    pub fn label(self) -> &'static str {
        match self {
            WsStatus::Connecting => "Connecting",
            WsStatus::Online => "Live",
            WsStatus::Reconnecting => "Reconnecting",
            WsStatus::Offline => "Offline",
        }
    }
}

#[derive(Debug, Clone)]
pub enum MprisCommand {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek(f64),
    SetPosition(f64),
    SetLoop(u8),
    Raise,
    Quit,
}

#[derive(Debug, Clone)]
pub enum ApiTag {
    Play,
    ExportQueue,
    ImportQueue { mode: String, title: String },
    InterjectDownloads,
    ToastOnSuccess(String),
    Silent,
}

#[derive(Debug, Clone)]
pub enum ResolveTarget {
    NewPlaylist { name: String },
    AppendToPlaylist { id: String },
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct FetchedPlaylist {
    pub name: String,
    pub songs: Vec<PlaylistSong>,
}

#[derive(Debug)]
pub enum AppEvent {
    WsStatus {
        generation: u64,
        status: WsStatus,
    },
    WsMessage {
        generation: u64,
        value: Value,
    },
    AuthExpired {
        generation: u64,
    },
    LoginDone {
        server_url: String,
        result: Result<String, String>,
    },
    ApiDone {
        tag: ApiTag,
        result: Result<Value, ApiError>,
    },
    SearchDone {
        request_id: u64,
        result: Result<Vec<SearchHit>, String>,
    },
    PlaylistFetchDone {
        requested_name: String,
        result: Result<FetchedPlaylist, String>,
    },
    ResolveIdsDone {
        target: ResolveTarget,
        songs: Vec<PlaylistSong>,
        failed: usize,
    },
    CoverDone {
        url: String,
        result: Result<Vec<u8>, String>,
    },
    MprisCommand(MprisCommand),
    TrayClosed,
}

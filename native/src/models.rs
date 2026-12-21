use serde::{Deserialize, Serialize};

use crate::config::thumbnail_url;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Song {
    #[serde(default)]
    pub song_id: Option<String>,
    #[serde(default)]
    pub song_name: String,
    #[serde(default)]
    pub song_artist: String,
    #[serde(default)]
    pub song_duration: Option<f64>,
    #[serde(default)]
    pub song_cover: Option<String>,
    #[serde(default)]
    pub song_album: Option<String>,
    #[serde(default)]
    pub requester_id: Option<i64>,
    #[serde(default)]
    pub requester_name: Option<String>,
}

impl Song {
    pub fn title_or_unknown(&self) -> &str {
        if self.song_name.trim().is_empty() {
            "Unknown title"
        } else {
            &self.song_name
        }
    }

    pub fn artist_or_unknown(&self) -> &str {
        if self.song_artist.trim().is_empty() {
            "Unknown artist"
        } else {
            &self.song_artist
        }
    }

    pub fn cover_url(&self) -> Option<String> {
        if let Some(cover) = self.song_cover.as_deref() {
            if !cover.trim().is_empty() {
                return Some(cover.to_string());
            }
        }
        self.song_id.as_deref().and_then(thumbnail_url)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct QueueItem {
    #[serde(flatten)]
    pub song: Song,
    #[serde(default)]
    pub number: i64,
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub requester_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CurrentSong {
    #[serde(flatten)]
    pub song: Song,
    #[serde(default)]
    pub number: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CurrentInfo {
    #[serde(default)]
    pub song: Option<CurrentSong>,
    #[serde(default)]
    pub elapsed: f64,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub progress: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LyricWord {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LyricsLine {
    #[serde(default)]
    pub time: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub romaji: Option<String>,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LyricsState {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub offset: Option<f64>,
    #[serde(default)]
    pub lines: Vec<LyricsLine>,
}

impl LyricsState {
    pub fn has_translations(&self) -> bool {
        self.status == "ready"
            && self
                .lines
                .iter()
                .any(|line| line.translation.as_deref().is_some_and(|t| !t.is_empty()))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PromptOption {
    #[serde(default)]
    pub song_id: Option<String>,
    #[serde(default)]
    pub song_name: String,
    #[serde(default)]
    pub song_artist: String,
    #[serde(default)]
    pub song_duration: Option<f64>,
    #[serde(default)]
    pub song_cover: Option<String>,
    #[serde(default)]
    pub song_album: Option<String>,
}

impl PromptOption {
    pub fn cover_url(&self) -> Option<String> {
        if let Some(cover) = self.song_cover.as_deref() {
            if !cover.trim().is_empty() {
                return Some(cover.to_string());
            }
        }
        self.song_id.as_deref().and_then(thumbnail_url)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Prompt {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub options: Vec<PromptOption>,
    #[serde(default)]
    pub requester_id: Option<i64>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub created_at: f64,
    #[serde(default)]
    pub expires_at: f64,
    #[serde(default)]
    pub auto_pick: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BatchFailure {
    #[serde(default)]
    pub song_id: Option<String>,
    #[serde(default)]
    pub song_name: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub geo: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BatchLatest {
    #[serde(default)]
    pub song: Song,
    #[serde(default)]
    pub number: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DownloadBatch {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub done: i64,
    #[serde(default)]
    pub failed: i64,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub latest: Option<BatchLatest>,
    #[serde(default)]
    pub failures: Vec<BatchFailure>,
}

impl DownloadBatch {
    pub fn cover_url(&self) -> Option<String> {
        if let Some(cover) = self.cover.as_deref() {
            if !cover.trim().is_empty() {
                return Some(cover.to_string());
            }
        }
        self.latest
            .as_ref()
            .and_then(|latest| latest.song.cover_url())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Downloads {
    #[serde(default)]
    pub pending: i64,
    #[serde(default)]
    pub batches: Vec<DownloadBatch>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VoiceInfo {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub guild_id: Option<i64>,
    #[serde(default)]
    pub guild_name: Option<String>,
}

impl VoiceInfo {
    pub fn label(&self) -> String {
        let name = self.name.as_deref().unwrap_or("Voice channel");
        match self.guild_name.as_deref().filter(|g| !g.is_empty()) {
            Some(guild) => format!("{name} · {guild}"),
            None => name.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct QueueState {
    #[serde(default)]
    pub items: Vec<QueueItem>,
    #[serde(default)]
    pub current_index: usize,
    #[serde(default)]
    pub songs_played: i64,
    #[serde(default)]
    pub page_size: i64,
    #[serde(default)]
    pub total: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UserInfo {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct State {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub voice: Option<VoiceInfo>,
    #[serde(default)]
    pub current: CurrentInfo,
    #[serde(default)]
    pub queue: QueueState,
    #[serde(default)]
    pub loop_mode: u8,
    #[serde(default)]
    pub lyrics_enabled: bool,
    #[serde(default)]
    pub lyrics: LyricsState,
    #[serde(default)]
    pub downloads: Downloads,
    #[serde(default)]
    pub prompts: Vec<Prompt>,
    #[serde(default)]
    pub user: Option<UserInfo>,
}

impl State {
    pub fn in_call(&self) -> bool {
        self.voice.is_some()
    }

    pub fn current_song(&self) -> Option<&Song> {
        self.current.song.as_ref().map(|current| &current.song)
    }

    pub fn duration(&self) -> Option<f64> {
        self.current.duration.or_else(|| {
            self.current
                .song
                .as_ref()
                .and_then(|s| s.song.song_duration)
        })
    }
}

pub fn format_time(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite()) else {
        return "--:--".to_string();
    };
    let total = seconds.max(0.0).floor() as i64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

pub fn initials(name: Option<&str>) -> String {
    let trimmed = name.unwrap_or("").trim();
    if trimmed.is_empty() {
        return "?".to_string();
    }
    trimmed.chars().take(2).collect::<String>().to_uppercase()
}

pub fn loop_label(mode: u8) -> &'static str {
    match mode {
        1 => "Loop playlist",
        2 => "Loop song",
        _ => "Loop off",
    }
}

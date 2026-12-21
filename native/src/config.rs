use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn default_true() -> bool {
    true
}

pub fn data_dir() -> PathBuf {
    if let Ok(value) = std::env::var("DISCORD_MUSIC_NATIVE_DATA_DIR") {
        if !value.trim().is_empty() {
            return PathBuf::from(value.trim());
        }
    }
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home).join(".local").join("share")
        });
    base.join("discord-music-remote-native")
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

fn playlists_path() -> PathBuf {
    data_dir().join("playlists.json")
}

fn unique_token(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let count = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{nanos:x}-{count:x}")
}

pub fn new_session_id() -> String {
    unique_token("s")
}

pub fn new_playlist_id() -> String {
    unique_token("pl")
}

pub fn thumbnail_url(video_id: &str) -> Option<String> {
    let id = video_id.trim();
    if id.is_empty() {
        return None;
    }
    Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub server_url: String,
    pub token: String,
    pub session_id: String,
    #[serde(default = "default_true")]
    pub lyrics_enabled: bool,
    #[serde(default)]
    pub lyrics_translation: bool,
}

impl AppConfig {
    pub fn new(server_url: String, token: String) -> Self {
        Self {
            server_url,
            token,
            session_id: new_session_id(),
            lyrics_enabled: true,
            lyrics_translation: false,
        }
    }
}

fn write_private_json(path: &PathBuf, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, text).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        let _ = fs::rename(&tmp, path);
    }
}

/// Multiplier between the displayed UI size (where 1.00× is the new default)
/// and egui's zoom factor.
pub const UI_BASE_SCALE: f32 = 1.5;
pub const UI_SIZE_MIN: f32 = 0.5;
pub const UI_SIZE_MAX: f32 = 1.5;

fn default_ui_size() -> f32 {
    1.0
}

pub const UNDO_TOAST_MIN: f32 = 3.0;
pub const UNDO_TOAST_MAX: f32 = 60.0;

fn default_undo_toast_seconds() -> f32 {
    10.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionStore {
    #[serde(default)]
    pub connections: Vec<AppConfig>,
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default = "default_ui_size")]
    pub ui_size: f32,
    /// Version 0 used the old UI-size scale where 1.0 mapped directly to zoom.
    #[serde(default)]
    pub ui_scale_version: u32,
    #[serde(default = "default_undo_toast_seconds")]
    pub undo_toast_seconds: f32,
    #[serde(default = "default_true")]
    pub lyrics_per_char_cjk: bool,
    #[serde(default)]
    pub lyrics_letter_by_letter: bool,
}

impl Default for ConnectionStore {
    fn default() -> Self {
        Self {
            connections: Vec::new(),
            active: None,
            ui_size: default_ui_size(),
            ui_scale_version: 1,
            undo_toast_seconds: default_undo_toast_seconds(),
            lyrics_per_char_cjk: true,
            lyrics_letter_by_letter: false,
        }
    }
}

impl ConnectionStore {
    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(config_path()) else {
            return Self::default();
        };
        let value: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(_) => return Self::default(),
        };
        let is_store = value.get("connections").is_some();
        let mut store = if is_store {
            serde_json::from_value::<ConnectionStore>(value.clone()).unwrap_or_default()
        } else if let Ok(config) = serde_json::from_value::<AppConfig>(value) {
            let mut store = ConnectionStore::default();
            if !config.server_url.trim().is_empty() && !config.token.trim().is_empty() {
                store.active = Some(config.server_url.clone());
                store.connections.push(config);
            }
            store
        } else {
            Self::default()
        };
        let mut changed = false;
        if store.ui_scale_version < 1 {
            // Preserve the exact previous visual scale while re-basing the
            // slider so the old 1.5× becomes the new 1.0×.
            store.ui_size = if store.ui_size.is_finite() {
                (store.ui_size / UI_BASE_SCALE).clamp(UI_SIZE_MIN, UI_SIZE_MAX)
            } else {
                default_ui_size()
            };
            store.ui_scale_version = 1;
            changed = true;
        }
        store.ui_size = if store.ui_size.is_finite() {
            store.ui_size.clamp(UI_SIZE_MIN, UI_SIZE_MAX)
        } else {
            default_ui_size()
        };
        store.undo_toast_seconds = if store.undo_toast_seconds.is_finite() {
            store
                .undo_toast_seconds
                .clamp(UNDO_TOAST_MIN, UNDO_TOAST_MAX)
        } else {
            default_undo_toast_seconds()
        };
        store.connections.retain(|config| {
            !config.server_url.trim().is_empty() && !config.token.trim().is_empty()
        });
        for config in &mut store.connections {
            if config.session_id.trim().is_empty() {
                config.session_id = new_session_id();
                changed = true;
            }
        }
        if store
            .active
            .as_ref()
            .is_some_and(|active| !store.connections.iter().any(|c| &c.server_url == active))
        {
            store.active = store.connections.first().map(|c| c.server_url.clone());
            changed = true;
        }
        if store.active.is_none() && !store.connections.is_empty() {
            store.active = store.connections.first().map(|c| c.server_url.clone());
            changed = true;
        }
        if changed || !is_store {
            store.save();
        }
        store
    }

    pub fn save(&self) {
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        write_private_json(&config_path(), &text);
    }

    pub fn active_config(&self) -> Option<AppConfig> {
        let active = self.active.as_deref()?;
        self.connections
            .iter()
            .find(|config| config.server_url == active)
            .cloned()
    }

    pub fn upsert(&mut self, mut config: AppConfig) {
        if config.session_id.trim().is_empty() {
            config.session_id = new_session_id();
        }
        self.active = Some(config.server_url.clone());
        if let Some(existing) = self
            .connections
            .iter_mut()
            .find(|existing| existing.server_url == config.server_url)
        {
            *existing = config;
        } else {
            self.connections.push(config);
        }
        self.save();
    }

    pub fn set_active(&mut self, server_url: &str) -> bool {
        if self
            .connections
            .iter()
            .any(|config| config.server_url == server_url)
        {
            self.active = Some(server_url.to_string());
            self.save();
            true
        } else {
            false
        }
    }

    pub fn remove(&mut self, server_url: &str) {
        self.connections
            .retain(|config| config.server_url != server_url);
        if self.active.as_deref() == Some(server_url) {
            self.active = self
                .connections
                .first()
                .map(|config| config.server_url.clone());
        }
        self.save();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaylistSong {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub cover: String,
}

impl PlaylistSong {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        artist: impl Into<String>,
        cover: Option<String>,
    ) -> Self {
        let id = id.into();
        let cover = cover
            .filter(|value| !value.trim().is_empty())
            .or_else(|| thumbnail_url(&id))
            .unwrap_or_default();
        Self {
            id,
            title: title.into(),
            artist: artist.into(),
            cover,
        }
    }

    pub fn cover_url(&self) -> Option<String> {
        if self.cover.trim().is_empty() {
            thumbnail_url(&self.id)
        } else {
            Some(self.cover.clone())
        }
    }

    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            if self.id.trim().is_empty() {
                "Unknown title"
            } else {
                &self.id
            }
        } else {
            &self.title
        }
    }

    pub fn display_artist(&self) -> &str {
        if self.artist.trim().is_empty() {
            "Unknown artist"
        } else {
            &self.artist
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub songs: Vec<PlaylistSong>,
}

impl Playlist {
    pub fn new(name: impl Into<String>, songs: Vec<PlaylistSong>) -> Self {
        let name = name.into();
        let name = if name.trim().is_empty() {
            "New playlist".to_string()
        } else {
            name.trim().to_string()
        };
        Self {
            id: new_playlist_id(),
            name,
            songs,
        }
    }

    /// YouTube-style cover: use the first song's artwork.
    pub fn cover_url(&self) -> Option<String> {
        self.songs.iter().find_map(|song| song.cover_url())
    }

    pub fn id_chain(&self) -> String {
        self.songs
            .iter()
            .map(|song| song.id.as_str())
            .filter(|id| !id.trim().is_empty())
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlaylistStore {
    #[serde(default)]
    pub playlists: Vec<Playlist>,
}

impl PlaylistStore {
    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(playlists_path()) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_else(|err| {
            eprintln!("[playlists] could not parse playlists file: {err}");
            Self::default()
        })
    }

    pub fn save(&self) {
        let path = playlists_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }

    pub fn find(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|playlist| playlist.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|playlist| playlist.id == id)
    }
}

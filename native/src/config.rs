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

pub fn load_config() -> Option<AppConfig> {
    let raw = fs::read_to_string(config_path()).ok()?;
    let mut config: AppConfig = serde_json::from_str(&raw).ok()?;
    if config.server_url.trim().is_empty() || config.token.trim().is_empty() {
        return None;
    }
    if config.session_id.trim().is_empty() {
        config.session_id = new_session_id();
        let _ = save_config(&config);
    }
    Some(config)
}

pub fn save_config(config: &AppConfig) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(text) = serde_json::to_string_pretty(config) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, text).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn clear_config() {
    let _ = fs::remove_file(config_path());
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

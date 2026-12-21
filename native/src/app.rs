use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Align2, CentralPanel, Color32, Context, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, Ui, vec2,
};
use serde_json::Value;

use crate::api::{
    ApiClient, ApiError, default_server_url, normalize_server_url, spawn_api, spawn_import_queue,
    spawn_login, spawn_ws,
};
use crate::config::{
    AppConfig, ConnectionStore, PlaylistSong, PlaylistStore, UNDO_TOAST_MAX, UNDO_TOAST_MIN,
};
use crate::covers::CoverCache;
use crate::events::{
    ApiTag, AppEvent, MprisCommand, ResolveTarget, SearchHit, ToastLevel, WsStatus,
};
use crate::models::{State, initials};
use crate::widgets::{
    self, ACCENT_LIGHT, BORDER, BORDER_STRONG, CARD_2, DANGER, Icon, TEXT, WARNING,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Player,
    Queue,
    Search,
    Playlists,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Tab::Player => "Player",
            Tab::Queue => "Queue",
            Tab::Search => "Search",
            Tab::Playlists => "Playlists",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Tab::Player => Icon::Headphones,
            Tab::Queue => Icon::Queue,
            Tab::Search => Icon::Search,
            Tab::Playlists => Icon::Playlist,
        }
    }
}

pub enum ModalState {
    None,
    NewPlaylist {
        name: String,
        error: Option<String>,
    },
    AddFromPlaylist,
    AddToPlaylist {
        song: PlaylistSong,
        new_name: String,
        error: Option<String>,
    },
    SaveQueue {
        songs: Vec<PlaylistSong>,
        new_name: String,
    },
    ExportText {
        title: String,
        text: String,
    },
    ImportIds {
        target: IdImportTarget,
        ids_text: String,
        name: String,
        error: Option<String>,
    },
    ImportYoutube {
        url: String,
        name: String,
        error: Option<String>,
    },
}

#[derive(Clone)]
pub enum IdImportTarget {
    NewPlaylist,
    AppendToPlaylist(String),
}

#[derive(Clone)]
pub(crate) struct QueueDragState {
    pub source_number: i64,
    pub source_index: usize,
    pub target_index: usize,
}

#[derive(Clone)]
pub(crate) struct PlaylistSongDragState {
    pub playlist_id: String,
    pub source_index: usize,
    pub target_index: usize,
}

#[derive(Clone)]
pub(crate) struct PlaylistOrderDragState {
    pub source_id: String,
    pub source_index: usize,
    pub target_index: usize,
}

#[derive(Clone)]
pub(crate) struct LocalSeek {
    pub position: f64,
    pub anchor: Instant,
    pub sync_due: Instant,
    pub last_sent: Option<Instant>,
    pub started: Instant,
    pub song_id: Option<String>,
    pub playing: bool,
    pub duration: Option<f64>,
}

#[derive(Clone)]
pub enum ToastAction {
    UndoPlaylistRemove {
        playlist_id: String,
        index: usize,
        song: PlaylistSong,
    },
}

pub struct Toast {
    pub id: u64,
    pub message: String,
    pub level: ToastLevel,
    pub expires_at: Instant,
    pub action: Option<ToastAction>,
}

pub struct App {
    pub(crate) tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    pub(crate) connections: ConnectionStore,
    pub(crate) config: Option<AppConfig>,
    pub(crate) api: Option<ApiClient>,
    ws_stop: Option<Arc<AtomicBool>>,
    pub(crate) ws_generation: u64,
    pub(crate) ws_status: WsStatus,
    state_raw: Option<Value>,
    pub(crate) state: Option<State>,
    pub(crate) state_received_at: Instant,
    pub(crate) tab: Tab,
    pub(crate) toasts: Vec<Toast>,
    next_toast_id: u64,

    pub(crate) login_server: String,
    pub(crate) login_secret: String,
    pub(crate) login_show_server: bool,
    pub(crate) login_view: bool,
    pub(crate) login_is_add: bool,
    pub(crate) login_busy: bool,
    pub(crate) login_error: Option<String>,
    pub(crate) login_notice: Option<String>,
    pub(crate) pref_lyrics_enabled: bool,
    pub(crate) pref_lyrics_translation: bool,

    pub(crate) show_settings: bool,
    pub(crate) undo_toast_seconds: f32,
    pub(crate) lyrics_per_char_cjk: bool,
    pub(crate) lyrics_letter_by_letter: bool,
    pub(crate) scrub_position: Option<f64>,

    pub(crate) lyrics_auto_scroll: bool,
    pub(crate) lyrics_resume_at: Option<Instant>,
    pub(crate) lyrics_last_active: i64,
    pub(crate) lyrics_scroll_pending: bool,
    pub(crate) lyrics_scroll_to_first: bool,
    pub(crate) lyrics_follow: bool,
    pub(crate) lyrics_lines_key: Option<String>,
    lyrics_sync_key: Option<String>,

    pub(crate) queue_page: usize,
    pub(crate) queue_clear_confirm_until: Option<Instant>,
    pub(crate) queue_drag: Option<QueueDragState>,
    pub(crate) playlist_song_drag: Option<PlaylistSongDragState>,
    pub(crate) playlist_order_drag: Option<PlaylistOrderDragState>,
    pub(crate) local_seek: Option<LocalSeek>,

    pub(crate) search_query: String,
    pub(crate) search_busy: bool,
    pub(crate) search_results: Vec<SearchHit>,
    pub(crate) search_request: u64,
    pub(crate) search_seq: u64,
    pub(crate) queue_add_busy: bool,
    pub(crate) page_scroll: bool,
    tray_hide_countdown: u8,
    tray_hidden: bool,
    hyprland_tray_address: Option<String>,
    hyprland_tray_workspace: Option<String>,
    auto_zoom: f32,
    last_min_resize: Option<Instant>,

    pub(crate) playlists: PlaylistStore,
    pub(crate) selected_playlist: Option<String>,
    pub(crate) playlist_delete_confirm_until: Option<Instant>,
    pub(crate) playlist_fetch_busy: bool,
    pub(crate) import_ids_busy: bool,
    pub(crate) modal: ModalState,
    pub(crate) covers: CoverCache,
    mpris_update: Option<async_channel::Sender<crate::mpris::MprisState>>,
    tray_update: Option<async_channel::Sender<crate::tray::TrayState>>,
    last_mpris_key: Option<String>,
    last_mpris_sent: Instant,
    quitting: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        widgets::setup_style(&cc.egui_ctx);
        let (tx, rx) = mpsc::channel();
        let connections = ConnectionStore::load();
        let config = connections.active_config();
        let pref_lyrics_enabled = config.as_ref().map(|c| c.lyrics_enabled).unwrap_or(true);
        let pref_lyrics_translation = config
            .as_ref()
            .map(|c| c.lyrics_translation)
            .unwrap_or(false);
        let login_server = config
            .as_ref()
            .map(|c| c.server_url.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(default_server_url);
        let playlists = PlaylistStore::load();
        let selected_playlist = playlists
            .playlists
            .first()
            .map(|playlist| playlist.id.clone());
        let undo_toast_seconds = connections
            .undo_toast_seconds
            .clamp(UNDO_TOAST_MIN, UNDO_TOAST_MAX);
        let lyrics_per_char_cjk = connections.lyrics_per_char_cjk;
        let lyrics_letter_by_letter = connections.lyrics_letter_by_letter;
        let mpris_update = Some(crate::mpris::start(tx.clone(), cc.egui_ctx.clone()));
        let tray_update = crate::tray::start(tx.clone(), cc.egui_ctx.clone());
        let mut app = Self {
            tx,
            rx,
            connections,
            login_view: config.is_none(),
            login_is_add: false,
            config,
            api: None,
            ws_stop: None,
            ws_generation: 0,
            ws_status: WsStatus::Connecting,
            state_raw: None,
            state: None,
            state_received_at: Instant::now(),
            tab: Tab::Player,
            toasts: Vec::new(),
            next_toast_id: 1,
            login_server,
            login_secret: String::new(),
            login_show_server: true,
            login_busy: false,
            login_error: None,
            login_notice: None,
            pref_lyrics_enabled,
            pref_lyrics_translation,
            show_settings: false,
            undo_toast_seconds,
            lyrics_per_char_cjk,
            lyrics_letter_by_letter,
            scrub_position: None,
            lyrics_auto_scroll: true,
            lyrics_resume_at: None,
            lyrics_last_active: -2,
            lyrics_scroll_pending: false,
            lyrics_scroll_to_first: false,
            lyrics_follow: true,
            lyrics_lines_key: None,
            lyrics_sync_key: None,
            queue_page: 0,
            queue_clear_confirm_until: None,
            queue_drag: None,
            playlist_song_drag: None,
            playlist_order_drag: None,
            local_seek: None,
            search_query: String::new(),
            search_busy: false,
            search_results: Vec::new(),
            search_request: 0,
            search_seq: 0,
            queue_add_busy: false,
            page_scroll: false,
            tray_hide_countdown: 0,
            tray_hidden: false,
            hyprland_tray_address: None,
            hyprland_tray_workspace: None,
            auto_zoom: 1.0,
            last_min_resize: None,
            playlists,
            selected_playlist,
            playlist_delete_confirm_until: None,
            playlist_fetch_busy: false,
            import_ids_busy: false,
            modal: ModalState::None,
            covers: CoverCache::new(),
            mpris_update,
            tray_update,
            last_mpris_key: None,
            last_mpris_sent: Instant::now() - Duration::from_secs(10),
            quitting: false,
        };
        if let Some(config) = app.config.clone() {
            app.api = Some(ApiClient::new(&config));
            app.connect_ws(&cc.egui_ctx);
        }
        app
    }

    pub(crate) fn connect_ws(&mut self, ctx: &Context) {
        if let Some(stop) = self.ws_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        self.ws_generation += 1;
        self.ws_status = WsStatus::Connecting;
        let stop = Arc::new(AtomicBool::new(false));
        self.ws_stop = Some(stop.clone());
        spawn_ws(
            self.tx.clone(),
            ctx.clone(),
            api,
            self.pref_lyrics_enabled,
            self.ws_generation,
            stop,
        );
    }

    pub(crate) fn add_toast(&mut self, message: impl Into<String>, level: ToastLevel) {
        self.add_toast_with_action(
            message,
            level,
            Duration::from_millis(4500),
            None,
        );
    }

    pub(crate) fn add_toast_with_action(
        &mut self,
        message: impl Into<String>,
        level: ToastLevel,
        duration: Duration,
        action: Option<ToastAction>,
    ) {
        if self.toasts.len() >= 4 {
            self.toasts.remove(0);
        }
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(Toast {
            id,
            message: message.into(),
            level,
            expires_at: Instant::now() + duration,
            action,
        });
    }

    pub(crate) fn undo_playlist_remove(
        &mut self,
        playlist_id: &str,
        index: usize,
        song: PlaylistSong,
    ) {
        let Some(playlist) = self.playlists.find_mut(playlist_id) else {
            self.add_toast("That playlist no longer exists.", ToastLevel::Error);
            return;
        };
        let insert_at = index.min(playlist.songs.len());
        let title = song.display_title().to_string();
        playlist.songs.insert(insert_at, song);
        let name = playlist.name.clone();
        self.playlists.save();
        self.add_toast(format!("Restored “{title}” to “{name}”"), ToastLevel::Success);
    }

    pub(crate) fn post(&self, ctx: &Context, path: &str, body: Option<Value>, tag: ApiTag) {
        self.post_timeout(ctx, path, body, tag, None);
    }

    pub(crate) fn post_timeout(
        &self,
        ctx: &Context,
        path: &str,
        body: Option<Value>,
        tag: ApiTag,
        timeout: Option<Duration>,
    ) {
        let Some(api) = self.api.clone() else {
            return;
        };
        spawn_api(
            self.tx.clone(),
            ctx.clone(),
            api,
            "POST",
            path.to_string(),
            body,
            tag,
            timeout,
        );
    }

    pub(crate) fn get(&self, ctx: &Context, path: &str, tag: ApiTag) {
        let Some(api) = self.api.clone() else {
            return;
        };
        spawn_api(
            self.tx.clone(),
            ctx.clone(),
            api,
            "GET",
            path.to_string(),
            None,
            tag,
            None,
        );
    }

    pub(crate) fn delete(&self, ctx: &Context, path: &str) {
        let Some(api) = self.api.clone() else {
            return;
        };
        spawn_api(
            self.tx.clone(),
            ctx.clone(),
            api,
            "DELETE",
            path.to_string(),
            None,
            ApiTag::Silent,
            None,
        );
    }

    pub(crate) fn action(&self, ctx: &Context, path: &str) {
        self.post(ctx, path, None, ApiTag::Silent);
    }

    pub(crate) fn import_queue(
        &self,
        ctx: &Context,
        ids: String,
        mode: &str,
        title: String,
    ) {
        let Some(api) = self.api.clone() else {
            return;
        };
        spawn_import_queue(
            self.tx.clone(),
            ctx.clone(),
            api,
            ids,
            mode.to_string(),
            title,
            Some(Duration::from_secs(300)),
        );
    }

    pub(crate) fn elapsed(&self) -> f64 {
        if let Some(local) = &self.local_seek {
            let mut value = local.position;
            if local.playing {
                value += (Instant::now() - local.anchor).as_secs_f64().max(0.0);
            }
            if let Some(duration) = local.duration.filter(|duration| *duration > 0.0) {
                value = value.min(duration);
            }
            return value.max(0.0);
        }
        let Some(state) = &self.state else {
            return 0.0;
        };
        if state.current.song.is_none() {
            return 0.0;
        }
        let duration = state.duration().filter(|duration| *duration > 0.0);
        let base = state.current.elapsed;
        if state.status != "playing" {
            return base;
        }
        let extra = (Instant::now() - self.state_received_at)
            .as_secs_f64()
            .max(0.0);
        let value = base + extra;
        match duration {
            Some(duration) => value.min(duration),
            None => value,
        }
    }

    fn local_elapsed_at(&self, local: &LocalSeek, now: Instant) -> f64 {
        let mut value = local.position;
        if local.playing {
            value += now.duration_since(local.anchor).as_secs_f64().max(0.0);
        }
        if let Some(duration) = local.duration.filter(|duration| *duration > 0.0) {
            value = value.min(duration);
        }
        value.max(0.0)
    }

    /// Seek locally for immediate UI feedback; the absolute position is sent to
    /// the server after a short debounce and periodically re-synced if needed.
    pub(crate) fn seek_local(&mut self, ctx: &Context, position: f64) {
        let Some(state) = &self.state else {
            return;
        };
        let mut position = position.max(0.0);
        if let Some(duration) = state.duration().filter(|duration| *duration > 0.0) {
            position = position.min(duration);
        }
        let now = Instant::now();
        let song_id = state
            .current
            .song
            .as_ref()
            .and_then(|current| current.song.song_id.clone());
        let duration = state.duration().filter(|duration| *duration > 0.0);
        let debounce = if self.local_seek.is_some() { 240 } else { 400 };
        self.local_seek = Some(LocalSeek {
            position,
            anchor: now,
            sync_due: now + Duration::from_millis(debounce),
            last_sent: None,
            started: now,
            song_id,
            playing: state.status == "playing",
            duration,
        });
        ctx.request_repaint();
    }

    pub(crate) fn seek_local_relative(&mut self, ctx: &Context, delta: f64) {
        let current = self.elapsed();
        self.seek_local(ctx, current + delta);
    }

    pub(crate) fn tick_local_seek(&mut self, ctx: &Context) {
        let now = Instant::now();
        let Some(state) = self.state.clone() else {
            self.local_seek = None;
            return;
        };
        let Some(local) = self.local_seek.clone() else {
            return;
        };
        let current_song = state
            .current
            .song
            .as_ref()
            .and_then(|current| current.song.song_id.as_deref());
        let song_changed = current_song.is_some() && current_song != local.song_id.as_deref();
        if song_changed || now.duration_since(local.started) > Duration::from_secs(8) {
            self.local_seek = None;
            return;
        }
        if now >= local.sync_due {
            let position = {
                let mut value = local.position;
                if local.playing {
                    value += now.duration_since(local.anchor).as_secs_f64().max(0.0);
                }
                if let Some(duration) = local.duration.filter(|duration| *duration > 0.0) {
                    value = value.min(duration);
                }
                value.max(0.0)
            };
            if let Some(active) = self.local_seek.as_mut() {
                active.last_sent = Some(now);
                active.sync_due = now + Duration::from_secs(5);
            }
            self.post(
                ctx,
                "/api/seek",
                Some(serde_json::json!({ "position": position })),
                ApiTag::Silent,
            );
        }
        ctx.request_repaint_after(Duration::from_millis(80));
    }

    fn reconcile_local_seek(&mut self, incoming_elapsed: f64) {
        const RECONCILE_GRACE: Duration = Duration::from_millis(1200);
        let now = Instant::now();
        let Some(local) = self.local_seek.clone() else {
            return;
        };
        let Some(state) = &self.state else {
            return;
        };
        let current_song = state
            .current
            .song
            .as_ref()
            .and_then(|current| current.song.song_id.as_deref());
        if current_song.is_some() && current_song != local.song_id.as_deref() {
            self.local_seek = None;
            return;
        }
        // Ignore temporary idle/zero states while the server processes the seek.
        if now.duration_since(local.started) < RECONCILE_GRACE {
            return;
        }
        if state.status == "idle" {
            return;
        }
        if local.last_sent.is_some() {
            let local_now = self.local_elapsed_at(&local, now);
            if (local_now - incoming_elapsed).abs() <= 1.0 {
                self.local_seek = None;
            }
        }
    }

    pub(crate) fn next_search_id(&mut self) -> u64 {
        self.search_seq += 1;
        self.search_seq
    }

    pub(crate) fn persist_active_config(&mut self) {
        if let Some(config) = self.config.clone() {
            self.connections.upsert(config);
        }
    }

    pub(crate) fn set_local_loop_mode(&mut self, mode: u8) {
        if let Some(state) = &mut self.state {
            state.loop_mode = mode;
        }
        if let Some(Value::Object(object)) = &mut self.state_raw {
            object.insert("loop_mode".to_string(), Value::from(mode));
        }
    }

    pub(crate) fn toggle_lyrics(&mut self, ctx: &Context, enabled: bool) {
        self.pref_lyrics_enabled = enabled;
        if let Some(config) = &mut self.config {
            config.lyrics_enabled = enabled;
        }
        self.persist_active_config();
        if let Some(state) = &mut self.state {
            state.lyrics.enabled = enabled;
            if !enabled {
                state.lyrics.status = "off".to_string();
                state.lyrics.lines.clear();
            } else if state.lyrics.status == "off" {
                state.lyrics.status = "loading".to_string();
            }
        }
        self.post(
            ctx,
            "/api/lyrics",
            Some(serde_json::json!({ "enabled": enabled })),
            ApiTag::Silent,
        );
    }

    pub(crate) fn toggle_translation(&mut self, ctx: &Context) {
        self.pref_lyrics_translation = !self.pref_lyrics_translation;
        if let Some(config) = &mut self.config {
            config.lyrics_translation = self.pref_lyrics_translation;
        }
        self.persist_active_config();
        ctx.request_repaint();
    }

    pub(crate) fn submit_login(&mut self, ctx: &Context) {
        if self.login_busy {
            return;
        }
        let secret = self.login_secret.trim().to_string();
        if secret.is_empty() {
            self.login_error = Some("Enter your access token.".to_string());
            return;
        }
        let raw_server = self.login_server.trim().to_string();
        if raw_server.is_empty() {
            self.login_error =
                Some("Enter the server address, e.g. http://192.168.1.126:8765.".to_string());
            return;
        }
        let server = normalize_server_url(&raw_server);
        self.login_server = server.clone();
        self.login_busy = true;
        self.login_error = None;
        self.login_notice = None;
        spawn_login(self.tx.clone(), ctx.clone(), server, secret);
    }

    fn activate_config(&mut self, ctx: &Context, config: AppConfig, announce: bool) {
        self.pref_lyrics_enabled = config.lyrics_enabled;
        self.pref_lyrics_translation = config.lyrics_translation;
        self.api = Some(ApiClient::new(&config));
        self.connections.set_active(&config.server_url);
        self.config = Some(config.clone());
        self.login_view = false;
        self.login_is_add = false;
        self.show_settings = false;
        self.modal = ModalState::None;
        self.state = None;
        self.state_raw = None;
        self.tab = Tab::Player;
        self.queue_page = 0;
        self.scrub_position = None;
        self.local_seek = None;
        self.queue_drag = None;
        self.playlist_song_drag = None;
        self.playlist_order_drag = None;
        self.search_results.clear();
        self.search_busy = false;
        self.queue_add_busy = false;
        self.connect_ws(ctx);
        if announce {
            self.add_toast(
                format!("Connected to {}", display_server_label(&config.server_url)),
                ToastLevel::Info,
            );
        }
    }

    pub(crate) fn open_add_connection(&mut self) {
        self.login_view = true;
        self.login_is_add = true;
        self.login_server = String::new();
        self.login_secret.clear();
        self.login_show_server = true;
        self.login_busy = false;
        self.login_error = None;
        self.login_notice = None;
        self.show_settings = false;
    }

    pub(crate) fn cancel_add_connection(&mut self) {
        if self.login_is_add && self.config.is_some() {
            self.login_view = false;
            self.login_is_add = false;
            self.login_error = None;
            self.login_notice = None;
            self.login_secret.clear();
        }
    }

    pub(crate) fn switch_connection(&mut self, ctx: &Context, server_url: &str) {
        if self
            .config
            .as_ref()
            .is_some_and(|config| config.server_url == server_url)
        {
            return;
        }
        let Some(config) = self
            .connections
            .connections
            .iter()
            .find(|config| config.server_url == server_url)
            .cloned()
        else {
            return;
        };
        self.activate_config(ctx, config, true);
    }

    pub(crate) fn logout(&mut self, ctx: &Context, notice: Option<String>) {
        if let Some(stop) = self.ws_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.ws_generation += 1;
        let old_url = self.config.take().map(|config| config.server_url);
        self.api = None;
        self.state = None;
        self.state_raw = None;
        self.ws_status = WsStatus::Offline;
        self.local_seek = None;
        self.queue_drag = None;
        self.playlist_song_drag = None;
        self.playlist_order_drag = None;
        self.show_settings = false;
        self.modal = ModalState::None;
        self.login_secret.clear();
        self.login_busy = false;
        self.login_error = None;
        self.login_notice = None;
        self.search_busy = false;
        self.queue_add_busy = false;
        if let Some(url) = old_url.clone() {
            self.connections.remove(&url);
        }
        if let Some(next) = self.connections.active_config() {
            self.activate_config(ctx, next, false);
            if let Some(notice) = notice {
                self.add_toast(notice, ToastLevel::Error);
            }
        } else {
            self.login_server = old_url
                .filter(|url| !url.trim().is_empty())
                .unwrap_or_else(default_server_url);
            self.login_view = true;
            self.login_is_add = false;
            self.login_notice = notice;
        }
    }

    fn handle_event(&mut self, ctx: &Context, event: AppEvent) {
        match event {
            AppEvent::WsStatus { generation, status } => {
                if generation == self.ws_generation {
                    self.ws_status = status;
                }
            }
            AppEvent::WsMessage { generation, value } => {
                if generation == self.ws_generation {
                    self.handle_ws_message(value);
                }
            }
            AppEvent::AuthExpired { generation } => {
                if generation == self.ws_generation {
                    self.logout(ctx, Some("Session expired. Sign in again.".to_string()));
                }
            }
            AppEvent::LoginDone { server_url, result } => {
                self.login_busy = false;
                match result {
                    Ok(token) => {
                        let mut config = self
                            .connections
                            .connections
                            .iter()
                            .find(|config| config.server_url == server_url)
                            .cloned()
                            .unwrap_or_else(|| AppConfig::new(server_url, token.clone()));
                        config.token = token;
                        config.lyrics_enabled = self.pref_lyrics_enabled;
                        config.lyrics_translation = self.pref_lyrics_translation;
                        self.connections.upsert(config.clone());
                        self.login_error = None;
                        self.login_notice = None;
                        self.login_secret.clear();
                        self.activate_config(ctx, config, false);
                    }
                    Err(error) => {
                        self.login_error = Some(error);
                    }
                }
            }
            AppEvent::ApiDone { tag, result } => {
                self.handle_api_done(ctx, tag, result);
            }
            AppEvent::SearchDone { request_id, result } => {
                if request_id == self.search_request {
                    self.search_busy = false;
                    match result {
                        Ok(hits) => self.search_results = hits,
                        Err(error) => self.add_toast(error, ToastLevel::Error),
                    }
                }
            }
            AppEvent::PlaylistFetchDone {
                requested_name,
                result,
            } => {
                self.playlist_fetch_busy = false;
                match result {
                    Ok(fetched) => {
                        let name = if !requested_name.trim().is_empty() {
                            requested_name.trim().to_string()
                        } else if fetched.name.trim().is_empty() {
                            "Imported playlist".to_string()
                        } else {
                            fetched.name.trim().to_string()
                        };
                        let count = fetched.songs.len();
                        let playlist = crate::config::Playlist::new(name.clone(), fetched.songs);
                        let id = playlist.id.clone();
                        self.playlists.playlists.push(playlist);
                        self.playlists.save();
                        self.selected_playlist = Some(id);
                        self.add_toast(
                            format!("Imported “{name}” ({count} songs)"),
                            ToastLevel::Success,
                        );
                    }
                    Err(error) => self.add_toast(error, ToastLevel::Error),
                }
            }
            AppEvent::ResolveIdsDone {
                target,
                songs,
                failed,
            } => {
                self.import_ids_busy = false;
                if songs.is_empty() {
                    self.add_toast("No songs could be resolved.", ToastLevel::Error);
                    return;
                }
                let suffix = if failed > 0 {
                    format!(" ({failed} without metadata)")
                } else {
                    String::new()
                };
                match target {
                    ResolveTarget::NewPlaylist { name } => {
                        let name = if name.trim().is_empty() {
                            "Imported playlist".to_string()
                        } else {
                            name.trim().to_string()
                        };
                        let count = songs.len();
                        let playlist = crate::config::Playlist::new(name.clone(), songs);
                        let id = playlist.id.clone();
                        self.playlists.playlists.push(playlist);
                        self.playlists.save();
                        self.selected_playlist = Some(id);
                        self.add_toast(
                            format!("Created “{name}” ({count} songs){suffix}"),
                            ToastLevel::Success,
                        );
                    }
                    ResolveTarget::AppendToPlaylist { id } => {
                        let Some(playlist) = self.playlists.find_mut(&id) else {
                            self.add_toast("That playlist no longer exists.", ToastLevel::Error);
                            return;
                        };
                        let added = songs.len();
                        playlist.songs.extend(songs);
                        let name = playlist.name.clone();
                        self.playlists.save();
                        self.add_toast(
                            format!("Added {added} song(s) to “{name}”{suffix}"),
                            ToastLevel::Success,
                        );
                    }
                }
            }
            AppEvent::CoverDone { url, result } => match result {
                Ok(bytes) => self.covers.handle_bytes(ctx, url, bytes),
                Err(_) => self.covers.mark_failed(&url),
            },
            AppEvent::MprisCommand(command) => self.handle_mpris_command(ctx, command),
            AppEvent::TrayClosed => {
                self.tray_update = None;
                if self.tray_hidden {
                    self.show_window(ctx);
                }
            }
        }
    }

    fn handle_mpris_command(&mut self, ctx: &Context, command: MprisCommand) {
        match command {
            MprisCommand::PlayPause => self.action(ctx, "/api/toggle"),
            MprisCommand::Play => {
                if let Some(state) = &self.state {
                    if state.status == "paused" {
                        self.action(ctx, "/api/resume");
                    } else if state.status != "playing" {
                        self.action(ctx, "/api/toggle");
                    }
                }
            }
            MprisCommand::Pause | MprisCommand::Stop => {
                if let Some(state) = &self.state {
                    if state.status == "playing" {
                        self.action(ctx, "/api/pause");
                    }
                }
            }
            MprisCommand::Next => self.action(ctx, "/api/skip"),
            MprisCommand::Previous => self.action(ctx, "/api/previous"),
            MprisCommand::Seek(delta) => {
                self.seek_local_relative(ctx, delta);
            }
            MprisCommand::SetPosition(position) => {
                self.seek_local(ctx, position.max(0.0));
            }
            MprisCommand::SetLoop(mode) => {
                self.post(
                    ctx,
                    "/api/loop",
                    Some(serde_json::json!({ "mode": mode })),
                    ApiTag::Silent,
                );
            }
            MprisCommand::Raise => {
                self.show_window(ctx);
            }
            MprisCommand::Quit => {
                self.quitting = true;
                self.tray_hide_countdown = 0;
                self.shutdown_tray();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
                // If the hidden/minimized Wayland surface ignores Close, make
                // sure the process still exits and the tray item disappears.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(1200));
                    std::process::exit(0);
                });
            }
        }
    }

    fn update_mpris(&mut self) {
        let Some(update_tx) = self.mpris_update.clone() else {
            return;
        };
        let snapshot = if let Some(state) = &self.state {
            let song = state.current_song();
            crate::mpris::MprisState {
                status: state.status.clone(),
                in_call: state.in_call(),
                elapsed: self.elapsed(),
                duration: state.duration(),
                song_id: song.and_then(|song| song.song_id.clone()),
                title: song.map(|song| song.title_or_unknown().to_string()),
                artist: song.map(|song| song.artist_or_unknown().to_string()),
                album: song.and_then(|song| song.song_album.clone()),
                cover: song.and_then(|song| song.cover_url()),
                loop_mode: state.loop_mode,
            }
        } else {
            crate::mpris::MprisState::default()
        };
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            snapshot.status,
            snapshot.in_call,
            snapshot.loop_mode,
            snapshot.song_id.as_deref().unwrap_or(""),
            snapshot.title.as_deref().unwrap_or(""),
            snapshot.artist.as_deref().unwrap_or(""),
            snapshot.album.as_deref().unwrap_or(""),
            snapshot.duration.unwrap_or(0.0),
            snapshot.cover.as_deref().unwrap_or(""),
        );
        let now = Instant::now();
        let playing = snapshot.in_call && snapshot.status == "playing" && snapshot.title.is_some();
        let changed = self.last_mpris_key.as_deref() != Some(key.as_str());
        let tick =
            playing && now.duration_since(self.last_mpris_sent) >= Duration::from_millis(500);
        if changed || tick {
            let _ = update_tx.try_send(snapshot.clone());
            if changed {
                if let Some(tray_tx) = &self.tray_update {
                    let title = snapshot
                        .title
                        .clone()
                        .unwrap_or_else(|| "Not playing".to_string());
                    let _ = tray_tx.try_send(crate::tray::TrayState {
                        title,
                        artist: snapshot.artist.clone().unwrap_or_default(),
                        playing: snapshot.in_call
                            && snapshot.status == "playing"
                            && snapshot.title.is_some(),
                        in_call: snapshot.in_call,
                        has_song: snapshot.title.is_some(),
                        shutdown: false,
                    });
                }
            }
            self.last_mpris_key = Some(key);
            self.last_mpris_sent = now;
        }
    }

    fn handle_api_done(&mut self, ctx: &Context, tag: ApiTag, result: Result<Value, ApiError>) {
        if tag_is_play(&tag) {
            self.queue_add_busy = false;
        }
        match result {
            Ok(value) => match tag {
                ApiTag::Play => match value.get("status").and_then(Value::as_str) {
                    Some("playlist") => {
                        let name = value
                            .get("playlist_name")
                            .and_then(Value::as_str)
                            .unwrap_or("Playlist");
                        let count = value.get("count").and_then(Value::as_i64).unwrap_or(0);
                        self.add_toast(
                            format!("Queued playlist “{name}” ({count} songs)"),
                            ToastLevel::Success,
                        );
                    }
                    Some("queued") => {
                        self.add_toast("Added to queue", ToastLevel::Success);
                    }
                    _ => {}
                },
                ApiTag::ExportQueue => {
                    let ids = value
                        .get("ids")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if ids.trim().is_empty() {
                        self.add_toast("The queue is empty.", ToastLevel::Info);
                    } else {
                        self.modal = ModalState::ExportText {
                            title: "Export queue IDs".to_string(),
                            text: ids,
                        };
                    }
                }
                ApiTag::ImportQueue { mode, title } => {
                    let count = value
                        .get("count")
                        .and_then(Value::as_i64)
                        .unwrap_or_else(|| {
                            value
                                .get("count")
                                .and_then(Value::as_u64)
                                .map(|value| value as i64)
                                .unwrap_or(0)
                        });
                    let verb = if mode == "replace" {
                        "Replaced queue with"
                    } else {
                        "Added"
                    };
                    self.add_toast(
                        format!("{verb} “{title}” ({count} songs)"),
                        ToastLevel::Success,
                    );
                }
                ApiTag::InterjectDownloads => {
                    let stopped = value.get("stopped").and_then(Value::as_i64).unwrap_or(0);
                    let finishing = value
                        .get("finishing")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let batches = value
                        .get("stopped_batches")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let message = if stopped == 0 && finishing == 0 && batches == 0 {
                        "No downloads are pending.".to_string()
                    } else if finishing > 0 {
                        if stopped > 0 {
                            format!(
                                "Stopping remaining downloads; finishing {finishing} active first"
                            )
                        } else {
                            "Finishing the active download before stopping…".to_string()
                        }
                    } else if stopped > 0 {
                        format!("Stopped {stopped} queued download(s).")
                    } else {
                        format!("Stopped {batches} download batch(es).")
                    };
                    self.add_toast(message, ToastLevel::Info);
                }
                ApiTag::ToastOnSuccess(message) => {
                    self.add_toast(message, ToastLevel::Success);
                }
                ApiTag::Silent => {}
            },
            Err(error) => {
                if error.is_unauthorized() {
                    self.logout(ctx, Some("Session expired. Sign in again.".to_string()));
                } else {
                    self.add_toast(error.message, ToastLevel::Error);
                }
            }
        }
        let _ = ctx;
    }

    fn handle_ws_message(&mut self, value: Value) {
        match value.get("type").and_then(Value::as_str) {
            Some("state") => {
                let Some(incoming) = value.get("state") else {
                    return;
                };
                let partial = value
                    .get("partial")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let has_current = incoming.get("current").is_some();
                let merged = if partial {
                    let mut base = self
                        .state_raw
                        .clone()
                        .unwrap_or_else(|| Value::Object(Default::default()));
                    if let (Some(base_obj), Some(incoming_obj)) =
                        (base.as_object_mut(), incoming.as_object())
                    {
                        for (key, entry) in incoming_obj {
                            base_obj.insert(key.clone(), entry.clone());
                        }
                    }
                    base
                } else {
                    incoming.clone()
                };
                if !partial || has_current {
                    self.state_received_at = Instant::now();
                }
                self.state_raw = Some(merged.clone());
                match serde_json::from_value::<State>(merged) {
                    Ok(state) => {
                        let server_enabled = state.lyrics.enabled;
                        let mut changed = false;
                        if let Some(config) = &mut self.config {
                            if config.lyrics_enabled != server_enabled {
                                config.lyrics_enabled = server_enabled;
                                changed = true;
                            }
                        }
                        if changed {
                            self.pref_lyrics_enabled = server_enabled;
                            self.persist_active_config();
                        }
                        let incoming_elapsed = state.current.elapsed;
                        self.state = Some(state);
                        self.reconcile_local_seek(incoming_elapsed);
                    }
                    Err(error) => {
                        eprintln!("[native] could not decode state: {error}");
                    }
                }
            }
            Some("notice") => {
                let Some(message) = value.get("message").and_then(Value::as_str) else {
                    return;
                };
                let level = match value.get("level").and_then(Value::as_str) {
                    Some("error") => ToastLevel::Error,
                    Some("success") => ToastLevel::Success,
                    _ => ToastLevel::Info,
                };
                self.add_toast(message.to_string(), level);
            }
            _ => {}
        }
    }

    fn maybe_sync_lyrics(&mut self) {
        let now = Instant::now();
        if !self.lyrics_auto_scroll {
            if let Some(resume_at) = self.lyrics_resume_at {
                if now >= resume_at {
                    self.lyrics_auto_scroll = true;
                    self.lyrics_resume_at = None;
                    self.lyrics_last_active = -2;
                    self.lyrics_scroll_pending = true;
                }
            }
        }
        let Some(state) = &self.state else {
            return;
        };
        let song = state.current.song.as_ref().map(|current| &current.song);
        let song_id = song.and_then(|song| song.song_id.as_deref()).unwrap_or("");
        let lines_key = format!(
            "{song_id}:{}:{}",
            state.lyrics.status,
            state.lyrics.lines.len()
        );
        if self.lyrics_lines_key.as_deref() != Some(lines_key.as_str()) {
            self.lyrics_lines_key = Some(lines_key);
            self.lyrics_auto_scroll = true;
            self.lyrics_resume_at = None;
            self.lyrics_last_active = -2;
            self.lyrics_scroll_pending = false;
            self.lyrics_scroll_to_first = true;
        }
        if state.lyrics.status != "ready" || state.lyrics.lines.is_empty() {
            return;
        }
        let Some(song) = song else {
            return;
        };
        let title = if song.song_name.trim().is_empty() {
            "Unknown title"
        } else {
            song.song_name.trim()
        };
        let artist = if song.song_artist.trim().is_empty() {
            "Unknown artist"
        } else {
            song.song_artist.trim()
        };
        let offset = state.lyrics.offset.unwrap_or(0.0);
        let lines: Vec<(f64, String)> = state
            .lyrics
            .lines
            .iter()
            .map(|line| (line.time, line.text.clone()))
            .collect();
        let key = format!(
            "{song_id}|{title}|{artist}|{offset}|{}",
            lines
                .iter()
                .map(|(time, text)| format!("{time}:{text}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        if self.lyrics_sync_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.lyrics_sync_key = Some(key);
        crate::lyrics_sync::sync_lyrics(title, artist, offset, &lines);
    }

    pub(crate) fn poll_events(&mut self, ctx: &Context) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle_event(ctx, event);
        }
    }

    fn draw_topbar(&mut self, ui: &mut Ui, ctx: &Context) {
        let width = ctx.content_rect().width();
        let state = self.state.clone();
        let total = state.as_ref().map(|s| s.queue.total).unwrap_or(0);
        let display_name = state
            .as_ref()
            .and_then(|s| s.user.as_ref())
            .and_then(|u| u.display_name.clone());
        let show_topnav = width >= 880.0;
        let tabs = [Tab::Player, Tab::Queue, Tab::Search, Tab::Playlists];
        let badge_for = |tab: Tab| {
            if tab == Tab::Queue && total > 0 {
                Some(total)
            } else {
                None
            }
        };
        let nav_total: f32 = tabs
            .iter()
            .map(|tab| widgets::nav_button_width(ui, tab.label(), badge_for(*tab)))
            .sum::<f32>()
            + 12.0;
        let nav_container_width = nav_total + 8.0;

        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            widgets::logo_mark(ui, 30.0);
            ui.label(
                RichText::new("Discord Music Remote")
                    .size(15.0)
                    .variation("wght", 800.0)
                    .color(TEXT),
            );
            if show_topnav {
                let right_estimate = 120.0;
                let cursor_left = ui.cursor().left();
                let max_gap =
                    (ui.max_rect().right() - cursor_left - right_estimate - nav_container_width)
                        .max(0.0);
                let centered_gap = (width * 0.5 - cursor_left - nav_container_width * 0.5).max(0.0);
                let gap = (centered_gap.min(max_gap) - ui.spacing().item_spacing.x).max(8.0);
                ui.add_space(gap);
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 10))
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(22)
                    .inner_margin(Margin::symmetric(4, 4))
                    .show(ui, |ui| {
                        ui.set_height(36.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for tab in tabs {
                            let badge = badge_for(tab);
                            if widgets::nav_button(
                                ui,
                                tab.icon(),
                                tab.label(),
                                self.tab == tab,
                                badge,
                            )
                            .clicked()
                            {
                                self.tab = tab;
                            }
                        }
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let avatar = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click()).1;
                let hovered = avatar.hovered();
                let painter = ui.painter();
                painter.circle_filled(
                    avatar.rect.center(),
                    19.0,
                    if hovered {
                        Color32::from_rgb(35, 44, 63)
                    } else {
                        CARD_2
                    },
                );
                painter.circle_stroke(avatar.rect.center(), 19.0, Stroke::new(1.0, BORDER_STRONG));
                painter.text(
                    avatar.rect.center(),
                    Align2::CENTER_CENTER,
                    initials(display_name.as_deref()),
                    egui::FontId::proportional(11.5),
                    TEXT,
                );
                if avatar.clicked() {
                    self.show_settings = true;
                }
                ui.add_space(4.0);
                self.draw_connection_pill(ui, width >= 768.0);
            });
        });
    }

    fn draw_connection_pill(&self, ui: &mut Ui, show_label: bool) {
        let (color, label) = match self.ws_status {
            WsStatus::Online => (ACCENT_LIGHT, "Live"),
            WsStatus::Connecting => (WARNING, "Connecting"),
            WsStatus::Reconnecting => (WARNING, "Reconnecting"),
            WsStatus::Offline => (DANGER, "Offline"),
        };
        let font = egui::FontId::new(11.5, egui::FontFamily::Proportional);
        let text = if show_label { label } else { "" };
        let galley = if show_label {
            Some(widgets::weighted_galley(
                ui.painter(),
                text,
                font.clone(),
                color,
                600.0,
            ))
        } else {
            None
        };
        let width = if let Some(galley) = &galley {
            galley.size().x + 32.0
        } else {
            26.0
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(14),
            Color32::from_rgba_unmultiplied_const(255, 255, 255, 10),
        );
        painter.rect_stroke(
            rect,
            egui::CornerRadius::same(14),
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        let dot_center = egui::pos2(rect.left() + 12.0, rect.center().y);
        painter.circle_filled(dot_center, 3.5, color);
        if let Some(galley) = galley {
            painter.galley(
                egui::pos2(rect.left() + 20.0, rect.center().y - galley.size().y * 0.5),
                galley,
                color,
            );
        }
    }

    fn apply_auto_scale(&mut self, ctx: &Context) {
        // Scale proportionally with the window, using the reference window
        // size at which the current UI scale was chosen. Clamp the minimum so
        // controls never become too small to use comfortably.
        const REFERENCE_WIDTH: f32 = 2446.0;
        const REFERENCE_HEIGHT: f32 = 1376.0;
        const REFERENCE_ZOOM: f32 = 1.5;
        const MIN_ZOOM: f32 = 0.9;
        const MAX_ZOOM: f32 = 2.25;
        let zoom = ctx.zoom_factor();
        let size = ctx.content_rect().size();
        if size.x <= 1.0 || size.y <= 1.0 {
            return;
        }
        // `size` is in logical points; multiplying by zoom gives a
        // zoom-independent window size (physical pixels divided by OS scale).
        let window_w = size.x * zoom;
        let window_h = size.y * zoom;
        let ratio = (window_w / REFERENCE_WIDTH).min(window_h / REFERENCE_HEIGHT);
        let desired = (REFERENCE_ZOOM * ratio).clamp(MIN_ZOOM, MAX_ZOOM);
        if (desired - zoom).abs() > 0.01 {
            ctx.set_zoom_factor(desired);
            ctx.request_repaint();
        }
        self.auto_zoom = desired;
    }

    fn enforce_min_window(&mut self, ctx: &Context) {
        let ppp = ctx.pixels_per_point().max(0.1);
        let size = ctx.content_rect().size();
        let physical = size * ppp;
        if physical.x <= 1.0 || physical.y <= 1.0 {
            return;
        }
        // Keep a sensible minimum physical window size regardless of UI scale.
        let min_width = 720.0;
        let min_height = 600.0;
        if physical.x < min_width - 1.0 || physical.y < min_height - 1.0 {
            let due = self
                .last_min_resize
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
            if due {
                let want = vec2(
                    physical.x.max(min_width) / ppp,
                    physical.y.max(min_height) / ppp,
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(
                    min_width / ppp,
                    min_height / ppp,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                self.last_min_resize = Some(Instant::now());
            }
        } else {
            self.last_min_resize = None;
        }
    }

    fn show_window(&mut self, ctx: &Context) {
        let was_hidden = self.tray_hidden;
        self.tray_hide_countdown = 0;
        self.tray_hidden = false;
        if was_hidden {
            self.hyprland_restore_from_tray();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn shutdown_tray(&mut self) {
        if let Some(tray_tx) = self.tray_update.take() {
            let _ = tray_tx.try_send(crate::tray::TrayState {
                shutdown: true,
                ..Default::default()
            });
        }
    }

    fn find_hyprland_window_info() -> Option<(String, String)> {
        let output = std::process::Command::new("hyprctl")
            .args(["clients", "-j"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value: Value = serde_json::from_slice(&output.stdout).ok()?;
        let pid = std::process::id() as i64;
        for client in value.as_array()? {
            if client.get("pid").and_then(Value::as_i64) == Some(pid) {
                let address = client.get("address").and_then(Value::as_str)?;
                let workspace = client
                    .get("workspace")
                    .and_then(|w| w.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("e+0");
                return Some((address.to_string(), workspace.to_string()));
            }
        }
        None
    }

    fn hyprland_hide_to_tray(&mut self) -> bool {
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
            return false;
        }
        let info = Self::find_hyprland_window_info();
        let address = self
            .hyprland_tray_address
            .clone()
            .or_else(|| info.as_ref().map(|(address, _)| address.clone()));
        let workspace = info
            .as_ref()
            .map(|(_, workspace)| workspace.clone())
            .or_else(|| self.hyprland_tray_workspace.clone());
        let Some(address) = address else {
            return false;
        };
        let command = format!(
            "return hl.dispatch(hl.dsp.window.move({{ window = \"address:{address}\", workspace = \"special:discord-music-remote\", follow = false }}))"
        );
        let ok = std::process::Command::new("hyprctl")
            .arg("eval")
            .arg(command)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        if ok {
            self.hyprland_tray_address = Some(address);
            if workspace.is_some() {
                self.hyprland_tray_workspace = workspace;
            }
        }
        ok
    }

    fn hyprland_restore_from_tray(&mut self) {
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
            return;
        }
        let info = Self::find_hyprland_window_info();
        let address = self
            .hyprland_tray_address
            .clone()
            .or_else(|| info.as_ref().map(|(address, _)| address.clone()));
        let workspace = self
            .hyprland_tray_workspace
            .clone()
            .or_else(|| info.as_ref().map(|(_, workspace)| workspace.clone()))
            .unwrap_or_else(|| "e+0".to_string());
        let Some(address) = address else {
            return;
        };
        let workspace = workspace.replace('"', "\\\"");
        let move_command = format!(
            "return hl.dispatch(hl.dsp.window.move({{ window = \"address:{address}\", workspace = \"{workspace}\", follow = true }}))"
        );
        let _ = std::process::Command::new("hyprctl")
            .arg("eval")
            .arg(move_command)
            .output();
        let focus_command = format!(
            "return hl.dispatch(hl.dsp.focus({{ window = \"address:{address}\" }}))"
        );
        let _ = std::process::Command::new("hyprctl")
            .arg("eval")
            .arg(focus_command)
            .output();
        self.hyprland_tray_address = Some(address);
    }

    fn hide_window_to_tray(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        // winit's `set_visible(false)` is not reliable on Wayland. On Hyprland
        // moving to a hidden special workspace is enough; avoid also minimizing
        // because Wayland does not reliably support un-minimizing later.
        let hypr_hidden = self.hyprland_hide_to_tray();
        if !hypr_hidden {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        self.tray_hidden = true;
        ctx.request_repaint();
    }

    fn update_repaint(&self, ctx: &Context) {
        let playing = self
            .state
            .as_ref()
            .map(|state| state.status == "playing")
            .unwrap_or(false);
        let prompt_active = self
            .state
            .as_ref()
            .map(|state| !state.prompts.is_empty())
            .unwrap_or(false);
        if playing && self.tab == Tab::Player {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if playing || prompt_active {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.login_busy
            || self.playlist_fetch_busy
            || self.import_ids_busy
            || self.search_busy
            || self.queue_add_busy
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}

fn tag_is_play(tag: &ApiTag) -> bool {
    matches!(tag, ApiTag::Play)
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_events(ctx);
        self.tick_local_seek(ctx);
        let now = Instant::now();
        self.toasts.retain(|toast| toast.expires_at > now);
        self.maybe_sync_lyrics();
        self.update_mpris();
        if let Some(state) = &self.state {
            if state.status == "playing" && state.in_call() {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        if ctx.input(|input| input.viewport().close_requested())
            && !self.quitting
            && self.tray_update.is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.tray_hide_countdown = 2;
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.tray_hide_countdown > 0 {
            self.tray_hide_countdown -= 1;
            if self.tray_hide_countdown == 0 {
                self.hide_window_to_tray(&ctx);
            } else {
                ctx.request_repaint();
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Q) && i.modifiers.command) {
            if self.tray_update.is_some() {
                // Ctrl+Q closes the window to the tray; use Quit in the tray
                // menu to fully exit the app.
                self.tray_hide_countdown = 2;
                ctx.request_repaint();
            } else {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.enforce_min_window(&ctx);
        self.apply_auto_scale(&ctx);
        self.poll_events(&ctx);
        self.tick_local_seek(&ctx);
        let now = Instant::now();
        self.toasts.retain(|toast| toast.expires_at > now);
        if let Some(until) = self.queue_clear_confirm_until {
            if now >= until {
                self.queue_clear_confirm_until = None;
            }
        }
        if let Some(until) = self.playlist_delete_confirm_until {
            if now >= until {
                self.playlist_delete_confirm_until = None;
            }
        }
        self.maybe_sync_lyrics();

        if self.login_view || self.config.is_none() || self.api.is_none() {
            self.update_mpris();
            self.draw_login(ui);
            self.draw_toasts(&ctx);
            self.update_repaint(&ctx);
            return;
        }
        if self.state.is_none() {
            self.update_mpris();
            self.draw_boot(ui);
            self.draw_toasts(&ctx);
            self.update_repaint(&ctx);
            return;
        }

        let topbar_response = egui::Panel::top("topbar")
            .exact_size(62.0)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::symmetric(18, 0)))
            .show(ui, |ui| {
                widgets::paint_app_background_window(ui, ctx.content_rect());
                self.draw_topbar(ui, &ctx);
            });
        ui.painter().hline(
            topbar_response.response.rect.x_range(),
            topbar_response.response.rect.bottom() - 0.5,
            Stroke::new(1.0, BORDER),
        );

        let width = ctx.content_rect().width();
        if width < 880.0 {
            egui::Panel::bottom("bottom-nav")
                .exact_size(64.0)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied_const(10, 13, 19, 240))
                        .inner_margin(Margin::symmetric(8, 5)),
                )
                .show(ui, |ui| {
                    let state = self.state.clone();
                    let total = state.as_ref().map(|s| s.queue.total).unwrap_or(0);
                    ui.columns(4, |columns| {
                        for (index, tab) in [Tab::Player, Tab::Queue, Tab::Search, Tab::Playlists]
                            .into_iter()
                            .enumerate()
                        {
                            let badge = if tab == Tab::Queue && total > 0 {
                                Some(total)
                            } else {
                                None
                            };
                            if widgets::bottom_nav_button(
                                &mut columns[index],
                                tab.icon(),
                                tab.label(),
                                self.tab == tab,
                                badge,
                            )
                            .clicked()
                            {
                                self.tab = tab;
                            }
                        }
                    });
                });
        }

        CentralPanel::default()
            .frame(Frame::new().fill(Color32::TRANSPARENT))
            .show(ui, |ui| {
                widgets::paint_app_background_window(ui, ctx.content_rect());
                let avail = ui.available_width();
                let max_content = match self.tab {
                    Tab::Player => 1280.0,
                    Tab::Queue => 1080.0,
                    Tab::Search => 1080.0,
                    Tab::Playlists => 1120.0,
                };
                let content_width = ((avail - 28.0).max(0.0)).min(max_content);
                let side = ((avail - content_width) * 0.5).max(0.0);
                let viewport_height = ui.available_height();
                let small_window = viewport_height < 560.0;
                self.page_scroll = small_window;
                if small_window {
                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.allocate_ui_with_layout(
                                    vec2(content_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.add_space(16.0);
                                        match self.tab {
                                            Tab::Player => self.draw_player_tab(ui, &ctx),
                                            Tab::Queue => self.draw_queue_tab(ui, &ctx),
                                            Tab::Search => self.draw_search_tab(ui, &ctx),
                                            Tab::Playlists => self.draw_playlists_tab(ui, &ctx),
                                        }
                                        ui.add_space(16.0);
                                    },
                                );
                            });
                        });
                } else {
                    ui.horizontal(|ui| {
                        ui.add_space(side);
                        ui.allocate_ui_with_layout(
                            vec2(content_width, viewport_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add_space(16.0);
                                match self.tab {
                                    Tab::Player => self.draw_player_tab(ui, &ctx),
                                    Tab::Queue => self.draw_queue_tab(ui, &ctx),
                                    Tab::Search => self.draw_search_tab(ui, &ctx),
                                    Tab::Playlists => self.draw_playlists_tab(ui, &ctx),
                                }
                            },
                        );
                    });
                }
            });

        self.update_mpris();
        self.draw_modals(&ctx);
        self.draw_prompt(&ctx);
        self.draw_toasts(&ctx);
        self.update_repaint(&ctx);
    }
}

pub(crate) fn display_server_label(server_url: &str) -> String {
    let trimmed = server_url.trim();
    let stripped = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    stripped.trim_end_matches('/').to_string()
}

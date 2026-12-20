use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc::Sender;

use egui::Context;
use serde_json::Value;

use crate::config::{PlaylistSong, thumbnail_url};
use crate::events::{AppEvent, FetchedPlaylist, ResolveTarget, SearchHit};

fn yt_dlp_command(args: &[String]) -> Result<String, String> {
    let output = Command::new("yt-dlp").args(args).output().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            "yt-dlp was not found on PATH. Install yt-dlp to search and import playlists."
                .to_string()
        } else {
            format!("Could not run yt-dlp: {err}")
        }
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("yt-dlp exited with an error.");
        return Err(detail.trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn value_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    })
}

fn entry_id(entry: &Value) -> Option<String> {
    if let Some(id) = value_str(entry, &["id"]) {
        if id.len() >= 6 && !id.contains('/') {
            return Some(id.to_string());
        }
    }
    let url = value_str(entry, &["webpage_url", "url"])?;
    if let Ok(parsed) = url::Url::parse(url) {
        if let Some((_, id)) = parsed.query_pairs().find(|(key, _)| key == "v") {
            return Some(id.into_owned());
        }
        if parsed.host_str().unwrap_or("").ends_with("youtu.be") {
            if let Some(segment) = parsed.path_segments().and_then(|mut s| s.next()) {
                if !segment.is_empty() {
                    return Some(segment.to_string());
                }
            }
        }
    }
    None
}

fn entry_artist(entry: &Value) -> String {
    value_str(entry, &["artist", "creator", "uploader", "channel"])
        .unwrap_or("Unknown artist")
        .to_string()
}

fn entry_title(entry: &Value, id: &str) -> String {
    value_str(entry, &["title"]).unwrap_or(id).to_string()
}

fn entry_to_song(entry: &Value) -> Option<PlaylistSong> {
    let id = entry_id(entry)?;
    let title = entry_title(entry, &id);
    let artist = entry_artist(entry);
    Some(PlaylistSong::new(
        id.clone(),
        title,
        artist,
        thumbnail_url(&id),
    ))
}

fn entry_to_hit(entry: &Value) -> Option<SearchHit> {
    let id = entry_id(entry)?;
    let title = entry_title(entry, &id);
    let artist = entry_artist(entry);
    let cover = thumbnail_url(&id).unwrap_or_default();
    let duration = entry.get("duration").and_then(Value::as_f64);
    Some(SearchHit {
        id,
        title,
        artist,
        cover,
        duration,
    })
}

pub fn search(query: &str, limit: usize) -> Result<Vec<SearchHit>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("Enter a search query.".to_string());
    }
    let args = vec![
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        "--no-warnings".to_string(),
        "--skip-download".to_string(),
        "--socket-timeout".to_string(),
        "10".to_string(),
        format!("ytsearch{}:{query}", limit.max(1)),
    ];
    let stdout = yt_dlp_command(&args)?;
    let value: Value = serde_json::from_str(&stdout)
        .map_err(|err| format!("Could not parse yt-dlp search results: {err}"))?;
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| value.as_array().cloned())
        .unwrap_or_default();
    let hits = entries
        .iter()
        .filter_map(entry_to_hit)
        .take(limit.max(1))
        .collect();
    Ok(hits)
}

pub fn fetch_playlist(url: &str) -> Result<FetchedPlaylist, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("Paste a YouTube playlist link.".to_string());
    }
    let args = vec![
        "--flat-playlist".to_string(),
        "--dump-single-json".to_string(),
        "--no-warnings".to_string(),
        "--skip-download".to_string(),
        "--socket-timeout".to_string(),
        "10".to_string(),
        url.to_string(),
    ];
    let stdout = yt_dlp_command(&args)?;
    let value: Value = serde_json::from_str(&stdout)
        .map_err(|err| format!("Could not parse yt-dlp playlist data: {err}"))?;
    let mut songs = Vec::new();
    if let Some(entries) = value.get("entries").and_then(Value::as_array) {
        for entry in entries {
            if let Some(song) = entry_to_song(entry) {
                songs.push(song);
            }
        }
    }
    if songs.is_empty() {
        if let Some(song) = entry_to_song(&value) {
            songs.push(song);
        }
    }
    if songs.is_empty() {
        return Err("That link did not contain any YouTube videos.".to_string());
    }
    let name = value_str(&value, &["title"])
        .map(str::to_string)
        .unwrap_or_else(|| "Imported playlist".to_string());
    Ok(FetchedPlaylist { name, songs })
}

pub fn resolve_ids(ids: &[String]) -> (Vec<PlaylistSong>, usize) {
    if ids.is_empty() {
        return (Vec::new(), 0);
    }
    let mut metadata: HashMap<String, (String, String)> = HashMap::new();
    for chunk in ids.chunks(50) {
        let mut args = vec![
            "--flat-playlist".to_string(),
            "--dump-json".to_string(),
            "--no-warnings".to_string(),
            "--skip-download".to_string(),
            "--socket-timeout".to_string(),
            "10".to_string(),
        ];
        for id in chunk {
            args.push(format!("https://www.youtube.com/watch?v={id}"));
        }
        if let Ok(stdout) = yt_dlp_command(&args) {
            for line in stdout.lines() {
                let Ok(value) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let Some(id) = entry_id(&value) else {
                    continue;
                };
                let title = entry_title(&value, &id);
                let artist = entry_artist(&value);
                metadata.insert(id, (title, artist));
            }
        }
    }
    let mut songs = Vec::with_capacity(ids.len());
    let mut failed = 0;
    for id in ids {
        if let Some((title, artist)) = metadata.get(id) {
            songs.push(PlaylistSong::new(
                id.clone(),
                title.clone(),
                artist.clone(),
                thumbnail_url(id),
            ));
        } else {
            failed += 1;
            songs.push(PlaylistSong::new(
                id.clone(),
                id.clone(),
                "Unknown artist",
                thumbnail_url(id),
            ));
        }
    }
    (songs, failed)
}

pub fn spawn_search(tx: Sender<AppEvent>, ctx: Context, request_id: u64, query: String) {
    std::thread::spawn(move || {
        let result = search(&query, 10);
        let _ = tx.send(AppEvent::SearchDone { request_id, result });
        ctx.request_repaint();
    });
}

pub fn spawn_fetch_playlist(
    tx: Sender<AppEvent>,
    ctx: Context,
    url: String,
    requested_name: String,
) {
    std::thread::spawn(move || {
        let result = fetch_playlist(&url);
        let _ = tx.send(AppEvent::PlaylistFetchDone {
            requested_name,
            result,
        });
        ctx.request_repaint();
    });
}

pub fn spawn_resolve_ids(
    tx: Sender<AppEvent>,
    ctx: Context,
    target: ResolveTarget,
    ids: Vec<String>,
) {
    std::thread::spawn(move || {
        let (songs, failed) = resolve_ids(&ids);
        let _ = tx.send(AppEvent::ResolveIdsDone {
            target,
            songs,
            failed,
        });
        ctx.request_repaint();
    });
}

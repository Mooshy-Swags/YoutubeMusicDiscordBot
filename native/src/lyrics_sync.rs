use std::fs;
use std::path::{Path, PathBuf};

fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
}

fn expand_home(value: &str) -> PathBuf {
    let value = value.trim();
    if value == "~" {
        return home_dir();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(value)
}

fn lyrics_dir_override() -> Option<String> {
    std::env::var("DISCORD_MUSIC_LYRICS_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("LYRICS_SYNC_DIR")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
}

pub fn is_caelestia_running() -> bool {
    let proc_root = Path::new("/proc");
    let Ok(entries) = fs::read_dir(proc_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(raw) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let text = String::from_utf8_lossy(&raw);
        let args: Vec<&str> = text.split('\0').filter(|arg| !arg.is_empty()).collect();
        let Some(exe_arg) = args.first() else {
            continue;
        };
        let exe = Path::new(exe_arg)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_lowercase();
        let looks_like_shell = exe == "qs" || exe == "quickshell" || exe.contains("caelestia");
        if !looks_like_shell {
            continue;
        }
        if exe.contains("caelestia") {
            return true;
        }
        if args
            .iter()
            .skip(1)
            .any(|arg| arg.to_lowercase().contains("caelestia"))
        {
            return true;
        }
    }
    false
}

pub fn resolve_lyrics_dir() -> PathBuf {
    if let Some(override_dir) = lyrics_dir_override() {
        return expand_home(&override_dir);
    }
    let home = home_dir();
    let candidates = [
        home.join(".config/caelestia/shell.json"),
        home.join(".config/caelestia/shell/config.json"),
        home.join(".config/caelestia/config.json"),
    ];
    for file in candidates {
        let Ok(raw) = fs::read_to_string(file) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if let Some(dir) = value
            .get("paths")
            .and_then(|paths| paths.get("lyricsDir"))
            .and_then(serde_json::Value::as_str)
        {
            if !dir.trim().is_empty() {
                return expand_home(dir);
            }
        }
    }
    home.join("Music/lyrics")
}

fn sanitize_part(value: &str) -> String {
    value.replace(['/', '\0'], "_")
}

fn format_lrc_time(seconds: f64) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let minutes = (total / 60.0).floor() as u64;
    let secs = total - (minutes as f64) * 60.0;
    format!("[{minutes:02}:{secs:05.2}]")
}

pub fn build_lrc(artist: &str, title: &str, offset: f64, lines: &[(f64, String)]) -> String {
    let mut rows = vec![format!("[ar:{artist}]"), format!("[ti:{title}]")];
    for (time, text) in lines {
        let adjusted = *time - offset;
        let text = text.replace("\r\n", " ").replace('\n', " ");
        rows.push(format!("{}{}", format_lrc_time(adjusted), text));
    }
    let mut out = rows.join("\n");
    out.push('\n');
    out
}

/// Write the current lyrics to Caelestia's lyrics directory when Caelestia is
/// running (or an explicit lyrics directory override is configured).
pub fn sync_lyrics(
    title: &str,
    artist: &str,
    offset: f64,
    lines: &[(f64, String)],
) -> Option<PathBuf> {
    if title.trim().is_empty() || lines.is_empty() {
        return None;
    }
    if lyrics_dir_override().is_none() && !is_caelestia_running() {
        return None;
    }
    let dir = resolve_lyrics_dir();
    let file_path = dir.join(format!(
        "{} - {}.lrc",
        sanitize_part(artist),
        sanitize_part(title)
    ));
    let content = build_lrc(artist, title, offset, lines);
    if let Ok(existing) = fs::read_to_string(&file_path) {
        if existing == content {
            return Some(file_path);
        }
    }
    fs::create_dir_all(&dir).ok()?;
    let tmp = file_path.with_extension("lrc.tmp");
    fs::write(&tmp, content).ok()?;
    fs::rename(&tmp, &file_path).ok()?;
    Some(file_path)
}

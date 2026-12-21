# Discord Music Remote — Native (Rust)

A lightweight native Linux desktop client for Discord Music Remote, built with
`eframe`/`egui` and D-Bus (`mpris-server`). It talks to the same local API as the
web/PWA and Electron apps and uses the same dark visual style.

## Features

- **Login & connections:** server address plus master password or personal
  token, saved locally with WebSocket reconnect and session-expiry logout.
  Multiple server connections can be added/switched from the account icon
  (Settings → Connection). The interface scales automatically from a reference
  window size with a readable minimum scale.
- **Player:** cover art with a border-colour sampled glow, progress bar with
  local/optimistic seeking, previous/next, ±15 s seek, play/pause, loop control
  (off / playlist / song) as a transport icon, "Open on YouTube", "Save to
  playlist", and a centered player view when lyrics are disabled. Seek actions
  update immediately and sync to the server after a short debounce with a
  reconciliation buffer.
- **Lyrics:** live synced lyrics with smooth active-line transitions, accent
  glow on the current word, readings/translations toggle, permanent **Jump to
  current line** button, eye follow toggle, and automatic jump to the first
  line on song change. Settings → Lyrics has **Show lyrics** and **Lyrics
  highlighting** toggles (per-character CJK on by default; optional
  letter-by-letter for all languages; tokenization is local to the app).
  Caelestia `.lrc` export activates only when Caelestia is detected running or
  `DISCORD_MUSIC_LYRICS_DIR` is set.
- **Queue:** continuous scrollable list (no pagination) with drag-and-drop
  reordering, live reorder preview and a lifted drag card; per-song add to
  playlist/trash actions; local **Export IDs**, **Save queue**, **Add from
  playlist**, **Clear** with confirmation, and download/playlist progress
  cards with an **Interject** action that finishes the active download before
  stopping the remaining batch.
- **Search:** local `yt-dlp` metadata search (no audio download) with results
  that can be added to the queue or to a playlist; URLs, playlist links and
  comma-separated ID chains are accepted directly.
- **Playlists (local):** multiple playlists stored locally with each song's ID,
  title, artist and cover art (cover = first song's art). Create/import with a
  blank or prefilled name, import the queue, an ID chain, or a full YouTube
  playlist link; rename playlists; duplicate songs and names are allowed; drag
  songs and sidebar playlists to reorder; removed songs show a timed Undo
  notification (duration adjustable in Settings); **Replace queue** /
  **Append to queue** send the ID chain to the bot (falling back safely on
  older servers); **Export IDs** / **Import IDs** use the comma-separated chain
  format.
- **Desktop integration:** MPRIS media player
  (`org.mpris.MediaPlayer2.discordmusicremote`, fallback
  `org.mpris.MediaPlayer2.discordmusicremote.native`) with
  `DesktopEntry=discord-music-remote-native`; system tray with playback and
  show/quit actions; closing the window or Ctrl+Q hides to tray (Hyprland
  hidden workspace or minimize fallback) while tray Quit exits; app-menu entry
  classified as a music app (`AudioVideo;Audio;Player;Music`).
- **Responsive layout:** two-column player/lyrics layout on wide windows, and a
  compact layout with bottom navigation on narrow windows. The Playlists tab
  uses a tall resizable layout with internally scrolling lists.

## Requirements

- Rust 1.85+ (tested with 1.100); install with
  [`rustup`](https://rustup.rs) if needed
- Inter font is bundled; system Noto Sans CJK is used as a fallback when available
- Linux desktop session with OpenGL and X11 or Wayland for the `glow` backend
- `yt-dlp` on `PATH` for local searches and YouTube playlist imports (the
  server still uses its own `yt-dlp` for downloads)
- D-Bus session bus for MPRIS/tray (optional; the app runs without it)

## Installation

Install the release build, icon, executable symlink and desktop launcher:

```bash
cd native
./install.sh
```

Then launch **Discord Music Remote (Native)** from your app launcher or run:

```bash
discord-music-remote-native
```

The installer places the binary in
`~/.local/share/discord-music-remote-native/discord-music-remote-native`,
symlinks it to `~/.local/bin/discord-music-remote-native`, copies the icon to
`~/.local/share/icons/hicolor/512x512/apps/`, and writes
`~/.local/share/applications/discord-music-remote-native.desktop` with
`Categories=AudioVideo;Audio;Player;Music;` so desktop environments recognize it
as a music app.

To run directly from the source tree without installing:

```bash
cargo run --release
```

To update, run `./install.sh` again and reopen the app. To uninstall, remove
`~/.local/share/discord-music-remote-native/`,
`~/.local/bin/discord-music-remote-native`, the icon and the desktop file
listed above.

## Local data

Stored in `$XDG_DATA_HOME/discord-music-remote-native/` (default
`~/.local/share/discord-music-remote-native/`), or override with
`DISCORD_MUSIC_NATIVE_DATA_DIR`:

- `config.json` — server URL, session token, session id, lyric preferences,
  undo-notification duration and lyric-highlighting settings (written with
  `0600` permissions)
- `playlists.json` — local playlists:
  ```json
  {
    "playlists": [
      {
        "id": "pl-…",
        "name": "Late Night Drive",
        "songs": [
          {
            "id": "dQw4w9WgXcQ",
            "title": "Never Gonna Give You Up",
            "artist": "Rick Astley",
            "cover": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"
          }
        ]
      }
    ]
  }
  ```

`DISCORD_MUSIC_SERVER=http://<server>:8765` pre-fills the server address.

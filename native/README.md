# Discord Music Remote — Native (Rust)

A lightweight native Linux desktop client for Discord Music Remote, built with
`eframe`/`egui` and D-Bus (`mpris-server`). It talks to the same local API as the
web/PWA and Electron apps and uses the same dark visual style.

## Features

- Login with the server address plus the master password or a personal token
  (saved locally, with automatic WebSocket reconnects and session-expiry logout).
  Multiple server connections are stored and can be switched from the account
  icon (Settings → Connection), or added with **Add new connection…**. The
  interface scales automatically with the window size (proportionally from a
  reference size, with a readable minimum scale).
- **Player:** cover art, seek slider, previous/next, ±15 s seek, top/bottom
  jump, loop mode, per-session lyrics toggle, "Open on YouTube" link.
- **Lyrics:** synced/live lyrics feed with auto-scroll (pauses while scrolling),
  tap-to-seek, word-by-word highlighting, readings/translations toggle and
  Caelestia `.lrc` export when Caelestia is detected running (or
  `DISCORD_MUSIC_LYRICS_DIR` is set).
- **Queue:** paged list with its own scroll area (top/bottom fades show when
  scrolled) so pagination and page content stay accessible without scrolling
  the whole page; play/remove/reorder by dragging the dotted handle with a live
  reorder preview, clear confirmation, download/playlist progress cards, save queue to a
  playlist, and **Add from playlist** to append a saved playlist to the queue.
- **Search:** search locally with `yt-dlp` to pick a result, then send just that
  video ID through the bot's normal download flow; URLs, playlist links and
  comma-separated ID chains are also accepted directly.
- **Playlists (local):** multiple playlists stored on disk with each song's
  ID, title, artist and cover art. The playlist cover uses the first song's art,
  like YouTube.
  - Creating a playlist prompts whether to start fresh, import the current
    queue, import an ID chain, or import a YouTube playlist link.
  - Build playlists with yt-dlp metadata searches (no audio is downloaded),
    add the now-playing song or individual queue songs, save the entire queue,
    or import a full YouTube playlist link.
  - Drag the dotted handle (or use the arrows) to reorder songs, and use the
    **+** button on a song to add just that song to the bot's queue. Duplicate
    songs are allowed in a playlist; added songs keep the order of the selected
    songs/IDs.
  - Load a playlist onto the bot with **Replace queue** or **Append to queue**;
    the server downloads the songs as usual.
  - **Export IDs** / **Import IDs** use the same comma-separated YouTube ID
    chain as `/play` and `/exportqueue` — no CSV or file attachments.
- **Desktop integration:** MPRIS media player
  (`org.mpris.MediaPlayer2.discordmusicremote`, falling back to
  `org.mpris.MediaPlayer2.discordmusicremote.native` if another instance holds
  the canonical name) with playback/seek/loop controls for media keys,
  `playerctl`, and Caelestia. A system-tray icon (via
  StatusNotifierItem) shows the current track and offers Play/Pause, Next,
  Previous, Show window and Quit; closing the window hides it to the tray when
  a tray host is available (otherwise closing exits).
- **Responsive layout:** desktop two-column player/lyrics and a compact layout
  with bottom navigation and mini player on narrow windows.

## Requirements

- Rust 1.85+ (tested with 1.100)
- Inter font is bundled; system Noto Sans CJK is used as a fallback when available
- Linux desktop libraries (X11 or Wayland, OpenGL for the `glow` backend)
- `yt-dlp` on `PATH` for playlist searches and YouTube playlist imports (the
  server still uses its own `yt-dlp` for downloads)
- D-Bus session bus for MPRIS (optional; the app runs without it)

## Build / run

```bash
cd native
cargo run --release
```

Or build and install the binary + app-menu entry:

```bash
./install.sh
discord-music-remote-native
```

The binary is installed to `~/.local/share/discord-music-remote-native/` and
linked as `~/.local/bin/discord-music-remote-native`. An app-menu entry named
**Discord Music Remote (Native)** is created separately from the Electron app's
entry.

## Local data

Stored in `$XDG_DATA_HOME/discord-music-remote-native/` (default
`~/.local/share/discord-music-remote-native/`), or override with
`DISCORD_MUSIC_NATIVE_DATA_DIR`:

- `config.json` — server URL, session token, session id, lyric preferences
  (written with `0600` permissions)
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

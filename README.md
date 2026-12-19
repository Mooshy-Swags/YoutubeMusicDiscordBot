# YouTube Music Discord Bot

A small Discord bot that searches, downloads and plays YouTube/YouTube Music
audio in a voice channel, with a persistent queue and player panel.

## Requirements

- Python 3.10+
- FFmpeg (`ffmpeg` and `ffprobe` on `PATH`)
- libopus (system library; e.g. `sudo apt install libopus0` / `sudo dnf install opus` / `sudo pacman -S opus`)
- A Discord bot token

## Setup

```bash
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt

cp .env.example .env
# edit .env and set DISCORD_TOKEN
```

## Run

```bash
./run.sh
# or, inside an activated virtualenv:
python main.py
# or
python -m ytmusic_bot
```

`./run.sh` creates/updates `.venv` from `requirements.txt`, rebuilds the web
client when its sources changed (if Node/npm are installed), and starts the
bot in the foreground. Pass `--no-build` to skip the client build.

Start the bot from the repository root. Runtime paths are resolved from the
repository directory, not the current working directory.

## Data directory

Runtime files live in `data/` inside the repository by default:

```
data/
├── music_cache/          # downloaded MP3s
├── lyrics_cache/         # per-song LRCLIB lyrics JSON
├── playlist_cache.json   # queue, cursor and play counter
├── player_state.json     # active channels (text/voice), panel IDs, loop mode, queue page, lyrics toggle
└── music_trash.json      # removed songs awaiting their retention period
```

The location can be changed with `BOT_DATA_DIR` (absolute, or relative to the
repository root). Old flat-layout files (`.music_cache/`,
`.playlist_cache.json`, `.player_state.json`, `.music_trash.json`) are migrated
into the data directory automatically on startup.

## Commands

- `/play <query|url|id1,id2,...>` — search, queue a song/playlist, a bare YouTube video ID, or a comma-separated list of 11-character video IDs as a sequential pseudo-playlist
- `/queue` — show the queue panel
- `/pause`, `/resume`, `/skip`, `/previous`
- `/top`, `/bottom`, `/skipto`, `/removesong`, `/removeall`
- `/toggleloop` — loop off / playlist / single track
- `/refreshlyrics` — force a fresh LRCLIB lookup for every song in the queue, with a private progress bar
- `/resyncmetadata` — admin-only: refresh title/artist/cover/duration metadata for all queued songs without re-downloading audio
- `/join`, `/reloadcommands` (admin-only)

Admin-only commands: `/resyncmetadata`, `/refreshlyrics`, `/removeall` and
`/reloadcommands`. They require Discord's Administrator permission or guild
ownership on the server, the bot owner, or an entry in `ADMIN_USER_IDS`.

## Local app (web / PWA)

The bot can also serve a built-in responsive control app on the tailnet. It
shares the same queue and player state as Discord and adds a few app-only
features (queue reordering, full-screen cover art, and a word-by-word live
lyrics feed that is independent of the Discord `📜` toggle).

### Setup

```bash
# 1. Build the client
cd client
npm install
npm run build
cd ..

# 2. Configure login in .env — either a shared master password:
# API_MASTER_PASSWORD=choose-a-long-password
# API_MASTER_USER_ID=123456789012345678   # optional, for requester attribution
# ...or per-user tokens (discord_user_id:token), or both:
# API_TOKENS=123456789012345678:long-random-token
# API_HOST=auto            # Tailscale IP + 127.0.0.1 (or explicit IP / 0.0.0.0)
# API_PORT=8765

# 3. Start the bot as usual
python main.py
```

By default (`API_HOST=auto`) the API listens only on the host's Tailscale IPv4
(if detected) and `127.0.0.1`, so tailnet devices can open
`http://<tailscale-ip>:8765` directly and sign in with the master password or
a personal access token. Set `API_HOST=<lan-ip>` or `API_HOST=0.0.0.0`
explicitly if you also want LAN access. For phones/desktop PWA installs over HTTPS, you can
also front it with:

```bash
tailscale serve --bg https / http://127.0.0.1:8765
# then open https://<machine>.<tailnet>.ts.net
```

If neither `API_MASTER_PASSWORD` nor `API_TOKENS` is set, the API stays disabled
and the bot behaves exactly as before. Requests are rejected when the bot is not in a voice channel; join a
call from Discord with `/join` first. The app's lyrics setting is per device /
browser session (stored in that browser's local storage and tracked per client
session by the API), so toggling lyrics on your phone doesn't affect your
computer, and it never changes the Discord panel's lyrics toggle.

### Client features

- Responsive layout for phones, tablets, desktop windows and landscape/short
  displays (container queries, safe-area insets, installable PWA manifest).
- Now playing with cover art, seek slider, transport, top/bottom jump, loop and
  lyrics controls.
- Full scrollable lyrics feed with auto-scroll, tap-a-line to seek, romaji
  lines and word-by-word highlighting.
- Queue with drag-and-drop or arrow reordering, per-song play/remove, paging,
  clear-queue confirmation and playlist download progress.
- Search/queue box plus dialogs for search results and geo-block alternatives.

Development: run `npm run dev` in `client/` (Vite proxies `/api` to
`http://127.0.0.1:8765`). API details live in [docs/api.md](docs/api.md).

### Desktop app (Linux)

A native desktop wrapper lives in `desktop/` (Electron). It loads the same
bundled web UI, so the look and theme are identical, and exposes the player on
Linux as an **MPRIS** media player (`org.mpris.MediaPlayer2.discordmusicremote`)
so desktop media widgets, media keys and tools like `playerctl` can see the
current track/art/position and send play/pause/next/previous/seek/loop
commands.

```bash
cd client && npm run build
cd ../desktop
npm install
npm run package      # builds dist-bin/Discord Music Remote-linux-x64/
./install.sh         # copies to ~/.local/share/discord-music-remote and adds a desktop entry
```

Open **Discord Music Remote** from your application menu (or run
`discord-music-remote`). On first launch use **Server address** to point it at
the bot (`http://192.168.1.126:8765`, `http://<tailscale-ip>:8765`, or your
HTTPS tailnet URL), then log in with the master password or a personal token.
Set `DISCORD_MUSIC_SERVER=http://<server>:8765` in the environment to prefill
the server address. The API server allows cross-origin requests so the desktop
wrapper can call it; rebuild the desktop package after changing the client.
For development, `npm start` in `desktop/` runs the unpacked app.

Closing the window **hides the app to the system tray** instead of quitting;
it keeps receiving state, playing media controls (MPRIS) and exposing
Play/Pause/Next/Previous/Show/Quit in the tray menu. Run with `--hidden` to
start in the tray without showing the window, and run `./install.sh
--autostart` to create an autostart entry that launches it hidden on login.

While lyrics for the current song are ready, the desktop app also writes a
standard LRC file named `Artist - Title.lrc` (matching its MPRIS metadata) so
desktop lyric systems that read local LRC files pick it up automatically. The
directory is taken from Caelestia's `paths.lyricsDir` in
`~/.config/caelestia/shell.json` (set Caelestia's lyrics backend to **Auto** or
**Local**), overridable with `DISCORD_MUSIC_LYRICS_DIR`, and defaults to
`~/Music/lyrics/`. The desktop session's in-app lyrics feed defaults to on so
lyrics are fetched without opening the lyrics panel.

## Configuration

All settings can be set in `.env` (copy `.env.example`) or the process
environment. `DISCORD_TOKEN` is required; everything else has a default.

### Runtime data

| Variable | Default | Description |
|---|---|---|
| `DISCORD_TOKEN` | — | Discord bot token (required) |
| `ADMIN_USER_IDS` | — | Comma-separated Discord user IDs also allowed to run admin-only commands |
| `BOT_DATA_DIR` | `data` | Runtime data directory; absolute or relative to the repository root |
| `API_HOST` | `auto` | Local app API bind address; `auto` binds the Tailscale IPv4 (if detected) and `127.0.0.1` only, or set an explicit IP (e.g. LAN IP) / `0.0.0.0` |
| `API_PORT` | `8765` | Local app API port |
| `API_MASTER_PASSWORD` | — | Shared password for app login; set this or `API_TOKENS` to enable the API |
| `API_MASTER_USER_ID` | — | Optional Discord user ID used as requester for master-password sessions |
| `API_SESSION_DAYS` | `30` | Lifetime of a master-password session token |
| `API_TOKENS` | — | Comma-separated `discord_user_id:token` pairs (alternative to the master password) |
| `API_CLIENT_DIR` | `client/dist` | Built client directory served by the bot |

### Queue and downloads

| Variable | Default | Description |
|---|---|---|
| `MAX_CONCURRENT_DOWNLOADS` | `1` | Maximum parallel downloads (min 1); `1` downloads sequentially |
| `MAX_CACHE` | `5` | Lookback window for `CLEAR_CACHE` |
| `MAX_DISPLAY` | `10` | Songs shown per queue page (1–25) |
| `CLEAR_CACHE` | `FALSE` | Trim old songs from playback with the `MAX_CACHE` lookback |
| `TRASH_RETENTION_HOURS` | `72` | Hours removed songs stay on disk before purge |
| `SEARCH_LIMIT` | `5` | Search results offered in `/play` (1–25) |
| `DOWNLOAD_RETRY_ATTEMPTS` | `4` | Retries after a transient download failure (rate limits, timeouts, bot checks, HTTP 403/5xx); `0` disables |
| `DOWNLOAD_RETRY_BASE_DELAY` | `30` | Initial wait in seconds before retrying a failed download; doubles per retry (min 1) |
| `DOWNLOAD_RETRY_MAX_DELAY` | `300` | Maximum wait in seconds between download retries |
| `DOWNLOAD_RETRY_COOLDOWN` | `5` | Global pause in seconds before other download tasks resume after a throttling/transient failure |
| `PLAYLIST_GEO_TIMEOUT` | `15` | Seconds to wait for a choice when a geo-blocked playlist song offers alternatives before auto-picking the first result (min 5) |
| `SINGLE_GEO_TIMEOUT` | `30` | Seconds to wait for a choice on single-song geo-block alternatives before auto-picking the first result (min 5) |

### yt-dlp and audio

| Variable | Default | Description |
|---|---|---|
| `YTDLP_FORMAT` | `bestaudio/best` | yt-dlp format selector |
| `AUDIO_QUALITY` | `2` | FFmpeg MP3 quality (`-q:a` value) |
| `SOCKET_TIMEOUT` | `30` | Network socket timeout in seconds for downloads/search/playlists |
| `REGION_CHECK_TIMEOUT` | `15` | Timeout in seconds for the region-block watch-page check |

### Download integrity checks

| Variable | Default | Description |
|---|---|---|
| `MIN_AUDIO_BYTES` | `4096` | Minimum plausible MP3 size |
| `AUDIO_CHECK_BYTES` | `16384` | Header window scanned for MP3 frames |
| `AUDIO_FRAME_SEARCH_BYTES` | `256` | Leading window searched for the first frame |
| `MIN_ASSUMED_BPS` | `4000` | Conservative bitrate floor used with the song's expected duration |
| `MAX_DURATION_FLOOR_BYTES` | `2097152` | Cap on the duration-based minimum file size (2 MiB) |

### UI and timing

| Variable | Default | Description |
|---|---|---|
| `COMMAND_PREFIX` | `!` | Prefix for text commands (slash commands are unaffected) |
| `SEEK_STEP` | `15` | Seconds moved by the `⏪` / `⏩` buttons |
| `SEARCH_VIEW_TIMEOUT` | `300` | Seconds before a search-results menu expires |
| `QUEUE_PAGE_WINDOW` | `5` | Number of page buttons (odd, 1–5; even values round down) |
| `PROGRESS_UPDATE_INTERVAL` | `2.5` | Seconds between progress-bar updates |
| `PROGRESS_BAR_FILLED` | `▰` | Character used for the filled part of the progress bar |
| `PROGRESS_BAR_EMPTY` | `▱` | Character used for the empty part of the progress bar |
| `ANNOUNCE_DEBOUNCE` | `0.75` | Seconds to group download announcements |
| `PANEL_REPOST_DELAY` | `2.5` | Seconds before moving/refreshing the panel at the bottom |

### Lyrics (LRCLIB)

| Variable | Default | Description |
|---|---|---|
| `LYRICS_LINES` | `5` | Lines shown in the live lyrics window (odd, 1–9; even values round down) |
| `LYRICS_UPDATE_INTERVAL` | `1.0` | Seconds between lyrics/progress panel updates while the lyrics board is open (min 0.5); this updater drives the progress bar too |
| `LYRICS_TIMEOUT` | `10` | Timeout in seconds for LRCLIB requests |
| `LYRICS_REQUEST_INTERVAL` | `0.75` | Minimum seconds between LRCLIB requests (min 0.25); requests are serialized and retried on HTTP 429/5xx |
| `LYRICS_OFFSET` | `1.0` | Seconds added to playback time when syncing lyrics in Discord; positive highlights lines earlier, negative delays them (decimals allowed, e.g. `-1.0`, `1.5`) |
| `APP_LYRICS_OFFSET` | `0.0` | Separate lyric sync offset for the local app's lyrics feed (same sign rules as `LYRICS_OFFSET`) |

The `📜` button next to the loop toggle enables live lyrics for the now-playing embed. Synced lyrics are fetched from LRCLIB, cached per song in `data/lyrics_cache/`, and reused offline. For Japanese/CJK songs the lookup first tries NetEase Cloud Music (better J-pop/anime coverage) and falls back to LRCLIB if no synced result is found; if the NetEase request fails, the fallback runs immediately. Use `/refreshlyrics` to re-fetch cached songs through the updated provider order. the current line is bolded and the display advances line-by-line as it plays. Japanese lines are displayed with a romaji transliteration line above them (powered by `pykakasi`), with both lines bolded together when active. Every lyric line is separated by a blank line in all songs, while each romaji/Japanese pair stays grouped together. Use `/refreshlyrics` to ignore existing files and force a fresh LRCLIB lookup for every queue song. Removed songs lose their cached lyrics when purged from the trash after `TRASH_RETENTION_HOURS`.

Invalid, out-of-range, or empty values fall back to the defaults (or are
clamped to their allowed range).

## Notes

- No browser cookies are used.
- Some region-blocked search results fall back to a list of alternative uploads.
  Geo-blocked playlist songs prompt immediately before the next download starts
  (auto-selecting the first result after `PLAYLIST_GEO_TIMEOUT` seconds) and
  replacements fill the original slot. Single-song geo alternatives prompt for
  `SINGLE_GEO_TIMEOUT` seconds before auto-selecting the first result. Alternative
  prompts mention/ping the original requester in the embed.
- Downloaded files are integrity-checked cheaply (size, MP3 frame structure and
  end-of-file boundary) before use.
- Downloads run sequentially one at a time. Transient failures (HTTP 429,
  HTTP 403/5xx, timeouts, bot checks) retry in place with exponential backoff
  before moving to the next track.
- Playlist downloads use one updating cover embed formatted like a single-track
  download card, with a progress bar at the top and a `Failed` field summarizing
  unresolved failures. Replacement selections fill the original failed slot in
  that same embed. Non-playlist songs are announced individually; playlist and
  comma-ID batches do not send per-track download cards or batch summaries.
- Bot chat messages, command responses, and error notices are all embeds.
- Playback and pending downloads are not auto-resumed after a restart; the
  queue and player panel are restored. If the bot was connected to a voice
  channel before shutdown, it automatically reconnects to that voice channel on
  startup/resume.

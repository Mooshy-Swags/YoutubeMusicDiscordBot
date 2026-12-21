# YouTube Music Discord Bot

A Discord bot that searches, downloads and plays YouTube / YouTube Music audio
in a voice channel, with a persistent queue, player panel and synced lyrics.

It also ships with **Discord Music Remote** — a responsive web/PWA controller,
a lightweight native Rust Linux desktop app, and an Electron wrapper that share
the same queue and player state as the Discord commands.

- **Bot:** slash commands, persistent queue, download retries/integrity checks,
  geo-block alternatives, synced lyrics (NetEase first for Japanese/CJK songs,
  then LRCLIB), cover art.
- **Local API:** in-process HTTP + WebSocket server (`aiohttp`), per-user
  tokens or a shared master password, live state stream, prompt handling.
- **Web app / PWA (`client/`):** React + TypeScript, responsive for phone,
  tablet, desktop and resizable windows, queue drag/arrow reordering,
  word-by-word lyrics, cover art, installable PWA.
- **Native desktop app (`native/`):** Rust (`eframe`/`egui`) desktop client
  with the same visual style and player/queue/search/lyrics features, plus a
  local **Playlists** tab. Playlists store each song's YouTube ID, title,
  artist and cover art locally; build them with yt-dlp metadata searches
  (no audio download), from the queue, from a YouTube playlist URL, or from an
  ID chain. Load a playlist onto the bot (replace or append), and export/import
  as the same comma-separated ID chain used by `/play`. Includes MPRIS,
  Caelestia `.lrc` export, tray close-to-tray, safe download interjection and
  Linux music-app desktop registration.
- **Electron desktop app (`desktop/`):** wrapper around the same web UI with a
  system-tray mode, MPRIS media integration (media keys/widgets, `playerctl`)
  and local `.lrc` export for desktop lyric systems such as Caelestia.

## Quick install (remote app)

A copy-paste setup for the server plus the remote controller. Replace
`123456789012345678` with your Discord user ID and pick a long password.

### 1. Server (bot + API + web app)

System packages (pick your distro):

```bash
sudo pacman -S ffmpeg opus             # Arch
sudo apt install ffmpeg libopus0       # Debian / Ubuntu
sudo dnf install ffmpeg opus           # Fedora
```

```bash
git clone https://github.com/Mooshy-Swags/YoutubeMusicDiscordBot.git
cd YoutubeMusicDiscordBot
cp .env.example .env
```

Edit `.env` and set at least:

```env
DISCORD_TOKEN=your-discord-bot-token
API_MASTER_PASSWORD=choose-a-long-password
# Optional: attribute app-queued songs to a Discord user
# API_MASTER_USER_ID=123456789012345678
```

Then start everything (the script creates `.venv`, installs Python deps,
builds the web client when Node/npm are available, and starts the bot):

```bash
./run.sh
```

The API binds **only the Tailscale IPv4 and `127.0.0.1`** on port `8765` by
default (`API_HOST=auto`). Look for:

```
[api] listening on http://100.x.y.z:8765, http://127.0.0.1:8765
```

- **Tailnet direct:** open `http://<tailscale-ip>:8765` (or
  `http://<machine-name>:8765` with MagicDNS).
- **HTTPS / installable PWA (recommended for phones):**
  ```bash
  tailscale serve --bg https / http://127.0.0.1:8765
  # open https://<machine>.<your-tailnet>.ts.net
  ```
- **LAN access (opt-in):** set `API_HOST=<lan-ip>` or `API_HOST=0.0.0.0` in
  `.env`; it is off by default for safety.

Log in with the master password from step 1. On the login screen,
**Server address** only needs changing for the desktop app or a custom setup.

### 2. Desktop app (Linux)

#### Native Rust app (recommended, lightweight)

Requires Rust 1.85+ (`rustup` via <https://rustup.rs>) and `yt-dlp` on `PATH`
(for local searches and YouTube playlist imports), plus a Linux desktop
session with OpenGL and either X11 or Wayland. D-Bus is optional for MPRIS/tray
integration.

```bash
# install Rust once, if needed:
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

cd native
./install.sh             # builds release, installs binary + launcher/app-menu entry
discord-music-remote-native
```

`./install.sh` installs the binary under
`~/.local/share/discord-music-remote-native/`, links
`~/.local/bin/discord-music-remote-native`, installs the icon, and writes an
app-menu entry registered as a music application (`AudioVideo;Audio;Player;Music`).
Open **Discord Music Remote (Native)** from your launcher or run
`discord-music-remote-native`.

On first launch enter the server address (`http://<tailscale-ip>:8765` or your
`https://…ts.net` URL) and the master password. Local playlists live in
`~/.local/share/discord-music-remote-native/playlists.json` (override with
`DISCORD_MUSIC_NATIVE_DATA_DIR`); see [`native/README.md`](native/README.md)
for full feature and build details.

#### Electron wrapper

Requires Node.js/npm and the same desktop session where you want MPRIS/tray
integration:

```bash
cd client && npm install && npm run build
cd ../desktop
npm install
npm run package          # -> dist-bin/Discord Music Remote-linux-x64/
./install.sh             # add to app menu + ~/.local/bin/discord-music-remote
# ./install.sh --autostart   # also start hidden in the tray on login
```

Open **Discord Music Remote** from your app launcher or run
`discord-music-remote`. On first launch enter the server address
(`http://<tailscale-ip>:8765` or your `https://…ts.net` URL) and the master
password. Closing the window hides it to the system tray; use the tray menu to
show it again or quit.

### 3. Phone / desktop browser (PWA)

Open the `https://<machine>.<tailnet>.ts.net` URL from step 1 in Chrome /
Chromium / Edge and choose **Install app** (desktop) or **Add to Home Screen**
(Android). Firefox desktop can still use the plain web page.

### Updating

```bash
# server
git pull && ./run.sh

# native Rust app
cd native && ./install.sh

# Electron wrapper (after client changes)
cd client && npm run build && cd ../desktop && npm run package && ./install.sh
```

> The bot and API run in one process; restarting the bot briefly disconnects
> playback from voice. The desktop app can be updated while running — the
> installer swaps directories safely; reopen it from the tray to load the new
> build.

## Requirements

- Python 3.10+
- FFmpeg (`ffmpeg` and `ffprobe` on `PATH`)
- libopus (system library; e.g. `sudo pacman -S opus`, `sudo apt install libopus0`, `sudo dnf install opus`)
- A Discord bot token
- `yt-dlp` on `PATH` for native app playlist searches/imports (the server
  already relies on it via its Python package)
- Node.js + npm for building the web client / Electron desktop app (not needed
  if you only use the Discord bot with `./run.sh --no-build`)
- Rust 1.85+ for building the native desktop app (`native/`)

## Run the bot

```bash
./run.sh
# or, inside an activated virtualenv:
python main.py
# or
python -m ytmusic_bot
```

`./run.sh` creates/updates `.venv` from `requirements.txt`, installs npm deps
when `package.json`/`package-lock.json` changed, rebuilds the web client when
its sources changed, and starts the bot in the foreground. Pass `--no-build`
to skip the client build.

Start the bot from the repository root. Runtime paths are resolved from the
repository directory, not the current working directory.

## Data directory

Runtime files live in `data/` inside the repository by default:

```
data/
├── music_cache/          # downloaded MP3s
├── lyrics_cache/         # per-song synced lyrics JSON (NetEase / LRCLIB)
├── playlist_cache.json   # queue, cursor and play counter
├── player_state.json     # active channels (text/voice), panel IDs, loop mode, queue page, lyrics toggle
└── music_trash.json      # removed songs awaiting their retention period
```

The location can be changed with `BOT_DATA_DIR` (absolute, or relative to the
repository root). Old flat-layout files (`.music_cache/`,
`.playlist_cache.json`, `.player_state.json`, `.music_trash.json`) are migrated
into the data directory automatically on startup.

## Discord commands

- `/play <query|url|id1,id2,...>` — search, queue a song/playlist, a bare YouTube video ID, or a comma-separated list of 11-character video IDs as a sequential pseudo-playlist
- `/exportqueue` — reply with the current queue as a comma-separated YouTube ID chain (plain text, no file)
- `/importqueue <ids> [append]` — replace the queue with a comma-separated YouTube ID chain (or append with `append:true`); downloads run as usual
- `/queue` — show the queue panel
- `/pause`, `/resume`, `/skip`, `/previous`
- `/top`, `/bottom`, `/skipto`, `/removesong`, `/removeall`
- `/interjectdownloads` — stop pending single/playlist downloads after the currently active download finishes
- `/toggleloop` — loop off / playlist / single track
- `/join` — join a voice channel (optional channel argument)
- `/refreshlyrics` — admin-only: force a fresh lyrics lookup for every song in the queue, with a private progress bar
- `/resyncmetadata` — admin-only: refresh title/artist/cover/duration metadata for all queued songs without re-downloading audio
- `/reloadcommands` — admin-only: wipe and re-sync slash commands

Admin-only commands require Discord's Administrator permission or guild
ownership on the server, the bot owner, or an entry in `ADMIN_USER_IDS`.

## Remote app (Discord Music Remote)

The bot serves the app and API itself. Both the Discord panel and the app
operate the same queue and playback state.

### Authentication

Configure one or both of these in `.env`:

- **Master password (recommended):**
  `API_MASTER_PASSWORD=<long-password>` — the app exchanges it for a signed
  session token (HMAC derived from the password, expires after
  `API_SESSION_DAYS`, default 30 days). Optionally set `API_MASTER_USER_ID` so
  songs queued from the app are attributed to your Discord account (requester
  pings). Changing the password invalidates all existing sessions.
- **Per-user tokens:** `API_TOKENS=discord_user_id:token,...` — paste the
  token directly on the login screen. Each token maps to that Discord user ID
  for attribution.

The API is disabled if neither is set. Logins are rate-limited per remote IP.
Master-password WebSocket sessions are closed with code `4001` when the session
expires; the app then returns to the login screen.

> Security: the API is tailnet-only by default and the desktop/web app use
> token auth (no cookies). For browser/PWA installs use the HTTPS
> `tailscale serve` URL; avoid exposing `API_HOST=0.0.0.0` on untrusted LANs.
> CORS is permissive (`Access-Control-Allow-Origin: *`) so the desktop app's
> `app://bundle` origin can call the API; requests still require a token.

### Web app / PWA

- Responsive layout for phones, tablets, desktop windows and landscape/short
  displays (container queries, safe-area insets, installable PWA manifest).
- Now playing with cover art, seek slider, transport controls, top/bottom jump,
  loop and lyrics controls.
- Full scrollable lyrics feed with auto-scroll (pauses while you scroll, then
  resumes), tap-a-line to seek, romaji lines, and word-by-word highlighting.
- Queue with drag-and-drop or arrow reordering, per-song play/remove, paging,
  clear-queue confirmation and playlist download progress.
- Search/queue box plus dialogs for search results and geo-block alternatives.
- When the bot is not in a voice channel, the app shows a **Not in a call**
  state and disables playback; join from Discord with `/join` first.
- The app's lyrics toggle is **per device/browser session** (stored in local
  storage) and independent of the Discord `📜` toggle.
- Queue reordering is an app-only feature (also available via the API).

Development: run `npm run dev` in `client/` (Vite proxies `/api` to
`http://127.0.0.1:8765`). API details live in [docs/api.md](docs/api.md).

### Native desktop app (Linux, Rust)

The Rust client in `native/` (see [`native/README.md`](native/README.md)) is a
lightweight native alternative to the Electron wrapper and matches the same
visual style and functionality:

- **Player:** cover art with a colour-matched glow, local/interpolated progress
  and seeking (rewind/forward, scrub bar and lyric seeks update immediately and
  sync back to the server), previous/next, loop icon (playlist/song/off),
  **Open on YouTube**, **Save to playlist** and a centered player mode when
  lyrics are hidden in Settings.
- **Lyrics:** live feed with per-word highlighting, the original reading/translation
  line, smooth active-line transitions and accent glow. **Translation** swaps
  readings for translations (all languages, auto-detected server-side while
  keeping Japanese/Chinese/Korean readings). Settings toggles **Show lyrics**
  and **Lyrics highlighting** (per-character CJK on by default; optional
  letter-by-letter for all languages), plus the eye follow button and permanent
  **Jump to current line** action. New songs jump to the first line.
- **Queue:** one continuous scrollable list (no pagination) with drag-and-drop
  reordering, live reorder preview and a held-song drag card; per-song queue/add
  playlist/trash actions; **Export IDs** builds the ID chain locally;
  **Save queue**, **Add from playlist**, **Clear** with confirmation, and
  download/playlist progress cards with an **Interject** button to finish the
  active download and stop the rest.
- **Search:** local `yt-dlp` searches (metadata only) can add results to the
  queue or directly to a playlist; URLs, YouTube playlist links and
  comma-separated ID chains are accepted directly.
- **Playlists tab:** multiple local playlists stored in
  `$XDG_DATA_HOME/discord-music-remote-native/playlists.json` as song ID,
  title, artist and cover art (playlist cover = first song's art). Duplicate
  songs and duplicate playlist names are allowed. Drag songs or sidebar
  playlists to reorder (with live preview/held card), remove songs with an
  Undo notification (duration adjustable in Settings), rename playlists,
  import a YouTube playlist or ID chain, **Replace queue** / **Append to
  queue**, and export/import the comma-separated ID chain (same format as
  `/play`, `/exportqueue` and `/importqueue`). **Replace/Append** work with both
  the current `/api/queue/import` endpoint and older servers via the legacy
  clear + ID-chain play fallback.
- **Discord/server additions:** `/interjectdownloads` (and
  `POST /api/downloads/interject`) cancels waiting downloads and lets any
  currently active download finish first; queue import/export ID chains
  preserve order and duplicates; optional Undo notifications last 10 s by
  default.
- **Desktop integration:** MPRIS media player
  (`org.mpris.MediaPlayer2.discordmusicremote`, fallback `.native`) with media
  keys/`playerctl` control and `DesktopEntry=discord-music-remote-native`;
  system-tray icon/menu; closing the window or Ctrl+Q hides to tray (on
  Hyprland via a hidden special workspace, with minimize fallback) and tray
  Quit exits. Caelestia `.lrc` export activates only when Caelestia is detected
  running or `DISCORD_MUSIC_LYRICS_DIR` is set. The installed `.desktop` entry
  registers the app under `AudioVideo;Audio;Player;Music`.
- Build/install with `cd native && ./install.sh`; config and playlists live in
  `$XDG_DATA_HOME/discord-music-remote-native/` (override with
  `DISCORD_MUSIC_NATIVE_DATA_DIR`).

### Desktop app (Linux)

The Electron wrapper in `desktop/` loads the same bundled web UI (identical
theme) and adds:

- **System tray daemon:** closing the window hides to tray; tray menu has
  Play/Pause, Next, Previous, Show window and Quit. `--hidden` starts in tray;
  `./install.sh --autostart` adds a login autostart entry.
- **MPRIS media player** (`org.mpris.MediaPlayer2.discordmusicremote`): desktop
  media widgets, media keys and `playerctl` see the current track, artist,
  album, cover art, length/position and playing state, and can control
  Play/Pause, Next/Previous, Seek/SetPosition and loop status. Caelestia's
  dashboard loop button is wired to the bot's loop mode.
- **Desktop lyric sync:** while lyrics for the current song are ready, the app
  writes a standard `Artist - Title.lrc` file (matching its MPRIS metadata)
  for local lyric systems. This export only activates when a Caelestia shell
  (`qs -c caelestia` / `quickshell -c caelestia`) is detected running (or when
  `DISCORD_MUSIC_LYRICS_DIR` is set explicitly), so non-Caelestia desktops are
  left untouched. The directory comes from Caelestia's `paths.lyricsDir` in
  `~/.config/caelestia/shell.json` (set Caelestia's lyrics backend to **Auto**
  or **Local**), can be overridden with `DISCORD_MUSIC_LYRICS_DIR`, and
  defaults to `~/Music/lyrics/`.
- The desktop session defaults lyrics on so they are fetched automatically
  even without opening the app's lyrics panel.
- Uses the same login screen; on first launch enter the server address and
  password. `DISCORD_MUSIC_SERVER=http://<server>:8765` pre-fills the address.
- Rebuild with `npm run package` after changing `client/`; `npm start` in
  `desktop/` runs the unpacked app for development.

## Configuration

All settings can be set in `.env` (copy `.env.example`) or the process
environment. `DISCORD_TOKEN` is required; everything else has a default.
Invalid, out-of-range, or empty values fall back to the defaults (or are
clamped to their allowed range).

### Runtime data and app/API

| Variable | Default | Description |
|---|---|---|
| `DISCORD_TOKEN` | — | Discord bot token (required) |
| `ADMIN_USER_IDS` | — | Comma-separated Discord user IDs also allowed to run admin-only commands |
| `BOT_DATA_DIR` | `data` | Runtime data directory; absolute or relative to the repository root |
| `API_HOST` | `auto` | API bind address; `auto` binds the Tailscale IPv4 (if detected) and `127.0.0.1` only; set an explicit IP (e.g. LAN IP) / `0.0.0.0` to listen elsewhere |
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

### Loudness normalization (download time)

| Variable | Default | Description |
|---|---|---|
| `LOUDNESS_NORMALIZATION` | `TRUE` | Normalize newly downloaded audio; already-cached songs are left as-is |
| `LOUDNESS_TARGET_DB` | `-12.0` | Center of the acceptable average-RMS band in dBFS over the song's active portions |
| `LOUDNESS_TOLERANCE_DB` | `1.0` | Half-width of the acceptable band: target ± tolerance (-13 to -11 dBFS by default); tracks inside are unchanged, tracks outside are adjusted |
| `LOUDNESS_MAX_GAIN_DB` | `18.0` | Maximum volume change applied in either direction |
| `LOUDNESS_ACTIVE_THRESHOLD_DB` | `-50.0` | Frames quieter than this are treated as silence and excluded from the average |
| `LOUDNESS_PEAK_CEILING_DB` | `-1.0` | Positive gain is capped so peaks do not exceed this level (prevents clipping) |
| `LOUDNESS_SAMPLE_RATE` | `22050` | Sample rate used for the mono RMS analysis |
| `LOUDNESS_FFMPEG_TIMEOUT` | `300` | Timeout in seconds for FFmpeg analysis/encode steps |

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
| `TRANSITION_WATCHDOG` | `5.0` | Seconds before an unanswered seek/stop transition is force-cleared (min 0.5) |

### Lyrics (NetEase + LRCLIB)

| Variable | Default | Description |
|---|---|---|
| `LYRICS_LINES` | `5` | Lines shown in the live lyrics window (odd, 1–9; even values round down) |
| `LYRICS_UPDATE_INTERVAL` | `1.0` | Seconds between lyrics/progress panel updates while the lyrics board is open (min 0.5); this updater drives the progress bar too |
| `LYRICS_TIMEOUT` | `10` | Timeout in seconds for lyrics provider requests |
| `LYRICS_REQUEST_INTERVAL` | `0.75` | Minimum seconds between lyrics requests (min 0.25); requests are serialized and retried on HTTP 429/5xx |
| `LYRICS_OFFSET` | `1.0` | Seconds added to playback time when syncing lyrics in Discord; positive highlights lines earlier, negative delays them (decimals allowed, e.g. `-1.0`, `1.5`) |
| `APP_LYRICS_OFFSET` | `0.0` | Separate lyric sync offset for the local app's lyrics feed (same sign rules as `LYRICS_OFFSET`) |
| `LYRICS_TRANSLATION_TARGET` | `en` | Target language for the translation button (e.g. `en`, `zh-CN`, `ko`, `ja`) |

The `📜` button next to the loop toggle enables live lyrics for the Discord
panel. Synced lyrics are cached per song in `data/lyrics_cache/` and reused
offline. For Japanese/CJK songs the lookup tries **NetEase Cloud Music** first
(better J-pop/anime coverage) and falls back to **LRCLIB**; other songs use
LRCLIB. If a provider request fails, the fallback runs immediately. The
current line is bolded and advances line-by-line in Discord. Japanese, Chinese
and Korean lyrics get a romanized reading line above each original line:
Japanese romaji via `SudachiPy` morphological readings converted to Hepburn
with `pykakasi` (falling back to `pykakasi` alone if SudachiPy is unavailable),
Hanyu Pinyin with tone marks via `pypinyin`, and Revised Romanization via
`korean-romanizer`. The script is detected from
the lyrics themselves (presence of kana ⇒ Japanese, Hangul ⇒ Korean,
otherwise Han characters ⇒ Chinese; a song-level language disambiguates
kanji-only Japanese lines), and both lines are bolded together when active.
A **🌐** button on the Discord panel and a **Translation** button in the app
switch the secondary lyric line from readings to translations. Japanese,
Chinese and Korean keep their explicit source-language pipeline; all other
languages use Google Translate's automatic language detection, and songs
already in the target language are left untranslated. Translations prefer a
translation supplied by the lyrics source (NetEase's `tlyric`) when translating
to Chinese, otherwise use Google Translate's public web endpoint to
`LYRICS_TRANSLATION_TARGET`, falling back to the supplied translation if the
translator is unavailable; results are cached per song. Every lyric line is
separated by a blank line in all songs, while each romaji/Japanese pair stays
grouped together. Use `/refreshlyrics` to ignore cached files and force a fresh
lookup for every queue song. Removed songs lose their cached lyrics when
purged from the trash after `TRASH_RETENTION_HOURS`.

## Notes

- No browser cookies are used for YouTube.
- Some region-blocked search results fall back to a list of alternative
  uploads. Geo-blocked playlist songs prompt immediately before the next
  download starts (auto-selecting the first result after `PLAYLIST_GEO_TIMEOUT`
  seconds) and replacements fill the original slot. Single-song geo
  alternatives prompt for `SINGLE_GEO_TIMEOUT` seconds before auto-selecting
  the first result. Alternative prompts mention/ping the original requester in
  the embed, and playlist geo prompts can also be answered from the app.
- Downloaded files are integrity-checked cheaply (size, MP3 frame structure and
  end-of-file boundary) before use.
- At download time (never at playback time), the track's average level is
  measured over its active frames (silent/near-silent portions below
  `LOUDNESS_ACTIVE_THRESHOLD_DB` are ignored). There is an acceptable band:
  `LOUDNESS_TARGET_DB` ± `LOUDNESS_TOLERANCE_DB` (default -13 to -11 dBFS).
  Tracks inside the band are left untouched; anything louder or quieter gets
  one linear whole-track volume change toward the target (re-encoded with the
  configured `AUDIO_QUALITY`), capped at `LOUDNESS_MAX_GAIN_DB` and by peak
  headroom to `LOUDNESS_PEAK_CEILING_DB`. Very quiet tracks are boosted (up to
  18 dB by default), overly loud tracks are reduced, and any normalization
  failure leaves the original download untouched. Existing cached songs are
  not re-processed; re-download a song or adjust `LOUDNESS_*` for future
  downloads.
- Downloads run sequentially one at a time. Transient failures (HTTP 429,
  HTTP 403/5xx, timeouts, bot checks) retry in place with exponential backoff
  before moving to the next track.
- Playlist downloads use one updating cover embed formatted like a single-track
  download card, with a progress bar at the top and a `Failed` field summarizing
  unresolved failures. Replacement selections fill the original failed slot in
  that same embed. Non-playlist songs are announced individually; playlist and
  comma-ID batches do not send per-track download cards or batch summaries.
- Bot chat messages, command responses, and error notices are all embeds.
- App controls edit the existing Discord panel/queue messages in place instead
  of deleting and reposting them. The panel still moves to the bottom after new
  downloads settle (existing Discord behaviour).
- Playback and pending downloads are not auto-resumed after a restart; the
  queue and player panel are restored. If the bot was connected to a voice
  channel before shutdown, it automatically reconnects to that voice channel on
  startup/resume.
- The WebSocket state stream sends a full snapshot on connect and only the
  changed top-level keys afterwards; see [docs/api.md](docs/api.md) for the
  REST/WebSocket contract.
- `davey` is pinned to the 0.1.x line (`>=0.1.7,<0.2.0`) because discord.py
  2.7.1 is incompatible with davey 0.2's voice-encryption transition API
  (would cause silent audio in DAVE-enabled voice channels).

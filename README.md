# YouTube Music Discord Bot

A small Discord bot that searches, downloads and plays YouTube/YouTube Music
audio in a voice channel, with a persistent queue and player panel.

## Requirements

- Python 3.10+
- FFmpeg (`ffmpeg` and `ffprobe` on `PATH`)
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
python main.py
# or
python -m ytmusic_bot
```

Start the bot from the repository root. Runtime paths are resolved from the
repository directory, not the current working directory.

## Data directory

Runtime files live in `data/` inside the repository by default:

```
data/
├── music_cache/          # downloaded MP3s
├── playlist_cache.json   # queue, cursor and play counter
├── player_state.json     # active channel, panel IDs, loop mode, queue page
└── music_trash.json      # removed songs awaiting their retention period
```

The location can be changed with `BOT_DATA_DIR` (absolute, or relative to the
repository root). Old flat-layout files (`.music_cache/`,
`.playlist_cache.json`, `.player_state.json`, `.music_trash.json`) are migrated
into the data directory automatically on startup.

## Commands

- `/play <query|url>` — search, queue a song/playlist or play a link
- `/queue` — show the queue panel
- `/pause`, `/resume`, `/skip`, `/previous`
- `/top`, `/bottom`, `/skipto`, `/removesong`, `/removeall`
- `/toggleloop` — loop off / playlist / single track
- `/join`, `/faaah`, `/reloadcommands`

## Configuration

`DISCORD_TOKEN` is required. Optional environment variables:

- `BOT_DATA_DIR` — runtime data directory (default `data`)
- `MAX_CONCURRENT_DOWNLOADS` — parallel downloads (default `3`)
- `CLEAR_CACHE` — trim old songs from playback with a 5-song lookback
- `TRASH_RETENTION_HOURS` — how long removed songs stay on disk (default `72`)

## Notes

- No browser cookies are used.
- Some region-blocked search results fall back to a list of alternative uploads.
- Downloaded files are integrity-checked cheaply (size, MP3 frame structure and
  end-of-file boundary) before use.
- Playback and pending downloads are not auto-resumed after a restart; the
  queue and player panel are restored.

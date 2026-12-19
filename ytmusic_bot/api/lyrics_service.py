"""Independent lyrics state for the local API client.

The Discord bot has its own ``player.lyrics_enabled`` toggle that drives the
panel field and prefetching.  The app's lyrics view uses this separate service
so turning it on or off never changes what the bot shows in Discord.
"""

import asyncio
import json
import os
import re

from .. import lyrics as lyrics_lib
from .. import song_management
from ..config import env_float
from ..paths import DATA_DIR
from . import events

STATE_PATH = os.path.join(str(DATA_DIR), "api_state.json")

# The app uses its own lyric offset (default 0); LYRICS_OFFSET stays the
# Discord bot's setting.
APP_LYRICS_OFFSET = env_float("APP_LYRICS_OFFSET", 0.0)

enabled = False
_song_id = None
_result = None
_loading = False
_task = None
_generation = 0
_display_cache = {"key": None, "lines": []}


def load():
    global enabled
    try:
        with open(STATE_PATH, "r") as handle:
            data = json.load(handle)
    except Exception:
        return
    if isinstance(data, dict) and isinstance(data.get("lyrics_enabled"), bool):
        enabled = data["lyrics_enabled"]


def save():
    tmp = STATE_PATH + ".tmp"
    try:
        with open(tmp, "w") as handle:
            json.dump({"lyrics_enabled": enabled}, handle, indent=2)
        os.replace(tmp, STATE_PATH)
    except Exception:
        try:
            os.remove(tmp)
        except OSError:
            pass


def _cancel_task():
    global _task
    if _task is not None and not _task.done():
        _task.cancel()
    _task = None


def _reset_for_song(song_id):
    global _song_id, _result, _loading, _generation
    _cancel_task()
    _generation += 1
    _song_id = song_id
    _result = None
    _loading = False


async def _fetch(song, song_id, generation):
    global _result, _loading
    try:
        result = await lyrics_lib.fetch_lyrics_async(song)
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[api/lyrics] fetch failed: {exc!r}")
        result = lyrics_lib.unavailable_result(error=True)
    if generation != _generation or _song_id != song_id or not enabled:
        return
    _result = result
    _loading = False
    events.notify_state()


def prepare(song):
    """Ensure lyrics for the given song are loaded or being fetched."""
    global _song_id, _result, _loading, _task, _generation
    song_id = song.get("song_id") if isinstance(song, dict) else None
    if _song_id == song_id and (_result is not None or _loading or _task is not None):
        return
    _reset_for_song(song_id)
    if not enabled or not song_id:
        return
    cached = lyrics_lib.load_lyrics(song_id)
    if cached is not None:
        _result = cached
        return
    _loading = True
    generation = _generation
    _task = asyncio.create_task(_fetch(song, song_id, generation))


async def set_enabled(value):
    global enabled
    enabled = bool(value)
    save()
    song = song_management.get_song()
    if enabled:
        if song is not None:
            prepare(song)
    else:
        # Stop any in-flight lookup and drop the cached display state.
        _reset_for_song(None)
        _display_cache["key"] = None
        _display_cache["lines"] = []
    events.notify_state()
    return enabled


_TOKEN_RE = re.compile(r"\S+\s*")


def _split_tokens(text):
    """Split a lyric line into word-sized karaoke tokens.

    Whitespace-delimited words are used where present; lines without spaces
    (for example Japanese lyrics) fall back to one token per character.
    """
    tokens = _TOKEN_RE.findall(text)
    if len(tokens) > 1:
        return tokens
    if lyrics_lib.has_japanese(text):
        return list(text)
    return tokens or [text]


def _render_lines(result, song_id):
    key = (song_id, id(result))
    if _display_cache["key"] != key:
        lines = result.lines
        rendered = []
        for index, line in enumerate(lines):
            start = line.time
            tokens = _split_tokens(line.text)
            visible_length = max(1, len(line.text.strip()))
            # Estimate how long a line takes to sing. LRCLIB timestamps are
            # per line, so word timings are spread proportionally across the
            # gap to the next line (capped to avoid stretching over breaks).
            estimated = max(1.0, visible_length * 0.16)
            if index + 1 < len(lines):
                gap = max(0.2, lines[index + 1].time - start)
                duration = min(gap, estimated)
            else:
                duration = estimated
            duration = max(duration, 0.4)
            weights = [max(1, len(token.strip())) for token in tokens]
            total_weight = sum(weights) or 1
            cursor = start
            words = []
            for token, weight in zip(tokens, weights):
                span = duration * (weight / total_weight)
                words.append({
                    "text": token,
                    "start": round(cursor, 3),
                    "end": round(cursor + span, 3),
                })
                cursor += span
            rendered.append({
                "time": start,
                "text": line.text,
                "romaji": lyrics_lib.to_romaji(line.text) or None,
                "words": words,
            })
        _display_cache["key"] = key
        _display_cache["lines"] = rendered
    return _display_cache["lines"]


def snapshot(song):
    """Lyrics payload for the API state snapshot (no Discord side effects)."""
    if not enabled:
        return {"enabled": False, "status": "off", "lines": []}
    if not isinstance(song, dict) or not song.get("song_id"):
        return {"enabled": True, "status": "off", "lines": []}
    prepare(song)
    song_id = song.get("song_id")
    if _loading or _song_id != song_id:
        return {"enabled": True, "status": "loading", "lines": []}
    if _result is None:
        return {"enabled": True, "status": "unavailable", "lines": []}
    if getattr(_result, "error", False):
        return {"enabled": True, "status": "error", "lines": []}
    if _result.status == "instrumental":
        return {"enabled": True, "status": "instrumental", "lines": []}
    if _result.status != "ready" or not _result.lines:
        return {"enabled": True, "status": "unavailable", "lines": []}
    return {
        "enabled": True,
        "status": "ready",
        "offset": APP_LYRICS_OFFSET,
        "lines": _render_lines(_result, song_id),
    }


load()

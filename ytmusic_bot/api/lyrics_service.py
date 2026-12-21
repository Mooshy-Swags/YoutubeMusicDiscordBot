"""Independent lyrics state for the local API client.

The Discord bot has its own ``player.lyrics_enabled`` toggle that drives the
panel field and prefetching.  The app's lyrics view uses this separate service
so turning it on or off never changes what the bot shows in Discord.
"""

import asyncio
import re
import time

from .. import lyrics as lyrics_lib
from .. import song_management
from ..config import env_float
from . import events

# The app uses its own lyric offset (default 0); LYRICS_OFFSET stays the
# Discord bot's setting.
APP_LYRICS_OFFSET = env_float("APP_LYRICS_OFFSET", 0.0)

# Lyrics visibility is per client session (device/browser), not per account.
_session_enabled = {}
_session_last_seen = {}
_SESSION_TTL = 24 * 60 * 60
_song_id = None
_result = None
_loading = False
_task = None
_generation = 0
_display_cache = {"key": None, "lines": []}


def _touch_session(client_id):
    _session_last_seen[client_id] = time.monotonic()


def _prune_sessions():
    now = time.monotonic()
    stale = [
        client_id for client_id, seen in _session_last_seen.items()
        if now - seen > _SESSION_TTL
    ]
    for client_id in stale:
        _session_last_seen.pop(client_id, None)
        _session_enabled.pop(client_id, None)


def is_enabled(client_id):
    if client_id in _session_enabled:
        _touch_session(client_id)
    return bool(_session_enabled.get(client_id, False))


def _any_enabled():
    return any(_session_enabled.values())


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
    if generation != _generation or _song_id != song_id or not _any_enabled():
        return
    _result = result
    _loading = False
    events.notify_state()


async def _fetch_translations(result, song, song_id, generation):
    global _result
    try:
        changed = await asyncio.to_thread(
            lyrics_lib.ensure_translations, result, song
        )
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[api/lyrics] translation failed: {exc!r}")
        return
    if generation != _generation or _song_id != song_id:
        return
    lyrics_lib.save_lyrics(song_id, result)
    if changed:
        _display_cache["key"] = None
        _display_cache["lines"] = []
        events.notify_state()


def prepare(song):
    """Ensure lyrics for the given song are loaded or being fetched."""
    global _song_id, _result, _loading, _task, _generation
    song_id = song.get("song_id") if isinstance(song, dict) else None
    if _song_id == song_id and (_result is not None or _loading or _task is not None):
        return
    _reset_for_song(song_id)
    if not _any_enabled() or not song_id:
        return
    cached = lyrics_lib.load_lyrics_for_song(song)
    if cached is not None:
        _result = cached
        if lyrics_lib.needs_translation(cached, song):
            generation = _generation
            _task = asyncio.create_task(
                _fetch_translations(cached, song, song_id, generation)
            )
        return
    _loading = True
    generation = _generation
    _task = asyncio.create_task(_fetch(song, song_id, generation))


def set_enabled(client_id, value):
    """Set the lyrics visibility preference for one client session."""
    _prune_sessions()
    _session_enabled[client_id] = bool(value)
    _touch_session(client_id)
    song = song_management.get_song()
    if _any_enabled():
        if song is not None:
            prepare(song)
    else:
        # Nobody has lyrics open: stop any in-flight lookup and drop state.
        _reset_for_song(None)
        _display_cache["key"] = None
        _display_cache["lines"] = []
    events.notify_state()
    return _session_enabled[client_id]


_TOKEN_RE = re.compile(r"\S+\s*")


def _split_tokens(text):
    """Split a lyric line into word-sized karaoke tokens.

    Whitespace-delimited words are used where present; lines without spaces
    (for example Japanese lyrics) fall back to one token per character.
    """
    tokens = _TOKEN_RE.findall(text)
    if len(tokens) > 1:
        return tokens
    if lyrics_lib.detect_text_language(text) is not None:
        return list(text)
    return tokens or [text]


def _render_lines(result, song_id):
    key = (song_id, id(result))
    if _display_cache["key"] != key:
        lines = result.lines
        language = lyrics_lib.detect_lyrics_language(lines)
        rendered = []
        for index, line in enumerate(lines):
            start = line.time
            tokens = _split_tokens(line.text)
            visible_length = max(1, len(line.text.strip()))
            # Find the next line with a distinct timestamp. Lines sharing a
            # timestamp (duets/translations) should not collapse to a flash.
            next_time = None
            for later in lines[index + 1:]:
                if later.time > start + 0.05:
                    next_time = later.time
                    break
            if next_time is not None:
                gap = max(0.1, next_time - start)
                # Use the full gap when it looks like the line's singing time;
                # cap long instrumental breaks to a natural singing rate.
                if gap / visible_length <= 0.45:
                    duration = gap
                else:
                    duration = max(1.0, min(gap, visible_length * 0.22))
                # Finish the word-by-word fill slightly before the next line
                # arrives so the final word is white before the active-line
                # highlight moves on.
                lead = min(0.2, gap * 0.12)
                duration = min(duration, max(0.2, gap - lead))
            else:
                duration = max(1.0, visible_length * 0.22)
            duration = max(duration, 0.25)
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
            translations = getattr(result, "translations", None) or []
            translation = (
                translations[index]
                if index < len(translations) and translations[index]
                else None
            )
            rendered.append({
                "time": start,
                "text": line.text,
                "romaji": lyrics_lib.to_reading(line.text, language) or None,
                "translation": translation,
                "words": words,
            })
        _display_cache["key"] = key
        _display_cache["lines"] = rendered
    return _display_cache["lines"]


def snapshot(song, enabled=False):
    """Lyrics payload for one client session (no Discord side effects)."""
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

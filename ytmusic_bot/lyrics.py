"""LRCLIB lyrics lookup, local per-song storage, and live display rendering."""

import asyncio
import json
import os
import re
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from datetime import datetime, timezone

from .config import env_float, env_int
from .paths import LYRICS_DIR as _LYRICS_DIR_PATH

LYRICS_DIR = str(_LYRICS_DIR_PATH)
LYRICS_LINES = env_int("LYRICS_LINES", 3, 1, 9)
if LYRICS_LINES % 2 == 0:
    LYRICS_LINES -= 1
LYRICS_UPDATE_INTERVAL = env_float("LYRICS_UPDATE_INTERVAL", 1.0, 0.5)
LYRICS_TIMEOUT = env_int("LYRICS_TIMEOUT", 10, 1)

LRCLIB_BASE = "https://lrclib.net/api"
USER_AGENT = "YouTubeMusicDiscordBot/1.0 (LRCLIB lyrics client)"
FIELD_LIMIT = 1024

LOADING_TEXT = "Loading lyrics…"
INSTRUMENTAL_TEXT = "Instrumental"
UNAVAILABLE_TEXT = "No synced lyrics available."


@dataclass(frozen=True)
class LyricsLine:
    time: float
    text: str


@dataclass
class LyricsResult:
    status: str  # "ready", "instrumental" or "unavailable"
    lines: list = field(default_factory=list)
    synced_lyrics: str = ""
    plain_lyrics: str = ""
    instrumental: bool = False
    record_id: object = None
    track_name: str = ""
    artist_name: str = ""
    album_name: str = ""
    duration: float = 0.0


def unavailable_result():
    return LyricsResult(status="unavailable")


@dataclass
class LyricsQuery:
    track: str = ""
    artist: str = ""
    album: str = ""
    duration: float = 0.0


def _to_float(value):
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0


# ---------------------------------------------------------------------------
# LRC parsing and display rendering
# ---------------------------------------------------------------------------

_TIMESTAMP_RE = re.compile(r"\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]")
_OFFSET_RE = re.compile(r"\[offset:\s*([+-]?\d+)\s*\]", re.IGNORECASE)
_ENHANCED_RE = re.compile(r"<\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?>")


def parse_lrc(text):
    """Parse an LRC document into a sorted list of timed lyric lines."""
    if not isinstance(text, str) or not text.strip():
        return []
    offset_seconds = 0.0
    offset_match = _OFFSET_RE.search(text)
    if offset_match:
        try:
            offset_seconds = int(offset_match.group(1)) / 1000.0
        except ValueError:
            offset_seconds = 0.0

    entries = []
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        stamps = []
        pos = 0
        while True:
            match = _TIMESTAMP_RE.match(line, pos)
            if match is None:
                break
            minutes = int(match.group(1))
            seconds = int(match.group(2))
            fraction_text = match.group(3) or ""
            fraction = (
                int(fraction_text) / (10 ** len(fraction_text))
                if fraction_text else 0.0
            )
            stamps.append(minutes * 60 + seconds + fraction)
            pos = match.end()
        if not stamps:
            # Metadata tags such as [ti:...], [ar:...] or [offset:...].
            continue
        content = line[pos:].strip()
        content = _ENHANCED_RE.sub("", content).strip()
        if not content:
            continue
        if not any(ch.isalnum() for ch in content):
            continue
        for stamp in stamps:
            entries.append(LyricsLine(max(0.0, stamp + offset_seconds), content))

    entries.sort(key=lambda item: item.time)
    deduped = []
    for item in entries:
        if (deduped and deduped[-1].time == item.time
                and deduped[-1].text == item.text):
            continue
        deduped.append(item)
    return deduped


_MD_ESCAPE_RE = re.compile(r"([\\*_`~|>\[\]])")


def _escape_markdown(text):
    return _MD_ESCAPE_RE.sub(r"\\\1", text)


def _clip_field(text, limit=FIELD_LIMIT):
    """Clip rendered lyrics to Discord's field limit without breaking bold."""
    if len(text) <= limit:
        return text
    cut = text[:limit]
    if cut.count("**") % 2 == 1:
        cut = cut[:max(0, limit - 4)]
        if cut.endswith("*"):
            cut = cut[:-1]
        cut += "**…"
    else:
        if cut.endswith("*"):
            cut = cut[:-1]
        cut = cut[:max(0, limit - 1)] + "…"
    return cut[:limit]


def current_line_index(lines, elapsed):
    """Index of the last line whose timestamp is at or before elapsed."""
    index = -1
    for i, line in enumerate(lines):
        if line.time <= elapsed + 1e-6:
            index = i
        else:
            break
    return index


def _line_end_time(lines, index, song_duration):
    if index + 1 < len(lines):
        return lines[index + 1].time
    start = lines[index].time
    duration = _to_float(song_duration)
    if duration > start:
        return duration
    return start + max(2.0, len(lines[index].text) * 0.15)


def render_window(lines, elapsed, song_duration=None, window_lines=None):
    """Render the lyric window around elapsed, bolding the active line."""
    if not lines:
        return ""
    size = window_lines or LYRICS_LINES
    if size < 1:
        size = 1
    if size % 2 == 0:
        size -= 1
    if size < 1:
        size = 1

    index = current_line_index(lines, elapsed)
    if index < 0:
        start = 0
        end = min(len(lines), size)
    else:
        radius = size // 2
        start = index - radius
        start = max(0, min(start, max(0, len(lines) - size)))
        end = min(len(lines), start + size)

    rendered = []
    for j in range(start, end):
        line = lines[j]
        if j != index:
            rendered.append(_escape_markdown(line.text))
            continue
        end_time = _line_end_time(lines, j, song_duration)
        span = end_time - line.time
        if span <= 0:
            fraction = 1.0
        else:
            fraction = (elapsed - line.time) / span
            fraction = max(0.0, min(1.0, fraction))
        text = line.text
        if fraction >= 1.0:
            rendered.append(f"**{_escape_markdown(text)}**")
        else:
            chars = int(fraction * len(text))
            if chars < 1:
                chars = 1
            if chars >= len(text):
                rendered.append(f"**{_escape_markdown(text)}**")
            else:
                sung = _escape_markdown(text[:chars])
                rest = _escape_markdown(text[chars:])
                rendered.append(f"**{sung}**{rest}")
    return _clip_field("\n".join(rendered))


def render_field(result, elapsed, duration=None):
    """Return the value for the Lyrics field based on the current state."""
    if result is None:
        return LOADING_TEXT
    if result.status == "instrumental":
        return INSTRUMENTAL_TEXT
    if result.status == "ready" and result.lines:
        return render_window(result.lines, elapsed, duration) or UNAVAILABLE_TEXT
    return UNAVAILABLE_TEXT


# ---------------------------------------------------------------------------
# Local per-song storage
# ---------------------------------------------------------------------------

_SAFE_ID_RE = re.compile(r"[^A-Za-z0-9_.-]")


def _lyrics_path(song_id):
    if song_id is None:
        return None
    safe = _SAFE_ID_RE.sub("_", str(song_id)).strip(".")
    if not safe:
        return None
    return os.path.join(LYRICS_DIR, f"{safe}.json")


def save_lyrics(song_id, result):
    path = _lyrics_path(song_id)
    if path is None or result is None:
        return False
    if result.status not in ("ready", "instrumental"):
        return False
    data = {
        "song_id": str(song_id),
        "track_name": result.track_name,
        "artist_name": result.artist_name,
        "album_name": result.album_name,
        "duration": result.duration,
        "instrumental": bool(result.instrumental),
        "synced_lyrics": result.synced_lyrics,
        "plain_lyrics": result.plain_lyrics,
        "fetched_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    }
    tmp = path + ".tmp"
    try:
        os.makedirs(LYRICS_DIR, exist_ok=True)
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)
        os.replace(tmp, path)
        return True
    except Exception as exc:
        print(f"[lyrics] could not save {song_id}: {exc!r}")
        try:
            os.remove(tmp)
        except OSError:
            pass
        return False


def load_lyrics(song_id):
    path = _lyrics_path(song_id)
    if path is None or not os.path.exists(path):
        return None
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except Exception:
        return None
    if not isinstance(data, dict):
        return None
    synced = data.get("synced_lyrics")
    if not isinstance(synced, str):
        synced = ""
    plain = data.get("plain_lyrics")
    if not isinstance(plain, str):
        plain = ""
    instrumental = bool(data.get("instrumental"))
    lines = parse_lrc(synced) if synced.strip() else []
    if instrumental:
        status = "instrumental"
    elif lines:
        status = "ready"
    else:
        return None
    return LyricsResult(
        status=status,
        lines=lines,
        synced_lyrics=synced,
        plain_lyrics=plain,
        instrumental=instrumental,
        record_id=data.get("id"),
        track_name=str(data.get("track_name") or ""),
        artist_name=str(data.get("artist_name") or ""),
        album_name=str(data.get("album_name") or ""),
        duration=_to_float(data.get("duration")),
    )


def has_local_lyrics(song_id):
    path = _lyrics_path(song_id)
    return path is not None and os.path.exists(path)


def delete_lyrics(song_id):
    path = _lyrics_path(song_id)
    if path is None:
        return
    try:
        os.remove(path)
    except OSError:
        pass


# ---------------------------------------------------------------------------
# LRCLIB lookup
# ---------------------------------------------------------------------------

_BRACKET_RE = re.compile(r"\s*[\(\[\{【]\s*([^\)\]\}】]*)\s*[\)\]\}】]\s*")
_TRACK_NOISE = (
    "official", "video", "audio", "lyric", "lyrics", "mv", "m/v",
    "music video", "visualizer", "visualiser", "hd", "4k", "8k",
    "remaster", "remastered", "color coded", "color-coded", "eng sub",
)
_TRAILING_NOISE_RE = re.compile(
    r"\s*(?:[-–—|:]\s*)?(?:official\s+(?:music\s+)?(?:video|audio|lyric\s+video)|"
    r"lyric\s+video|music\s+video|visualizer)\s*$",
    re.IGNORECASE,
)


def _is_track_noise(body):
    lowered = body.lower()
    return any(word in lowered for word in _TRACK_NOISE)


def clean_track_name(title):
    value = str(title or "").strip()
    if not value:
        return ""
    previous = None
    while value != previous:
        previous = value
        value = _BRACKET_RE.sub(
            lambda m: "" if _is_track_noise(m.group(1)) else m.group(0), value
        )
        value = _TRAILING_NOISE_RE.sub("", value)
        value = value.strip(" -–—|")
    return re.sub(r"\s+", " ", value).strip()


def clean_artist_name(artist):
    value = str(artist or "").strip()
    if not value:
        return ""
    original = value
    value = re.sub(r"\s*-\s*Topic\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(
        r"\s*Official\s+YouTube\s+Channel\s*$", "", value, flags=re.IGNORECASE
    )
    value = re.sub(r"\s*VEVO\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(r"\s+", " ", value).strip()
    return value or original


def _strip_artist_prefix(track, artist):
    """Turn 'Artist - Song' into 'Song' when the title repeats the artist."""
    if not track or not artist:
        return track
    if track.casefold().startswith(artist.casefold()):
        rest = track[len(artist):]
        match = re.match(r"\s*[-–—|:]\s*(.+)", rest)
        if match:
            stripped = match.group(1).strip()
            if stripped:
                return stripped
    return track


def extract_query_metadata(song):
    if not isinstance(song, dict):
        return LyricsQuery()
    raw_track = song.get("song_track") or song.get("song_name") or ""
    raw_artist = song.get("song_artist_meta") or song.get("song_artist") or ""
    track = clean_track_name(raw_track)
    artist = clean_artist_name(raw_artist)
    if not song.get("song_track"):
        track = _strip_artist_prefix(track, artist)
    return LyricsQuery(
        track=track,
        artist=artist,
        album=str(song.get("song_album") or "").strip(),
        duration=_to_float(song.get("song_duration")),
    )


def _request_json(url, timeout=None):
    timeout = LYRICS_TIMEOUT if timeout is None else timeout
    request = urllib.request.Request(
        url,
        headers={"User-Agent": USER_AGENT, "Accept": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            raw = response.read()
        return json.loads(raw.decode("utf-8", "replace"))
    except urllib.error.HTTPError as exc:
        # 404 is a normal "no exact match" from /get; treat all HTTP errors as
        # a failed lookup so search fallbacks can still run.
        if exc.code != 404:
            print(f"[lyrics] LRCLIB HTTP {exc.code} for {url}")
        return None
    except Exception as exc:
        print(f"[lyrics] LRCLIB request failed: {exc!r}")
        return None


def _build_url(path, params):
    return f"{LRCLIB_BASE}{path}?{urllib.parse.urlencode(params)}"


def _normalize_match_text(value):
    return re.sub(r"[^a-z0-9]+", " ", str(value or "").casefold()).strip()


def _record_to_result(record):
    if not isinstance(record, dict):
        return None
    synced = record.get("syncedLyrics")
    if not isinstance(synced, str):
        synced = ""
    plain = record.get("plainLyrics")
    if not isinstance(plain, str):
        plain = ""
    instrumental = bool(record.get("instrumental"))
    lines = parse_lrc(synced) if synced.strip() else []
    if instrumental:
        status = "instrumental"
    elif lines:
        status = "ready"
    else:
        status = "unavailable"
    return LyricsResult(
        status=status,
        lines=lines,
        synced_lyrics=synced,
        plain_lyrics=plain,
        instrumental=instrumental,
        record_id=record.get("id"),
        track_name=str(record.get("trackName") or ""),
        artist_name=str(record.get("artistName") or ""),
        album_name=str(record.get("albumName") or ""),
        duration=_to_float(record.get("duration")),
    )


def _candidate_score(record, query):
    if not isinstance(record, dict):
        return None
    synced = record.get("syncedLyrics")
    has_synced = isinstance(synced, str) and bool(synced.strip())
    if not has_synced and not record.get("instrumental"):
        return None
    score = 0.0
    record_duration = _to_float(record.get("duration"))
    if query.duration > 0 and record_duration > 0:
        delta = abs(record_duration - query.duration)
        if delta > 20:
            return None
        score -= delta
    record_track = _normalize_match_text(record.get("trackName"))
    query_track = _normalize_match_text(query.track)
    if query_track and record_track:
        if record_track == query_track:
            score += 10
        elif query_track in record_track or record_track in query_track:
            score += 5
    record_artist = _normalize_match_text(record.get("artistName"))
    query_artist = _normalize_match_text(query.artist)
    if query_artist and record_artist:
        if record_artist == query_artist:
            score += 6
        elif query_artist in record_artist or record_artist in query_artist:
            score += 3
    if has_synced:
        score += 2
    else:
        score -= 1
    return score


def _pick_candidate(candidates, query):
    best = None
    best_score = None
    for record in candidates:
        score = _candidate_score(record, query)
        if score is None:
            continue
        if best_score is None or score > best_score:
            best = record
            best_score = score
    return best


def _lookup_record_sync(song):
    query = extract_query_metadata(song)
    if not query.track:
        return None

    if query.track and query.artist and query.album and query.duration > 0:
        exact = _request_json(_build_url("/get", {
            "track_name": query.track,
            "artist_name": query.artist,
            "album_name": query.album,
            "duration": int(round(query.duration)),
        }))
        if isinstance(exact, dict):
            result = _record_to_result(exact)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    candidates = []
    if query.artist:
        data = _request_json(_build_url("/search", {
            "track_name": query.track,
            "artist_name": query.artist,
        }))
        if isinstance(data, list):
            candidates.extend(data)
        else:
            single = _record_to_result(data) if isinstance(data, dict) else None
            if single is not None:
                candidates.append(data)

    best = _pick_candidate(candidates, query)
    if best is not None:
        result = _record_to_result(best)
        if result is not None and result.status in ("ready", "instrumental"):
            return result

    query_string = f"{query.track} {query.artist}".strip()
    if query_string:
        data = _request_json(_build_url("/search", {"q": query_string}))
        if isinstance(data, list):
            best = _pick_candidate(data, query)
            if best is not None:
                result = _record_to_result(best)
                if result is not None and result.status in ("ready", "instrumental"):
                    return result
    return None


def lookup_lyrics(song):
    """Blocking LRCLIB lookup for a song; saves ready/instrumental results."""
    try:
        result = _lookup_record_sync(song)
    except Exception as exc:
        print(f"[lyrics] lookup error: {exc!r}")
        return unavailable_result()
    if result is None:
        return unavailable_result()
    if result.status in ("ready", "instrumental"):
        save_lyrics(song.get("song_id") if isinstance(song, dict) else None, result)
    return result


_inflight = {}


def _start_lookup_task(song_id, song):
    task = _inflight.get(song_id)
    if task is not None and task.done():
        _inflight.pop(song_id, None)
        task = None
    if task is None:
        task = asyncio.create_task(asyncio.to_thread(lookup_lyrics, song))
        _inflight[song_id] = task

        def _clear(done_task, sid=song_id):
            if _inflight.get(sid) is done_task:
                _inflight.pop(sid, None)

        task.add_done_callback(_clear)
    return task


async def fetch_lyrics_async(song):
    """Return cached lyrics, or fetch once with in-flight deduplication."""
    song_id = song.get("song_id") if isinstance(song, dict) else None
    cached = load_lyrics(song_id)
    if cached is not None:
        return cached
    if not song_id:
        return await asyncio.to_thread(lookup_lyrics, song)
    task = _start_lookup_task(song_id, song)
    try:
        return await asyncio.shield(task)
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[lyrics] fetch error: {exc!r}")
        return unavailable_result()


async def refresh_lyrics_async(song):
    """Force a fresh LRCLIB lookup, ignoring and replacing any local file."""
    song_id = song.get("song_id") if isinstance(song, dict) else None
    if not song_id:
        return await asyncio.to_thread(lookup_lyrics, song)
    # Remove the cached file first so concurrent normal reads also wait for
    # the fresh lookup rather than serving stale lyrics.
    delete_lyrics(song_id)
    task = _start_lookup_task(song_id, song)
    try:
        result = await asyncio.shield(task)
    except asyncio.CancelledError:
        raise
    except Exception as exc:
        print(f"[lyrics] refresh error: {exc!r}")
        return unavailable_result()
    if result is not None and result.status in ("ready", "instrumental"):
        save_lyrics(song_id, result)
    return result if result is not None else unavailable_result()

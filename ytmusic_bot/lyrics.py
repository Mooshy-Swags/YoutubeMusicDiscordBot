"""LRCLIB lyrics lookup, local per-song storage, and live display rendering."""

import asyncio
import json
import os
import re
import unicodedata
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from datetime import datetime, timezone
from functools import lru_cache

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


_JAPANESE_RE = re.compile(
    r"[぀-ヿ㐀-䶿一-鿿豈-﫿ｦ-ﾟ]"
)
_kakasi_converter = None
_kakasi_unavailable = False


def _get_kakasi():
    global _kakasi_converter, _kakasi_unavailable
    if _kakasi_converter is not None or _kakasi_unavailable:
        return _kakasi_converter
    try:
        import pykakasi
        _kakasi_converter = pykakasi.kakasi()
    except Exception as exc:
        _kakasi_unavailable = True
        print(f"[lyrics] pykakasi unavailable; Japanese romaji disabled: {exc!r}")
    return _kakasi_converter


def has_japanese(text):
    return bool(isinstance(text, str) and _JAPANESE_RE.search(text))


@lru_cache(maxsize=1024)
def to_romaji(text):
    """Return a romaji rendering for a Japanese lyric line, or ''."""
    if not has_japanese(text):
        return ""
    converter = _get_kakasi()
    if converter is None:
        return ""
    try:
        items = converter.convert(text)
    except Exception:
        return ""
    pieces = []
    for item in items:
        value = (item.get("hepburn") or item.get("romaji")
                 or item.get("kunrei") or item.get("orig") or "")
        value = str(value).strip()
        if value:
            pieces.append(value)
    result = " ".join(pieces)
    result = unicodedata.normalize("NFKC", result)
    result = re.sub(r"\s+", " ", result).strip()
    result = re.sub(r"\s+([,.!?:;])", r"\1", result)
    return result


def _bold_progress(text, fraction):
    if fraction is None:
        return _escape_markdown(text)
    if fraction >= 1.0:
        return f"**{_escape_markdown(text)}**"
    chars = int(fraction * len(text))
    if chars < 1:
        chars = 1
    if chars >= len(text):
        return f"**{_escape_markdown(text)}**"
    sung = _escape_markdown(text[:chars])
    rest = _escape_markdown(text[chars:])
    return f"**{sung}**{rest}"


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
        fraction = None
        if j == index:
            end_time = _line_end_time(lines, j, song_duration)
            span = end_time - line.time
            if span <= 0:
                fraction = 1.0
            else:
                fraction = (elapsed - line.time) / span
                fraction = max(0.0, min(1.0, fraction))
        romaji = to_romaji(line.text)
        if romaji:
            rendered.append(_bold_progress(romaji, fraction))
        rendered.append(_bold_progress(line.text, fraction))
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

_BRACKET_RE = re.compile(
    r"\s*[\(\[\{【「『〈《〔]\s*([^\)\]\}】」』〉》〕]*)\s*[\)\]\}】」』〉》〕]\s*"
)
_TRACK_NOISE = (
    "official", "video", "audio", "lyric", "lyrics", "mv", "m/v",
    "music video", "visualizer", "visualiser", "hd", "4k", "8k",
    "remaster", "remastered", "color coded", "color-coded", "eng sub",
    "公式", "オフィシャル", "ミュージックビデオ", "ミュージック・ビデオ",
    "リリックビデオ", "リリック・ビデオ", "リリック", "歌詞付き",
    "歌詞あり", "歌詞", "動画", "高画質", "高音質", "フルバージョン",
)
_TRAILING_NOISE_RE = re.compile(
    r"\s*(?:[-–—|:／/]\s*)?(?:"
    r"official\s+(?:music\s+)?(?:video|audio|lyric\s+video)|"
    r"lyric\s+video|music\s+video|visualizer|visualiser|mv|m/v|"
    r"公式\s*(?:mv|music\s*video|ミュージックビデオ|ミュージック・ビデオ|"
    r"動画|オーディオ|音源)?|"
    r"オフィシャル\s*(?:mv|music\s*video|ミュージックビデオ|"
    r"ミュージック・ビデオ|動画)?|"
    r"ミュージックビデオ|ミュージック・ビデオ|リリックビデオ|"
    r"リリック・ビデオ|歌詞付き|歌詞あり|歌詞|full\s*ver\.?|short\s*ver\.?"
    r")\s*$",
    re.IGNORECASE,
)
_QUOTED_TITLE_RE = re.compile(r"^.+?[「『](.+?)[」』]\s*$")
_TITLE_SEPARATOR_RE = re.compile(r"\s+[-–—/]\s+|\s*[|｜]\s*")


def _is_track_noise(body):
    lowered = body.casefold()
    return any(word in lowered for word in _TRACK_NOISE)


def clean_track_name(title):
    value = unicodedata.normalize("NFKC", str(title or "")).strip()
    if not value:
        return ""
    previous = None
    while value != previous:
        previous = value
        value = _BRACKET_RE.sub(
            lambda m: "" if _is_track_noise(m.group(1)) else m.group(0), value
        )
        value = _TRAILING_NOISE_RE.sub("", value)
        value = value.strip(" -–—|:／/")
    return re.sub(r"\s+", " ", value).strip()


def clean_artist_name(artist):
    if isinstance(artist, (list, tuple)):
        artist = ", ".join(str(item) for item in artist if item)
    value = unicodedata.normalize("NFKC", str(artist or "")).strip()
    if not value:
        return ""
    original = value
    value = re.sub(r"\s*-\s*Topic\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(
        r"\s*Official\s+YouTube\s+Channel\s*$", "", value, flags=re.IGNORECASE
    )
    value = re.sub(
        r"\s*公式\s*(?:YouTube\s*)?チャンネル\s*$",
        "", value, flags=re.IGNORECASE,
    )
    value = re.sub(
        r"\s*オフィシャル\s*(?:YouTube\s*)?チャンネル\s*$",
        "", value, flags=re.IGNORECASE,
    )
    value = re.sub(r"\s*公式\s*$", "", value)
    value = re.sub(r"\s*VEVO\s*$", "", value, flags=re.IGNORECASE)
    value = re.sub(r"\s+", " ", value).strip()
    return value or original


def _strip_artist_prefix(track, artist):
    """Turn 'Artist - Song' into 'Song' when the title repeats the artist."""
    if not track or not artist:
        return track
    if track.casefold().startswith(artist.casefold()):
        rest = track[len(artist):]
        match = re.match(r"\s*[-–—|:／/]\s*(.+)", rest)
        if match:
            stripped = match.group(1).strip()
            if stripped:
                return stripped
    return track


def _extract_quoted_title(track):
    match = _QUOTED_TITLE_RE.match(str(track or "").strip())
    if match:
        inner = match.group(1).strip()
        if inner:
            return inner
    return ""


def _add_unique(values, value):
    value = re.sub(r"\s+", " ", str(value or "")).strip()
    if not value:
        return False
    if any(existing.casefold() == value.casefold() for existing in values):
        return False
    values.append(value)
    return True


_TITLE_ARTIST_NOISE = (
    "アニメ", "オープニング", "エンディング", "主題歌", "挿入歌",
    "ノンクレジット", "映像", "キャラクター",
)


def _artist_from_title(title):
    value = unicodedata.normalize("NFKC", str(title or "")).strip()
    if not value:
        return ""
    matches = list(re.finditer(r"[「『]([^」』]+)[」』]", value))
    if not matches:
        return ""
    prefix = value[:matches[-1].start()].strip()
    if not prefix:
        return ""
    parts = re.split(r"\s*[|｜/／]\s*", prefix)
    candidate = parts[-1].strip(" -–—:：")
    if not candidate or len(candidate) > 50:
        return ""
    lowered = candidate.casefold()
    if any(word in lowered for word in _TITLE_ARTIST_NOISE):
        return ""
    return clean_artist_name(candidate)


def _artist_variants(song):
    variants = []
    meta_artist = clean_artist_name(song.get("song_artist_meta"))
    if meta_artist:
        _add_unique(variants, meta_artist)
    title_artist = _artist_from_title(clean_track_name(song.get("song_name")))
    if title_artist:
        _add_unique(variants, title_artist)
    channel_artist = clean_artist_name(song.get("song_artist"))
    if channel_artist:
        _add_unique(variants, channel_artist)
    base = list(variants)
    for artist in base:
        parts = re.split(
            r"\s*(?:/|／|,|、|&|×|\bfeat\.?\b|\bft\.?\b)\s*",
            artist,
            flags=re.IGNORECASE,
        )
        for part in parts:
            part = clean_artist_name(part)
            if part and part.casefold() != artist.casefold():
                _add_unique(variants, part)
    return variants


def _track_variants(song, artists):
    variants = []
    if song.get("song_track"):
        _add_unique(variants, clean_track_name(song.get("song_track")))
    title = clean_track_name(song.get("song_name"))
    if title:
        for artist in artists:
            stripped = _strip_artist_prefix(title, artist)
            if stripped != title:
                _add_unique(variants, stripped)
        quoted = _extract_quoted_title(title)
        if quoted:
            _add_unique(variants, quoted)
        separators = list(_TITLE_SEPARATOR_RE.finditer(title))
        if separators:
            tail = title[separators[-1].end():].strip()
            _add_unique(variants, tail)
        _add_unique(variants, title)
    return variants


def extract_query_variants(song):
    if not isinstance(song, dict):
        return []
    album = unicodedata.normalize(
        "NFKC", str(song.get("song_album") or "")
    ).strip()
    duration = _to_float(song.get("song_duration"))
    artists = _artist_variants(song)
    tracks = _track_variants(song, artists)
    if not tracks:
        return []
    queries = []
    seen = set()

    def add(track, artist):
        key = (track.casefold(), artist.casefold())
        if key in seen:
            return
        seen.add(key)
        queries.append(LyricsQuery(
            track=track, artist=artist, album=album, duration=duration
        ))

    for track in tracks:
        if artists:
            for artist in artists:
                add(track, artist)
        else:
            add(track, "")
    return queries


def extract_query_metadata(song):
    variants = extract_query_variants(song)
    return variants[0] if variants else LyricsQuery()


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


def _fold_kana(char):
    code = ord(char)
    if 0x30A1 <= code <= 0x30F6:
        return chr(code - 0x60)
    return char


def _normalize_match_text(value):
    normalized = unicodedata.normalize("NFKC", str(value or "")).casefold()
    parts = []
    pending_space = False
    for char in normalized:
        if char.isalnum():
            if pending_space and parts:
                parts.append(" ")
            parts.append(_fold_kana(char))
            pending_space = False
        else:
            pending_space = True
    return "".join(parts).strip()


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
    text_score = 0.0
    record_track = _normalize_match_text(record.get("trackName"))
    query_track = _normalize_match_text(query.track)
    if query_track and record_track:
        if record_track == query_track:
            text_score += 12
        elif query_track in record_track or record_track in query_track:
            text_score += 6
    record_artist = _normalize_match_text(record.get("artistName"))
    query_artist = _normalize_match_text(query.artist)
    if query_artist and record_artist:
        if record_artist == query_artist:
            text_score += 8
        elif query_artist in record_artist or record_artist in query_artist:
            text_score += 4
    score = text_score * 10
    record_duration = _to_float(record.get("duration"))
    if query.duration > 0 and record_duration > 0:
        delta = abs(record_duration - query.duration)
        if delta > 90 and text_score < 12:
            return None
        score -= min(delta, 60)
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


def _pick_for_queries(candidates, queries):
    best = None
    best_score = None
    for record in candidates:
        score = None
        for query in queries:
            value = _candidate_score(record, query)
            if value is not None and (score is None or value > score):
                score = value
        if score is not None and (best_score is None or score > best_score):
            best = record
            best_score = score
    return best


def _is_strong_match(record, query):
    if not isinstance(record, dict):
        return False
    synced = record.get("syncedLyrics")
    if not (isinstance(synced, str) and synced.strip()) \
            and not record.get("instrumental"):
        return False
    record_track = _normalize_match_text(record.get("trackName"))
    query_track = _normalize_match_text(query.track)
    if not record_track or not query_track or record_track != query_track:
        return False
    record_artist = _normalize_match_text(record.get("artistName"))
    query_artist = _normalize_match_text(query.artist)
    if query_artist and record_artist:
        if not (record_artist == query_artist
                or query_artist in record_artist
                or record_artist in query_artist):
            return False
    record_duration = _to_float(record.get("duration"))
    if query.duration > 0 and record_duration > 0:
        if abs(record_duration - query.duration) > 45:
            return False
    return True


def _lookup_record_sync(song):
    queries = extract_query_variants(song)
    if not queries:
        return None
    primary = queries[0]

    if primary.track and primary.artist and primary.album and primary.duration > 0:
        exact = _request_json(_build_url("/get", {
            "track_name": primary.track,
            "artist_name": primary.artist,
            "album_name": primary.album,
            "duration": int(round(primary.duration)),
        }))
        if isinstance(exact, dict):
            result = _record_to_result(exact)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    candidates = []

    def add_records(data):
        if isinstance(data, list):
            candidates.extend(data)
        elif isinstance(data, dict):
            candidates.append(data)

    def has_strong(candidate):
        return candidate is not None and any(
            _is_strong_match(candidate, query) for query in queries
        )

    search_queries = []
    seen_search = set()
    for query in queries:
        if not query.track:
            continue
        key = (query.track.casefold(), query.artist.casefold())
        if key in seen_search:
            continue
        seen_search.add(key)
        search_queries.append(query)
        if len(search_queries) >= 4:
            break

    for query in search_queries:
        params = {"track_name": query.track}
        if query.artist:
            params["artist_name"] = query.artist
        add_records(_request_json(_build_url("/search", params)))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    # Free-text search fallback with the primary and an alternate query.
    q_strings = []
    seen_q = set()
    for query in queries[:3]:
        text = f"{query.track} {query.artist}".strip()
        key = text.casefold()
        if text and key not in seen_q:
            seen_q.add(key)
            q_strings.append(text)
        if len(q_strings) >= 2:
            break
    for text in q_strings:
        add_records(_request_json(_build_url("/search", {"q": text})))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    # Last resort: search by track title alone, which helps when the artist
    # is credited differently (e.g. English metadata vs a Japanese credit).
    if primary.track and primary.track.casefold() not in seen_q:
        add_records(_request_json(_build_url("/search", {"q": primary.track})))
        best = _pick_for_queries(candidates, queries)
        if has_strong(best):
            result = _record_to_result(best)
            if result is not None and result.status in ("ready", "instrumental"):
                return result

    best = _pick_for_queries(candidates, queries)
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

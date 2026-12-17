import json
import os
import re
import urllib.request
from urllib.parse import parse_qs, urlparse

import yt_dlp
from dotenv import load_dotenv
from yt_dlp.utils import DownloadError, GeoRestrictedError

from .paths import MUSIC_CACHE as _MUSIC_CACHE_PATH

load_dotenv()

MUSIC_CACHE = str(_MUSIC_CACHE_PATH)
SEARCH_LIMIT = 5

# Lightweight integrity checks for downloaded audio. These only stat the file
# and read a small header window, so they are cheap enough to run per song.
MIN_AUDIO_BYTES = 4096
AUDIO_CHECK_BYTES = 16384
AUDIO_FRAME_SEARCH_BYTES = 256
MIN_ASSUMED_BPS = 4000  # far below real music bitrate; catches gross truncation
MAX_DURATION_FLOOR_BYTES = 2 * 1024 * 1024  # cap in case metadata duration is bogus

DOWNLOAD_OPTIONS = {
    "format": "bestaudio/best",
    "outtmpl": os.path.join(MUSIC_CACHE, "%(id)s.%(ext)s"),
    "postprocessors": [{"key": "FFmpegExtractAudio", "preferredcodec": "mp3", "preferredquality": "2"}],
    "postprocessor_args": {"FFmpegExtractAudio": ["-map_metadata", "-1"]},
    "noplaylist": True,
    "quiet": False,
    "nooverwrites": True,
    "socket_timeout": 30,
}

SEARCH_OPTIONS = {
    "quiet": True,
    "extract_flat": True,
    "noplaylist": True,
    "socket_timeout": 30,
}

PLAYLIST_OPTIONS = {
    **DOWNLOAD_OPTIONS,
    "noplaylist": False,
    "extract_flat": True,
    "ignoreerrors": True,
}

# Messages yt-dlp produces when a video is blocked in the current region.
_GEO_ERROR_HINTS = (
    "not available in your country",
    "not available in your region",
    "not available from your location",
    "uploader has not made this video available",
    "geo restriction",
    "geo restricted",
    "geo-restricted",
    "geo blocked",
    "geo-blocked",
)


class GeoBlockedError(Exception):
    """Raised when a download fails because the video is geo-restricted."""


_UNAVAILABLE_ERROR_HINTS = (
    "video unavailable",
    "this video is not available",
    "video is unavailable",
)

_YT_PAGE_HEADERS = {
    "User-Agent": (
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
        "(KHTML, like Gecko) Chrome/126.0 Safari/537.36"
    ),
    "Accept-Language": "en-US,en;q=0.9",
    "Cookie": "CONSENT=YES+cb.20210328-17-p0.en+FX+000",
}


def is_unavailable_error(exc):
    """True for the generic 'video unavailable' error YouTube sometimes gives
    for region blocks instead of the explicit geo-restriction message."""
    message = str(exc).lower()
    return any(hint in message for hint in _UNAVAILABLE_ERROR_HINTS)


def _fetch_player_response(url):
    request = urllib.request.Request(url, headers=_YT_PAGE_HEADERS)
    with urllib.request.urlopen(request, timeout=15) as response:
        html = response.read().decode("utf-8", errors="replace")
    match = re.search(r"ytInitialPlayerResponse\s*=\s*\{", html)
    if match is None:
        return None
    try:
        data, _ = json.JSONDecoder().raw_decode(html, match.end() - 1)
    except ValueError:
        return None
    return data


def is_region_blocked(url, song_id=None):
    """True when YouTube marks the video unplayable for this region.

    yt-dlp reports some region blocks as a plain 'Video unavailable' error, but
    the watch page still lists the countries where the video is allowed.
    """
    parsed = urlparse(url)
    if not song_id:
        ids = parse_qs(parsed.query).get("v")
        song_id = ids[0] if ids else None
        if not song_id and parsed.netloc.endswith("youtu.be"):
            song_id = parsed.path.lstrip("/").split("/")[0] or None
    if song_id:
        # The desktop watch page embeds the player response; the Music and
        # short-link frontends do not.
        url = f"https://www.youtube.com/watch?v={song_id}"
    try:
        data = _fetch_player_response(url)
    except Exception:
        return False
    if not data:
        return False
    status = (data.get("playabilityStatus") or {}).get("status")
    microformat = ((data.get("microformat") or {}).get("playerMicroformatRenderer") or {})
    countries = microformat.get("availableCountries")
    return status in ("UNPLAYABLE", "ERROR") and bool(countries)


def get_unplayable_info(url):
    """Fetch song metadata even when the video has no playable formats."""
    options = {**DOWNLOAD_OPTIONS, "quiet": True, "no_warnings": True,
               "ignore_no_formats_error": True}
    try:
        with yt_dlp.YoutubeDL(options) as ydl:
            info = ydl.extract_info(url, download=False)
    except Exception:
        return None
    if not info:
        return None
    return {**_song_dict(info), "url": info.get("webpage_url") or url}


def is_geo_block(exc):
    """True if this exception (or anything it wraps) is a geo-restriction."""
    stack = [exc]
    seen = set()
    while stack:
        current = stack.pop()
        if current is None or id(current) in seen:
            continue
        seen.add(id(current))
        if isinstance(current, GeoRestrictedError):
            return True
        message = str(current).lower()
        if any(hint in message for hint in _GEO_ERROR_HINTS):
            return True
        exc_info = getattr(current, "exc_info", None)
        if exc_info and len(exc_info) >= 2:
            stack.append(exc_info[1])
        stack.append(current.__cause__)
        stack.append(current.__context__)
    return False


def _song_dict(info):
    thumbnails = info.get("thumbnails") or []
    cover = info.get("thumbnail")
    if not cover and thumbnails:
        cover = thumbnails[-1].get("url")
    return {
        "song_id": info.get("id"),
        "song_name": info.get("title"),
        "song_artist": info.get("channel") or info.get("uploader"),
        "song_duration": info.get("duration"),
        "song_album": info.get("album"),
        "song_cover": cover,
    }


def get_song_info(url):
    def fetch():
        with yt_dlp.YoutubeDL({**DOWNLOAD_OPTIONS, "quiet": True}) as ydl:
            return ydl.extract_info(url, download=False)

    info = fetch()
    page_url = info.get("webpage_url") or url
    return _song_dict(info), info.get("id"), page_url


def download_song(song_id, url, expected_duration=None):
    path = get_path(song_id)
    if os.path.exists(path):
        if is_valid_audio(path, expected_duration):
            return True
        print(f"[integrity] removing invalid cached audio: {path}")
        try:
            os.remove(path)
        except OSError:
            return False

    def fetch():
        with yt_dlp.YoutubeDL(dict(DOWNLOAD_OPTIONS)) as ydl:
            return ydl.download([url])

    try:
        fetch()
    except Exception as exc:
        if is_geo_block(exc) or (is_unavailable_error(exc) and is_region_blocked(url)):
            raise GeoBlockedError(str(exc)) from exc
        if isinstance(exc, DownloadError):
            try:
                os.remove(path)
            except OSError:
                pass
            return False
        raise

    if is_valid_audio(path, expected_duration):
        return True
    print(f"[integrity] downloaded audio failed validation: {path}")
    try:
        os.remove(path)
    except OSError:
        pass
    return False


def get_song(url):
    song_info, song_id, url = get_song_info(url)
    download_song(song_id, url)
    return song_info, song_id


def search(query, limit=SEARCH_LIMIT):
    """Return up to `limit` downloadable options for a text search."""
    search_url = f"https://www.youtube.com/results?search_query={query}"

    def fetch():
        with yt_dlp.YoutubeDL(dict(SEARCH_OPTIONS)) as ydl:
            return ydl.extract_info(search_url, download=False)

    results = fetch()
    options = []
    for e in results.get("entries", []) or []:
        if not e or e.get("ie_key") not in (None, "Youtube"):
            continue
        url = e.get("webpage_url") or e.get("url")
        if not url or not e.get("id") or "playlist?" in url:
            continue
        options.append({**_song_dict(e), "url": url})
        if len(options) >= limit:
            break
    return options


def is_playlist_url(url):
    """True when the query should be expanded as a YouTube playlist.

    Recognises both /playlist?list=... pages and watch URLs carrying a list
    parameter, while leaving endless auto-generated mixes (list=RD…) as single
    videos.
    """
    if "://" not in url:
        url = "https://" + url
    parsed = urlparse(url)
    netloc = parsed.netloc.lower()
    if "youtube.com" not in netloc and not netloc.endswith("youtu.be"):
        return False
    if "playlist?" in url:
        return True
    list_ids = parse_qs(parsed.query).get("list")
    return bool(list_ids) and not list_ids[0].startswith("RD")


def _normalize_playlist_url(url):
    """Turn a watch/short URL carrying ?list= into the playlist page URL."""
    if "://" not in url:
        url = "https://" + url
    if "playlist?" in url:
        return url
    list_ids = parse_qs(urlparse(url).query).get("list")
    if list_ids:
        return f"https://www.youtube.com/playlist?list={list_ids[0]}"
    return url


def get_playlist_info(playlist_url):
    playlist_url = _normalize_playlist_url(playlist_url)

    def fetch():
        with yt_dlp.YoutubeDL({**PLAYLIST_OPTIONS, "quiet": True}) as ydl:
            return ydl.extract_info(playlist_url, download=False)

    info = fetch()
    entries = []
    for e in info.get("entries") or []:
        if not e or not e.get("id"):
            continue
        url = e.get("webpage_url") or e.get("url") or f"https://www.youtube.com/watch?v={e.get('id')}"
        entries.append((_song_dict(e), e.get("id"), url))
    return info.get("title"), entries


def get_playlist(playlist_url):
    _, entries = get_playlist_info(playlist_url)
    playlist = [e[0] for e in entries]
    song_ids = [e[1] for e in entries]
    for _, song_id, url in entries:
        download_song(song_id, url)
    return playlist, song_ids


def delete_song(song_id):
    os.remove(os.path.join(MUSIC_CACHE, f"{song_id}.mp3"))


def get_path(song_id):
    return os.path.join(MUSIC_CACHE, f"{song_id}.mp3")


def _mp3_frame_header_ok(header):
    if len(header) < 4:
        return False
    first, second, third = header[0], header[1], header[2]
    if first != 0xFF or (second & 0xE0) != 0xE0:
        return False
    version = (second >> 3) & 0x03
    layer = (second >> 1) & 0x03
    if version == 0x01 or layer == 0x00:
        return False
    bitrate = (third >> 4) & 0x0F
    sample_rate = (third >> 2) & 0x03
    return bitrate != 0x0F and sample_rate != 0x03


_MP3_BITRATES = {
    3: (0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320),
    2: (0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160),
}
_MP3_BITRATES[0] = _MP3_BITRATES[2]
_MP3_SAMPLE_RATES = {
    3: (44100, 48000, 32000),
    2: (22050, 24000, 16000),
    0: (11025, 12000, 8000),
}


def _mp3_frame_length(header):
    """Length of a Layer III frame in bytes, or None if it cannot be computed."""
    version = (header[1] >> 3) & 0x03
    layer = (header[1] >> 1) & 0x03
    if layer != 1 or version == 1:
        return None
    bitrate_index = (header[2] >> 4) & 0x0F
    sample_rate_index = (header[2] >> 2) & 0x03
    padding = (header[2] >> 1) & 0x01
    bitrates = _MP3_BITRATES.get(version)
    sample_rates = _MP3_SAMPLE_RATES.get(version)
    if not bitrates or not sample_rates:
        return None
    if bitrate_index <= 0 or bitrate_index >= len(bitrates) or sample_rate_index >= 3:
        return None
    bitrate = bitrates[bitrate_index] * 1000
    sample_rate = sample_rates[sample_rate_index]
    coefficient = 144 if version == 3 else 72
    return coefficient * bitrate // sample_rate + padding


def _find_chained_frame(data):
    """Find a frame header near the start and verify the following frame lines up."""
    limit = min(len(data) - 4, AUDIO_FRAME_SEARCH_BYTES)
    index = data.find(b"\xff")
    while index != -1 and index <= limit:
        header = data[index:index + 4]
        if _mp3_frame_header_ok(header):
            layer = (header[1] >> 1) & 0x03
            if layer != 1:
                return True  # non-Layer III: accept a plausible header
            length = _mp3_frame_length(header)
            if length is not None and index + length + 4 <= len(data):
                following = data[index + length:index + length + 4]
                if _mp3_frame_header_ok(following):
                    return True
        index = data.find(b"\xff", index + 1)
    return False


def _ends_on_frame_boundary(path, size):
    """True when a Layer III frame ends exactly at EOF (or before an ID3v1 tag).

    This catches files truncated mid-frame without parsing the whole track.
    """
    tail_length = min(size, 4096)
    try:
        with open(path, "rb") as f:
            f.seek(size - tail_length)
            tail = f.read(tail_length)
    except OSError:
        return False
    end = size
    if tail_length >= 128 and tail[-128:-125] == b"TAG":
        end -= 128
    base = size - tail_length
    index = tail.rfind(b"\xff")
    while index != -1:
        if index + 4 <= len(tail):
            header = tail[index:index + 4]
            if _mp3_frame_header_ok(header):
                length = _mp3_frame_length(header)
                if length is not None and base + index + length == end:
                    return True
        index = tail.rfind(b"\xff", 0, index)
    return False


def is_valid_audio(path, expected_duration=None):
    """Cheap sanity check: plausible size, tag/header and an MP3 frame sync.

    This is intentionally not a full decode. It catches empty, truncated,
    mislabeled or garbage files without loading or decoding the whole track.
    """
    try:
        size = os.path.getsize(path)
        if size < MIN_AUDIO_BYTES:
            return False
        try:
            duration = float(expected_duration) if expected_duration is not None else 0.0
        except (TypeError, ValueError):
            duration = 0.0
        if duration > 0:
            # A 4 kbps floor leaves a wide margin below any real music encoding.
            minimum = min(int(duration * MIN_ASSUMED_BPS / 8), MAX_DURATION_FLOOR_BYTES)
            if size < minimum:
                return False
        with open(path, "rb") as f:
            prefix = f.read(10)
            if len(prefix) < 4:
                return False
            if prefix.startswith(b"ID3"):
                if len(prefix) < 10:
                    return False
                tag_size = (((prefix[6] & 0x7F) << 21)
                            | ((prefix[7] & 0x7F) << 14)
                            | ((prefix[8] & 0x7F) << 7)
                            | (prefix[9] & 0x7F))
                f.seek(10 + tag_size)
                if not _find_chained_frame(f.read(AUDIO_CHECK_BYTES)):
                    return False
            else:
                f.seek(0)
                if not _find_chained_frame(f.read(AUDIO_CHECK_BYTES)):
                    return False
        return _ends_on_frame_boundary(path, size)
    except OSError:
        return False


def ensure_audio(song):
    try:
        song_id = song["song_id"]
        return download_song(
            song_id,
            f"https://www.youtube.com/watch?v={song_id}",
            song.get("song_duration"),
        )
    except Exception:
        return False


if __name__ == "__main__":
    #print(get_song("https://music.youtube.com/watch?v=1re05dQMhzw"))
    #print(search("galaxy collapse"))
    print(get_playlist("https://music.youtube.com/playlist?list=PLYp3m3DR_pa1X4NSPwbS5oAY7bdACKoxd"))
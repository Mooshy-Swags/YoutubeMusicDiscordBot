import asyncio
import json
import math
import os
import random
import re
import time
from datetime import datetime, timedelta, timezone
from urllib.parse import parse_qs, urlparse

from . import lyrics, music
from .config import env_bool, env_float, env_int
from .paths import PLAYLIST_CACHE as _PLAYLIST_CACHE_PATH
from .paths import TRASH_FILE as _TRASH_FILE_PATH

songs_queue = []
id_queue = []
current_song = 0
songs_played = 0
queue_generation = 0

class _DownloadState:
    __slots__ = ("song_id", "ready", "failed", "geo", "cancelled", "active",
                 "error_code", "error_reason", "event")
    def __init__(self, song_id):
        self.song_id = song_id
        self.ready = False
        self.failed = False
        self.geo = False
        self.cancelled = False
        self.active = False
        self.error_code = None
        self.error_reason = None
        self.event = asyncio.Event()

pending_songs = []
_pending_lock = asyncio.Lock()
_known_downloads = {}
_song_locks = {}
_flush_hook = None
_download_hook = None
_geo_replacement_hook = None
_playlist_batches = {}
_next_playlist_batch_id = 0

MAX_CACHE = env_int("MAX_CACHE", 5, 1)
MAX_DISPLAY = env_int("MAX_DISPLAY", 10, 1, 25)
MAX_CONCURRENT_DOWNLOADS = env_int("MAX_CONCURRENT_DOWNLOADS", 1, 1)
_download_semaphore = asyncio.Semaphore(MAX_CONCURRENT_DOWNLOADS)

DOWNLOAD_RETRY_ATTEMPTS = env_int("DOWNLOAD_RETRY_ATTEMPTS", 4, 0, 20)
DOWNLOAD_RETRY_BASE_DELAY = env_float("DOWNLOAD_RETRY_BASE_DELAY", 30.0, 1.0)
DOWNLOAD_RETRY_MAX_DELAY = env_float("DOWNLOAD_RETRY_MAX_DELAY", 300.0, 1.0)
if DOWNLOAD_RETRY_MAX_DELAY < DOWNLOAD_RETRY_BASE_DELAY:
    DOWNLOAD_RETRY_MAX_DELAY = DOWNLOAD_RETRY_BASE_DELAY
DOWNLOAD_RETRY_COOLDOWN = env_float("DOWNLOAD_RETRY_COOLDOWN", 5.0, 0.0)
_download_cooldown_until = 0.0
_RETRYABLE_DOWNLOAD_CODES = {
    "RATE_LIMITED", "NETWORK_ERROR", "BOT_CHECK", "HTTP_403",
}

CLEAR_CACHE = env_bool("CLEAR_CACHE", False)

PLAYLIST_CACHE = str(_PLAYLIST_CACHE_PATH)
TRASH_FILE = str(_TRASH_FILE_PATH)
TRASH_RETENTION_HOURS = env_int("TRASH_RETENTION_HOURS", 72, 1)
_HOUR_FORMAT = "%Y-%m-%dT%H:00:00Z"
_trash_songs = {}
_trash_last_check = None

def _hour_stamp(moment=None):
    moment = moment or datetime.now(timezone.utc)
    return moment.strftime(_HOUR_FORMAT)


def _parse_hour(value):
    if not isinstance(value, str):
        return None
    try:
        return datetime.strptime(value, _HOUR_FORMAT).replace(tzinfo=timezone.utc)
    except ValueError:
        return None


def save_trash():
    data = {"last_check": _trash_last_check, "songs": _trash_songs}
    tmp = TRASH_FILE + ".tmp"
    try:
        with open(tmp, "w") as f:
            json.dump(data, f, indent=2)
        os.replace(tmp, TRASH_FILE)
    except Exception:
        try:
            os.remove(tmp)
        except OSError:
            pass


def load_trash():
    global _trash_songs, _trash_last_check
    _trash_songs = {}
    _trash_last_check = None
    if not os.path.exists(TRASH_FILE):
        return
    try:
        with open(TRASH_FILE, "r") as f:
            data = json.load(f)
    except Exception:
        return
    if not isinstance(data, dict):
        return
    songs = data.get("songs")
    if isinstance(songs, dict):
        for song_id, entry in songs.items():
            if not isinstance(song_id, str) or not isinstance(entry, dict):
                continue
            last_used = entry.get("last_used")
            _trash_songs[song_id] = {
                "song_id": song_id,
                "song_name": entry.get("song_name"),
                "song_artist": entry.get("song_artist"),
                "last_used": last_used if isinstance(last_used, str) else None,
            }
    last_check = _parse_hour(data.get("last_check"))
    if last_check is not None:
        _trash_last_check = _hour_stamp(last_check)


def _add_trash_entry(song):
    song_id = song.get("song_id")
    if not song_id or not os.path.exists(music.get_path(song_id)):
        return False
    _trash_songs[song_id] = {
        "song_id": song_id,
        "song_name": song.get("song_name"),
        "song_artist": song.get("song_artist"),
        "last_used": _hour_stamp(),
    }
    return True


def trash_song(song):
    if _add_trash_entry(song):
        save_trash()


def trash_songs(songs):
    changed = False
    for song in songs:
        if _add_trash_entry(song):
            changed = True
    if changed:
        save_trash()


def untrash_song(song_id):
    if song_id in _trash_songs:
        _trash_songs.pop(song_id, None)
        save_trash()


def maybe_purge_trash():
    """Delete songs that have been in the trash for the retention period.

    Cheap when called often: it returns immediately unless the current hour
    differs from the last check, which is persisted in the trash file.
    """
    global _trash_last_check
    now_hour = _hour_stamp()
    if _trash_last_check == now_hour:
        return
    changed = False
    for song_id in list(_trash_songs):
        if song_id in id_queue:
            _trash_songs.pop(song_id, None)
            changed = True
    cutoff = datetime.now(timezone.utc)
    purged = 0
    for song_id, entry in list(_trash_songs.items()):
        last_used = _parse_hour(entry.get("last_used"))
        if last_used is None:
            continue
        # Timestamps are hour-truncated, so the real removal could have been up
        # to an hour later; the extra hour keeps files for the full period.
        expires = last_used + timedelta(hours=TRASH_RETENTION_HOURS + 1)
        if expires <= cutoff:
            try:
                music.delete_song(song_id)
            except OSError:
                pass
            lyrics.delete_lyrics(song_id)
            _trash_songs.pop(song_id, None)
            changed = True
            purged += 1
    _trash_last_check = now_hour
    if changed or _trash_songs or os.path.exists(TRASH_FILE):
        save_trash()
    if purged:
        print(f"[trash] removed {purged} expired song(s)")


def save_cache():
    data = {
        "songs_queue": songs_queue,
        "id_queue": id_queue,
        "current_song": current_song,
        "songs_played": songs_played,
    }
    tmp = PLAYLIST_CACHE + ".tmp"
    try:
        with open(tmp, "w") as f:
            json.dump(data, f, indent=2)
        os.replace(tmp, PLAYLIST_CACHE)
    except Exception:
        try:
            os.remove(tmp)
        except OSError:
            pass

def load_cache():
    global songs_queue, id_queue, current_song, songs_played
    if not os.path.exists(PLAYLIST_CACHE):
        return
    try:
        with open(PLAYLIST_CACHE, "r") as f:
            data = json.load(f)
    except Exception:
        return
    loaded_songs = data.get("songs_queue", [])
    loaded_ids = data.get("id_queue", [])
    if not isinstance(loaded_songs, list):
        loaded_songs = []
    if not isinstance(loaded_ids, list):
        loaded_ids = []
    loaded_songs = [song for song in loaded_songs if isinstance(song, dict)]
    size = min(len(loaded_songs), len(loaded_ids))
    songs_queue = loaded_songs[:size]
    id_queue = loaded_ids[:size]
    try:
        songs_played = max(int(data.get("songs_played", 0)), 0)
    except (TypeError, ValueError):
        songs_played = 0
    try:
        current_song = int(data.get("current_song", 0))
    except (TypeError, ValueError):
        current_song = 0
    # current_song == len(songs_queue) is the valid "past the end" state.
    current_song = min(max(current_song, 0), len(songs_queue))

    cached_ids = set(id_queue)
    removed_trash = False
    for song_id in list(_trash_songs):
        if song_id in cached_ids:
            _trash_songs.pop(song_id, None)
            removed_trash = True
    if removed_trash:
        save_trash()
    durations = {song_id: song.get("song_duration")
                 for song, song_id in zip(songs_queue, id_queue) if song_id}
    music_cache = music.MUSIC_CACHE
    if os.path.isdir(music_cache):
        for filename in os.listdir(music_cache):
            if not filename.endswith(".mp3"):
                continue
            path = os.path.join(music_cache, filename)
            file_id = filename[:-4]
            if file_id not in cached_ids:
                if file_id in _trash_songs:
                    continue
                try:
                    os.remove(path)
                except OSError:
                    pass
            elif not music.is_valid_audio(path, durations.get(file_id)):
                print(f"[integrity] removing invalid cached audio: {path}")
                try:
                    os.remove(path)
                except OSError:
                    pass

load_trash()
load_cache()
maybe_purge_trash()

def _is_retryable_download_error(code, reason):
    if code in _RETRYABLE_DOWNLOAD_CODES:
        return True
    lowered = str(reason or "").lower()
    return any(hint in lowered for hint in (
        "http error 429", "too many requests", "rate limit", "rate-limit",
        "throttl", "timed out", "timeout", "connection reset",
        "temporarily unavailable", "sign in to confirm", "not a bot",
        "http error 5", "http error 403",
    ))


def _download_retry_delay(retry_number):
    delay = DOWNLOAD_RETRY_BASE_DELAY * (2 ** max(0, retry_number - 1))
    delay = min(delay, DOWNLOAD_RETRY_MAX_DELAY)
    return delay * (1.0 + random.uniform(0.0, 0.25))


def _set_download_cooldown(seconds):
    global _download_cooldown_until
    if seconds <= 0:
        return
    _download_cooldown_until = max(
        _download_cooldown_until, time.monotonic() + seconds
    )


async def _sleep_interruptible(state, seconds):
    deadline = time.monotonic() + seconds
    while not state.cancelled:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return
        await asyncio.sleep(min(remaining, 1.0))


async def _wait_for_download_cooldown(state):
    while not state.cancelled:
        remaining = _download_cooldown_until - time.monotonic()
        if remaining <= 0:
            return
        await asyncio.sleep(min(remaining, 1.0))


async def _resolve_replacement_option(option):
    url = option.get("url")
    if not url:
        return None, None, None
    try:
        song_info, song_id, page_url = await asyncio.to_thread(
            music.get_song_info, url
        )
    except Exception as exc:
        if music.is_geo_block(exc) or music.is_unavailable_error(exc):
            return None, None, None
        song_info = {k: v for k, v in option.items() if k != "url"}
        song_id = song_info.get("song_id")
        page_url = url
    if isinstance(song_info, dict) and "url" in song_info:
        song_info = {k: v for k, v in song_info.items() if k != "url"}
    return song_info, song_id, page_url


async def _wait_for_previous_entry(state, entry):
    """Keep a playlist batch in order until the previous entry is queued."""
    previous = entry.get("previous") if entry is not None else None
    while previous is not None and not state.cancelled:
        done_event = previous.get("done_event")
        if done_event is None or done_event.is_set():
            break
        try:
            await asyncio.wait_for(done_event.wait(), timeout=0.25)
        except asyncio.TimeoutError:
            continue


async def _start_download(state, url, expected_duration=None, entry=None):
    if state.cancelled:
        await _discard_cancelled(state)
        state.event.set()
        await _try_flush()
        _notify_download()
        return

    if entry is not None and entry.get("previous") is not None:
        await _wait_for_previous_entry(state, entry)
        if state.cancelled:
            await _discard_cancelled(state)
            state.event.set()
            await _try_flush()
            _notify_download()
            return

    # Re-check before taking a download slot: the file may have become
    # available since enqueue (another task, or a previously downloaded song).
    cached_ready = False
    path = music.get_path(state.song_id)
    if os.path.exists(path):
        try:
            cached_ready = await asyncio.to_thread(
                music.is_valid_audio, path, expected_duration
            )
        except Exception:
            cached_ready = False
    if cached_ready:
        if state.cancelled:
            await _discard_cancelled(state)
        else:
            state.ready = True
        state.event.set()
        await _try_flush()
        _notify_download()
        return

    retries_done = 0
    replace_attempts = 0
    async with _download_semaphore:
        state.active = True
        try:
            while not state.cancelled:
                await _wait_for_download_cooldown(state)
                if state.cancelled:
                    break
                ok = None
                failure = None
                song_lock = _song_locks.setdefault(state.song_id, asyncio.Lock())
                try:
                    # Retries and replacements happen in place while holding
                    # the download slot, so one song's outcome is resolved before
                    # the next download begins.
                    async with song_lock:
                        if not state.cancelled:
                            ok = await asyncio.to_thread(
                                music.download_song,
                                state.song_id,
                                url,
                                expected_duration,
                            )
                except music.GeoBlockedError as exc:
                    failure = (
                        "GEO_BLOCKED",
                        music.clean_error_message(exc)
                        or "The video is not available in this region.",
                        True,
                    )
                except music.DownloadFailedError as exc:
                    code = exc.code or "DOWNLOAD_FAILED"
                    failure = (
                        code,
                        exc.reason or "Download failed.",
                        code == "GEO_BLOCKED",
                    )
                except Exception as exc:
                    code, reason = music.classify_download_error(exc)
                    failure = (
                        code or "INTERNAL_ERROR",
                        music.clean_error_message(exc) or exc.__class__.__name__,
                        False,
                    )
                if state.cancelled:
                    break
                if failure is None and ok:
                    state.ready = True
                    state.failed = False
                    state.error_code = None
                    state.error_reason = None
                    break
                if failure is None:
                    failure = ("DOWNLOAD_FAILED", "Download failed.", False)
                code, reason, geo = failure
                retryable = not geo and _is_retryable_download_error(code, reason)
                if retryable and retries_done < DOWNLOAD_RETRY_ATTEMPTS:
                    retries_done += 1
                    delay = _download_retry_delay(retries_done)
                    _set_download_cooldown(min(DOWNLOAD_RETRY_COOLDOWN, delay))
                    print(
                        f"[download] {state.song_id} failed ({code}); retry "
                        f"{retries_done}/{DOWNLOAD_RETRY_ATTEMPTS} in {delay:.1f}s"
                    )
                    await _sleep_interruptible(state, delay)
                    continue
                if (entry is not None and entry.get("from_playlist")
                        and _geo_replacement_hook is not None
                        and replace_attempts < 3):
                    replace_attempts += 1
                    old_id = state.song_id
                    try:
                        option = await _geo_replacement_hook(
                            dict(entry.get("song") or {}), entry.get("batch_id")
                        )
                    except asyncio.CancelledError:
                        raise
                    except Exception as exc:
                        print(
                            f"[download] replacement prompt failed for "
                            f"{old_id}: {exc!r}"
                        )
                        option = None
                    if state.cancelled:
                        break
                    if option is not None:
                        new_info, new_id, new_url = await _resolve_replacement_option(option)
                        if state.cancelled:
                            break
                        if new_info is not None and new_id and new_url:
                            requester_id = entry["song"].get("requester_id")
                            new_info = dict(new_info)
                            if requester_id is not None and "requester_id" not in new_info:
                                new_info["requester_id"] = requester_id
                            if _known_downloads.get(old_id) is state:
                                _known_downloads.pop(old_id, None)
                            state.song_id = new_id
                            _known_downloads.setdefault(new_id, state)
                            entry["song"] = new_info
                            entry["song_id"] = new_id
                            url = new_url
                            expected_duration = new_info.get("song_duration")
                            retries_done = 0
                            print(f"[download] replaced {old_id} with {new_id}")
                            continue
                state.failed = True
                state.geo = geo
                state.error_code = code
                state.error_reason = reason
                break
        finally:
            state.active = False
    if state.cancelled:
        await _discard_cancelled(state)
    state.event.set()
    await _try_flush()
    _notify_download()


async def _discard_cancelled(state):
    """Clean up after a download that /removeall cancelled mid-flight."""
    async with _pending_lock:
        referenced = any(entry["state"] is state for entry in pending_songs)
        owns_mapping = _known_downloads.get(state.song_id) is state
        if owns_mapping and not referenced:
            _known_downloads.pop(state.song_id, None)
    if owns_mapping and not referenced and state.song_id not in id_queue \
            and state.song_id not in _trash_songs:
        try:
            music.delete_song(state.song_id)
        except OSError:
            pass

async def _enqueue(song_info, song_id, url, from_playlist=False, batch_id=None,
                   previous=None):
    if not song_id or not url:
        return None
    untrash_song(song_id)
    duration = song_info.get("song_duration")

    # Check for a usable cached file before enqueueing a download task, so an
    # already-downloaded song never waits behind the download concurrency cap.
    cached_ready = False
    path = music.get_path(song_id)
    if os.path.exists(path):
        try:
            cached_ready = await asyncio.to_thread(music.is_valid_audio, path, duration)
        except Exception:
            cached_ready = False

    async with _pending_lock:
        state = _known_downloads.get(song_id)
        if state is not None and state.cancelled:
            # This song was cancelled by /removeall; give the fresh request
            # its own download instead of waiting on the abandoned one.
            state = None
        spawn = state is None
        if spawn:
            state = _DownloadState(song_id)
            state.ready = cached_ready
            _known_downloads[song_id] = state
        entry = {
            "song": song_info,
            "song_id": song_id,
            "state": state,
            "from_playlist": from_playlist,
            "batch_id": batch_id,
            "previous": previous,
            "done_event": asyncio.Event(),
        }
        pending_songs.append(entry)
        if spawn and cached_ready:
            state.event.set()
    if spawn and not cached_ready:
        asyncio.create_task(_start_download(state, url, duration, entry=entry))
    await _try_flush()
    _notify_download()
    return entry

async def _try_flush():
    global songs_queue, id_queue
    announcements = []
    failures = []
    async with _pending_lock:
        if not pending_songs:
            return
        # Flush finished downloads immediately, but keep playlist batches
        # strictly in order: if an earlier entry is still downloading, retrying
        # or waiting for a replacement, later entries wait in pending_songs
        # until it is resolved and queued.
        flushed = []
        remaining = []
        blocked_batches = set()
        for entry in pending_songs:
            state = entry["state"]
            batch_id = entry.get("batch_id")
            resolved = state.ready or state.failed
            if batch_id is not None:
                if batch_id in blocked_batches:
                    remaining.append(entry)
                    continue
                if not resolved:
                    blocked_batches.add(batch_id)
                    remaining.append(entry)
                    continue
                flushed.append(entry)
            elif resolved:
                flushed.append(entry)
            else:
                remaining.append(entry)
        if not flushed:
            return
        pending_songs[:] = remaining
        for batch_id, batch in list(_playlist_batches.items()):
            if batch.get("stopped") and not any(
                entry.get("batch_id") == batch_id for entry in remaining
            ):
                _playlist_batches.pop(batch_id, None)
        still_pending_ids = {entry["song_id"] for entry in pending_songs}
        for entry in flushed:
            state = entry["state"]
            batch_id = entry.get("batch_id")
            batch = None
            if batch_id is not None:
                batch = _playlist_batches.get(batch_id)
                if batch is not None:
                    batch["done"] += 1
                    if state.failed:
                        batch["failed"] += 1
            if entry["song_id"] not in still_pending_ids:
                _known_downloads.pop(entry["song_id"], None)
            if state.failed:
                code = state.error_code or ("GEO_BLOCKED" if state.geo else "DOWNLOAD_FAILED")
                if batch is not None:
                    batch.setdefault("failures", []).append({
                        "song_id": entry["song_id"],
                        "song_name": entry["song"].get("song_name") or "Unknown title",
                        "code": code,
                        "geo": bool(state.geo),
                    })
                failures.append((
                    entry["song"],
                    state.geo,
                    entry.get("from_playlist", False),
                    code,
                    state.error_reason,
                    batch_id,
                ))
                done_event = entry.get("done_event")
                if done_event is not None:
                    done_event.set()
                continue
            info = entry["song"]
            number = songs_played + len(songs_queue) + 1
            if entry["song_id"] in _trash_songs:
                untrash_song(entry["song_id"])
            # Keep the cover URL in the queue so the local app can show art.
            display = dict(info)
            if batch is not None:
                batch["latest"] = {"song": display, "number": number}
            songs_queue.append(info)
            id_queue.append(entry["song_id"])
            announcements.append((
                display, number, bool(entry.get("from_playlist", False))
            ))
            done_event = entry.get("done_event")
            if done_event is not None:
                done_event.set()
    if announcements or failures:
        save_cache()
        _notify_flush(announcements, failures)

def set_flush_hook(func):
    global _flush_hook
    _flush_hook = func

def _notify_flush(announcements, failures):
    if _flush_hook is not None:
        asyncio.create_task(_flush_hook(announcements, failures, queue_generation))

def set_geo_replacement_hook(func):
    global _geo_replacement_hook
    _geo_replacement_hook = func


def set_download_hook(func):
    global _download_hook
    _download_hook = func

def _notify_download():
    if _download_hook is not None:
        asyncio.create_task(_download_hook())

async def download_progress():
    """Number of songs still downloading, or None when nothing is pending."""
    async with _pending_lock:
        if not pending_songs:
            return None
        return sum(
            1 for entry in pending_songs
            if not (entry["state"].ready or entry["state"].failed)
        )


def pending_count():
    return len(pending_songs)


async def playlist_batches():
    """Snapshot playlist download batches for progress display."""
    async with _pending_lock:
        result = []
        for batch_id, batch in list(_playlist_batches.items()):
            done = batch["done"]
            failed = batch["failed"]
            has_pending = False
            for entry in pending_songs:
                if entry.get("batch_id") != batch_id:
                    continue
                has_pending = True
            total = batch["total"]
            done = min(done, total)
            latest = batch.get("latest")
            latest_snapshot = None
            if isinstance(latest, dict):
                latest_snapshot = {
                    "song": dict(latest.get("song") or {}),
                    "number": latest.get("number"),
                }
            active = (
                has_pending
                if batch.get("stopped")
                else done < total
            )
            result.append({
                "id": batch_id,
                "title": batch.get("title") or "Playlist",
                "cover": batch.get("cover"),
                "total": total,
                "done": done,
                "failed": failed,
                "active": active,
                "latest": latest_snapshot,
                "failures": list(batch.get("failures") or []),
            })
        return result

async def _resolve_id_metadata(video_id, url):
    """Best-effort yt-dlp metadata lookup for a batch video ID."""
    song_info = None
    page_url = url
    song_id = video_id
    try:
        song_info, found_id, page_url = await asyncio.to_thread(
            music.get_song_info, url
        )
        song_id = found_id or video_id
    except Exception:
        # Even when formats are unavailable (e.g. Music Premium, private,
        # geo-blocked), ask yt-dlp for the metadata so the queue/prompt can
        # show the real title and artist instead of the raw video ID.
        song_info = await asyncio.to_thread(music.get_unplayable_info, url)
        if song_info is not None:
            song_id = song_info.get("song_id") or video_id
            page_url = song_info.get("url") or url
    if song_info is None:
        # Last yt-dlp attempt: flat search by video ID can still surface the
        # title/thumbnail from YouTube's search index.
        try:
            options = await asyncio.to_thread(music.search, video_id, 5)
        except Exception:
            options = []
        for option in options or []:
            if option.get("song_id") == video_id:
                song_info = {k: v for k, v in option.items() if k != "url"}
                break
    if song_info is None:
        song_info = {
            "song_id": video_id,
            "song_name": video_id,
            "song_artist": "Unknown artist",
            "song_duration": None,
            "song_cover": None,
        }
    if isinstance(song_info, dict) and "url" in song_info:
        song_info = {k: v for k, v in song_info.items() if k != "url"}
    return song_info, song_id, page_url


async def _add_id_playlist(ids, requester_id=None, title="Custom playlist"):
    """Build a pseudo-playlist download batch from bare YouTube video IDs."""
    global _next_playlist_batch_id
    title = str(title or "Custom playlist").strip() or "Custom playlist"
    _next_playlist_batch_id += 1
    batch_id = _next_playlist_batch_id
    batch = {
        "title": title,
        "cover": None,
        "total": len(ids),
        "done": 0,
        "failed": 0,
        "failures": [],
    }
    _playlist_batches[batch_id] = batch
    previous_entry = None
    for video_id in ids:
        if batch.get("stopped"):
            break
        url = f"https://www.youtube.com/watch?v={video_id}"
        song_info, song_id, page_url = await _resolve_id_metadata(video_id, url)
        if requester_id is not None and isinstance(song_info, dict):
            song_info = dict(song_info)
            song_info["requester_id"] = requester_id
        if not batch.get("cover") and isinstance(song_info, dict):
            cover = song_info.get("song_cover")
            if cover:
                batch["cover"] = cover
        previous_entry = await _enqueue(
            song_info, song_id, page_url,
            from_playlist=True, batch_id=batch_id,
            previous=previous_entry,
        )
    return {
        "playlist": True,
        "playlist_name": title,
        "count": len(ids),
        "playlist_cover": batch.get("cover"),
    }


async def add(query, requester_id=None):
    global songs_queue, id_queue, _next_playlist_batch_id
    try:
        ids = music.parse_video_id_list(query)
        if ids is not None and len(ids) == 1:
            query = f"https://www.youtube.com/watch?v={ids[0]}"
        elif ids is not None and len(ids) > 1:
            return await _add_id_playlist(ids, requester_id)
        if music.is_playlist_url(query):
            title, entries, cover = await asyncio.to_thread(music.get_playlist_info, query)
            batch_id = None
            if entries:
                _next_playlist_batch_id += 1
                batch_id = _next_playlist_batch_id
                _playlist_batches[batch_id] = {
                    "title": title or "Playlist",
                    "cover": cover,
                    "total": len(entries),
                    "done": 0,
                    "failed": 0,
                    "failures": [],
                }
            previous_entry = None
            for song_info, song_id, url in entries:
                batch = _playlist_batches.get(batch_id) if batch_id is not None else None
                if batch_id is not None and (batch is None or batch.get("stopped")):
                    break
                if requester_id is not None and isinstance(song_info, dict):
                    song_info = dict(song_info)
                    song_info["requester_id"] = requester_id
                previous_entry = await _enqueue(
                    song_info, song_id, url,
                    from_playlist=True, batch_id=batch_id,
                    previous=previous_entry,
                )
            return {"playlist": True, "playlist_name": title, "count": len(entries),
                    "playlist_cover": cover}

        if not ("youtube.com" in query or "youtu.be" in query):
            options = await asyncio.to_thread(music.search, query)
            if not options:
                return None
            return {"search": True, "query": query, "options": options}

        try:
            song_info, song_id, url = await asyncio.to_thread(music.get_song_info, query)
        except Exception as exc:
            # The video exists but can't be played (region, membership,
            # availability, etc.); recover its title/artist via yt-dlp so the
            # user can pick a replacement upload.
            song = await asyncio.to_thread(music.get_unplayable_info, query)
            if song is None:
                return None
            return await _region_alternatives(song, query, exc)
        if requester_id is not None and isinstance(song_info, dict):
            song_info = dict(song_info)
            song_info["requester_id"] = requester_id
        await _enqueue(song_info, song_id, url)
        return {**song_info, "playlist": False}
    except Exception:
        return None


def _alternative_queries(song):
    """Build clean title/artist search queries, preferring metadata fields."""
    queries = []
    seen = set()

    def add(terms):
        terms = re.sub(r"\s+", " ", str(terms or "")).strip()
        if not terms:
            return
        key = terms.casefold()
        if key in seen:
            return
        seen.add(key)
        queries.append(terms)

    for query in lyrics.extract_query_variants(song):
        track = str(query.track or "").strip()
        artist = str(query.artist or "").strip()
        if track and track == str(song.get("song_id") or "").strip() \
                and artist.casefold() in ("", "unknown artist"):
            continue
        add(" ".join(part for part in (track, artist) if part))
    if not queries:
        track = lyrics.clean_track_name(
            song.get("song_track") or song.get("song_name")
        )
        artist = lyrics.clean_artist_name(
            song.get("song_artist_meta") or song.get("song_artist")
        )
        add(" ".join(part for part in (track, artist) if part))
    return queries


def fallback_query(song):
    queries = _alternative_queries(song)
    return queries[0] if queries else ""


async def find_alternatives(song):
    """Search for other uploads of a song by cleaned title and artist."""
    queries = _alternative_queries(song)
    if not queries:
        return None
    failed_id = song.get("song_id")
    for query in queries[:4]:
        try:
            options = await asyncio.to_thread(music.search, query)
        except Exception:
            continue
        options = [o for o in options if o.get("song_id") != failed_id]
        if options:
            return {"query": query, "options": options}
    return None


async def _region_alternatives(song, url, exc):
    """Return search options for other uploads when a song cannot be played."""
    geo = music.is_geo_block(exc)
    if not geo and music.is_unavailable_error(exc):
        geo = bool(await asyncio.to_thread(
            music.is_region_blocked, url, song.get("song_id")
        ))
    alternatives = await find_alternatives(song)
    if alternatives is None:
        return None
    return {
        "search": True,
        "geo": geo,
        "replacement": True,
        **alternatives,
    }


async def add_selection(option, requester_id=None):
    """Queue the search result the user picked."""
    url = option.get("url")
    if not url:
        return None
    try:
        song_info, song_id, page_url = await asyncio.to_thread(music.get_song_info, url)
    except Exception as exc:
        result = await _region_alternatives(option, url, exc)
        if result is not None:
            return result
        if music.is_geo_block(exc) or music.is_unavailable_error(exc):
            # Blocked in this region; don't enqueue a download that can't work.
            return None
        # Fall back to the metadata we already have from the search results.
        song_info = {k: v for k, v in option.items() if k != "url"}
        song_id = song_info.get("song_id")
        page_url = url
    if requester_id is not None and isinstance(song_info, dict):
        song_info = dict(song_info)
        song_info["requester_id"] = requester_id
    try:
        await _enqueue(song_info, song_id, page_url)
    except Exception:
        return None
    return song_info


def get_song():
    if 0 <= current_song < len(songs_queue):
        return songs_queue[current_song]
    return None

def move_next():
    global current_song
    if not songs_queue:
        current_song = 0
        return None
    if current_song >= len(songs_queue) - 1:
        current_song = len(songs_queue)
        save_cache()
        return None
    current_song += 1
    check_cache()
    save_cache()
    if current_song >= len(songs_queue):
        return None
    return songs_queue[current_song]

def move_previous():
    global current_song
    if not songs_queue:
        current_song = 0
        return None
    if current_song <= 0:
        return None
    current_song = min(current_song, len(songs_queue)) - 1
    save_cache()
    return songs_queue[current_song]

def go_to_start():
    global current_song
    if not songs_queue:
        current_song = 0
        return None
    current_song = 0
    save_cache()
    return songs_queue[current_song]

def go_to_end():
    global current_song
    if not songs_queue:
        current_song = 0
        return None
    moving_forward = len(songs_queue) - 1 > current_song
    current_song = len(songs_queue) - 1
    if moving_forward:
        check_cache()
    save_cache()
    if current_song >= len(songs_queue):
        return None
    return songs_queue[current_song]

def go_to(index):
    global current_song
    if index < 0 or index >= len(songs_queue):
        return None
    moving_forward = index > current_song
    current_song = index
    if moving_forward:
        check_cache()
    save_cache()
    if current_song >= len(songs_queue):
        return None
    return songs_queue[current_song]


def check_cache():
    global current_song, songs_played
    if not CLEAR_CACHE:
        return
    while (current_song >= MAX_CACHE and current_song < len(songs_queue)
           and songs_queue and id_queue):
        song = songs_queue[0]
        current_song -= 1
        songs_queue.pop(0)
        song_id = id_queue.pop(0)
        songs_played += 1
        if song_id in id_queue:
            continue
        trash_song(song)

def get_queue(page=0):
    start = page * MAX_DISPLAY
    return songs_queue[start:start + MAX_DISPLAY]

def page_count():
    return max(1, math.ceil(len(songs_queue) / MAX_DISPLAY))

def remove_song(index):
    global current_song
    if index < 0 or index >= len(songs_queue) or index >= len(id_queue):
        return None
    song = songs_queue.pop(index)
    song_id = id_queue.pop(index)
    if index < current_song:
        current_song -= 1
    elif index == current_song and current_song >= len(songs_queue):
        # The removed song was the current one and nothing follows it.
        current_song = len(songs_queue)
    current_song = min(max(current_song, 0), len(songs_queue))
    if song_id not in id_queue:
        trash_song(song)
    save_cache()
    return song

def remove_songs(start, end):
    removed = []
    for i in range(end, start - 1, -1):
        song = remove_song(i)
        if song is not None:
            removed.append(song)
    return removed


_METADATA_FIELDS = (
    "song_name", "song_artist", "song_duration", "song_cover",
    "song_album", "song_track", "song_artist_meta",
)
_OPTIONAL_METADATA_FIELDS = ("song_album", "song_track", "song_artist_meta")


def _apply_metadata(song, fresh):
    """Copy refreshed metadata onto a queued song, keeping id/requester."""
    for field in _METADATA_FIELDS:
        if field in fresh and fresh[field] is not None:
            song[field] = fresh[field]
        elif field in _OPTIONAL_METADATA_FIELDS:
            song.pop(field, None)


async def resync_metadata():
    """Refresh metadata for all queued songs without re-downloading audio.

    Returns (unique_songs, updated_songs, failed_songs).
    """
    unique_ids = []
    seen = set()
    for song, song_id in zip(songs_queue, id_queue):
        sid = song.get("song_id") or song_id
        if sid and sid not in seen:
            seen.add(sid)
            unique_ids.append(sid)
    if not unique_ids:
        return 0, 0, 0

    semaphore = asyncio.Semaphore(3)

    async def fetch(sid):
        url = f"https://www.youtube.com/watch?v={sid}"
        async with semaphore:
            info = None
            try:
                info, _found_id, _page_url = await asyncio.to_thread(
                    music.get_song_info, url
                )
            except Exception as exc:
                try:
                    info = await asyncio.to_thread(music.get_unplayable_info, url)
                except Exception:
                    info = None
                if info is None:
                    print(f"[metadata] could not refresh {sid}: {exc!r}")
                    return sid, None
            if not isinstance(info, dict):
                return sid, None
            return sid, info

    results = await asyncio.gather(
        *(fetch(sid) for sid in unique_ids), return_exceptions=True
    )
    updates = {}
    for item in results:
        if isinstance(item, BaseException):
            print(f"[metadata] refresh task failed: {item!r}")
            continue
        sid, info = item
        if info:
            updates[sid] = info

    updated_ids = set()
    for song, song_id in zip(songs_queue, id_queue):
        sid = song.get("song_id") or song_id
        fresh = updates.get(sid)
        if fresh is None:
            continue
        _apply_metadata(song, fresh)
        updated_ids.add(sid)
    if updated_ids:
        save_cache()
    failed = sum(1 for sid in unique_ids if sid not in updated_ids)
    return len(unique_ids), len(updated_ids), failed


def move_song(index, target):
    """Move a queued song to a new position, keeping the current track stable.

    Both indices are zero-based positions in ``songs_queue``.
    """
    global current_song
    total = len(songs_queue)
    if total == 0 or index == target:
        return False
    if not (0 <= index < total) or not (0 <= target < total):
        return False
    if total != len(id_queue):
        return False
    song = songs_queue.pop(index)
    song_id = id_queue.pop(index)
    songs_queue.insert(target, song)
    id_queue.insert(target, song_id)
    if current_song == index:
        current_song = target
    elif index < current_song <= target:
        current_song -= 1
    elif target <= current_song < index:
        current_song += 1
    save_cache()
    return True

async def interject_downloads():
    """Stop pending downloads after any in-progress downloads finish.

    Waiting entries are cancelled immediately; entries currently holding a
    download slot are allowed to complete (and join the queue) before the
    remaining pending entries disappear. Works for single-song downloads and
    playlist batches alike.
    """
    stopped = 0
    finishing = 0
    stopped_batches = 0
    async with _pending_lock:
        remaining = []
        for entry in pending_songs:
            state = entry["state"]
            if state.ready or state.failed:
                remaining.append(entry)
            elif state.active:
                remaining.append(entry)
                finishing += 1
            else:
                state.cancelled = True
                if _known_downloads.get(state.song_id) is state:
                    _known_downloads.pop(state.song_id, None)
                stopped += 1
        pending_songs[:] = remaining
        active_batches = {
            entry.get("batch_id")
            for entry in remaining
            if entry.get("batch_id") is not None
        }
        for batch_id, batch in list(_playlist_batches.items()):
            if batch.get("stopped"):
                continue
            if batch_id in active_batches:
                batch["stopped"] = True
                stopped_batches += 1
            elif batch.get("done", 0) < batch.get("total", 0):
                # Metadata is still being resolved before the first download
                # starts; mark it stopped so the enqueue loop exits safely.
                batch["stopped"] = True
                stopped_batches += 1
                _playlist_batches.pop(batch_id, None)
    _notify_download()
    return {
        "stopped": stopped,
        "finishing": finishing,
        "stopped_batches": stopped_batches,
    }


def clear_pending():
    """Cancel songs that have not finished downloading yet."""
    ready_songs = {}
    for entry in pending_songs:
        state = entry["state"]
        if state.ready and entry["song_id"] not in id_queue:
            ready_songs[entry["song_id"]] = entry["song"]
    for song_id, state in list(_known_downloads.items()):
        if state.ready or state.failed:
            _known_downloads.pop(song_id, None)
        else:
            state.cancelled = True
    for entry in pending_songs:
        done_event = entry.get("done_event")
        if done_event is not None:
            done_event.set()
    pending_songs.clear()
    _playlist_batches.clear()
    if ready_songs:
        trash_songs(ready_songs.values())


def clear_queue():
    global songs_queue, id_queue, current_song, songs_played, queue_generation
    removed_songs = []
    seen = set()
    for song, song_id in zip(songs_queue, id_queue):
        if song_id and song_id not in seen:
            seen.add(song_id)
            removed_songs.append(song)
    # Clear pending while the queue is still populated so clear_pending can
    # tell which finished downloads are still referenced by queued songs.
    clear_pending()
    songs_queue.clear()
    id_queue.clear()
    current_song = 0
    songs_played = 0
    queue_generation += 1
    trash_songs(removed_songs)
    save_cache()


# ── Queue ID chain exchange ─────────────────────────────────────────────────
# The same comma-separated YouTube video IDs accepted by /play.

_ID_CHAIN_SPLIT_RE = re.compile(r"[\s,]+")


def export_queue_ids():
    """Return the current queue as a comma-separated YouTube ID chain."""
    ids = []
    for song, song_id in zip(songs_queue, id_queue):
        value = song_id or (song.get("song_id") if isinstance(song, dict) else None)
        value = str(value or "").strip()
        if value and music.parse_video_id_list(value):
            ids.append(value)
    return ",".join(ids)


def parse_id_chain(value):
    """Parse a comma/whitespace separated string or list of YouTube IDs/links."""
    if isinstance(value, (list, tuple)):
        parts = [str(part).strip() for part in value if str(part).strip()]
    elif isinstance(value, str):
        parts = [part for part in _ID_CHAIN_SPLIT_RE.split(value.strip()) if part]
    else:
        return []
    ids = []
    for part in parts:
        parsed = music.parse_video_id_list(part)
        if parsed:
            ids.extend(parsed)
            continue
        if "youtu" not in part:
            continue
        url = part if "://" in part else "https://" + part
        try:
            parsed_url = urlparse(url)
        except Exception:
            continue
        found = (parse_qs(parsed_url.query).get("v") or [None])[0]
        if not found and parsed_url.netloc.endswith("youtu.be"):
            found = parsed_url.path.lstrip("/").split("/")[0] or None
        if found and music.parse_video_id_list(found):
            ids.append(found)
    return ids


async def import_playlist_ids(ids, requester_id=None, title="Imported playlist",
                              append=False):
    """Queue a list of YouTube IDs, optionally replacing the current queue."""
    video_ids = [str(video_id).strip() for video_id in (ids or []) if str(video_id).strip()]
    if not video_ids:
        return None
    if not append:
        clear_queue()
    return await _add_id_playlist(
        video_ids, requester_id=requester_id, title=title,
    )



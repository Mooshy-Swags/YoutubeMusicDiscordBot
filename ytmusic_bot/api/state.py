"""Snapshot building for the local API and WebSocket state stream."""

from .. import player, prompts, song_management
from . import lyrics_service


def public_song(song):
    if not isinstance(song, dict):
        return {}
    return {
        "song_id": song.get("song_id"),
        "song_name": song.get("song_name") or "Unknown title",
        "song_artist": song.get("song_artist") or "Unknown artist",
        "song_duration": song.get("song_duration"),
        "song_cover": song.get("song_cover"),
        "song_album": song.get("song_album"),
        "requester_id": song.get("requester_id"),
    }


def _user_name(bot, user_id):
    if user_id is None:
        return None
    try:
        user = bot.get_user(int(user_id))
    except Exception:
        user = None
    if user is None:
        return None
    return getattr(user, "display_name", None) or getattr(user, "name", None)


def _voice_info(vc):
    if vc is None:
        return None
    channel = getattr(vc, "channel", None)
    guild = getattr(channel, "guild", None)
    if channel is None:
        return None
    info = {
        "id": getattr(channel, "id", None),
        "name": getattr(channel, "name", None),
        "guild_id": getattr(guild, "id", None),
        "guild_name": getattr(guild, "name", None),
    }
    connection = getattr(vc, "_connection", None)
    if connection is not None:
        info["dave_version"] = getattr(connection, "dave_protocol_version", 0)
        info["dave_ready"] = bool(getattr(connection, "can_encrypt", False))
        info["mode"] = getattr(connection, "mode", None)
    return info


def _download_batch(batch):
    latest = batch.get("latest")
    latest_snapshot = None
    if isinstance(latest, dict):
        latest_snapshot = {
            "song": public_song(latest.get("song") or {}),
            "number": latest.get("number"),
        }
    return {
        "id": batch.get("id"),
        "title": batch.get("title") or "Playlist",
        "cover": batch.get("cover"),
        "total": batch.get("total") or 0,
        "done": batch.get("done") or 0,
        "failed": batch.get("failed") or 0,
        "active": bool(batch.get("active")),
        "latest": latest_snapshot,
        "failures": [
            {
                "song_id": item.get("song_id"),
                "song_name": item.get("song_name") or "Unknown title",
                "code": item.get("code"),
                "geo": bool(item.get("geo")),
            }
            for item in (batch.get("failures") or [])
        ],
    }


async def build_state(bot):
    songs = list(song_management.songs_queue)
    played = song_management.songs_played
    current = song_management.current_song
    queue = []
    for index, song in enumerate(songs):
        entry = public_song(song)
        entry.update({
            "number": played + index + 1,
            "index": index,
            "current": index == current,
            "requester_name": _user_name(bot, song.get("requester_id")),
        })
        queue.append(entry)

    vc = player.find_voice_client(bot)
    connected = player.voice_client_connected(vc)
    playing = bool(connected and vc.is_playing())
    paused = bool(connected and vc.is_paused())
    active = playing or paused
    status = "playing" if playing else ("paused" if paused else "idle")

    song = song_management.get_song()
    duration = song.get("song_duration") if isinstance(song, dict) else None
    elapsed = player.elapsed() if (active and song is not None) else 0.0
    if duration:
        try:
            duration = float(duration)
        except (TypeError, ValueError):
            duration = None
    ratio = 0.0
    if duration and duration > 0 and song is not None:
        ratio = max(0.0, min(1.0, elapsed / duration))

    now_playing = None
    if song is not None:
        now_playing = public_song(song)
        now_playing.update({
            "number": played + current + 1,
            "requester_name": _user_name(bot, song.get("requester_id")),
        })

    pending = await song_management.download_progress()
    batches = [
        batch for batch in await song_management.playlist_batches()
        if batch.get("active")
    ]

    return {
        "status": status,
        "voice": _voice_info(vc) if connected else None,
        "current": {
            "song": now_playing,
            "elapsed": round(elapsed, 2),
            "duration": duration,
            "progress": round(ratio, 4),
        },
        "queue": {
            "items": queue,
            "current_index": current,
            "songs_played": played,
            "page_size": song_management.MAX_DISPLAY,
            "total": len(queue),
        },
        "loop_mode": player.loop_mode,
        "lyrics_enabled": False,
        "lyrics": {"enabled": False, "status": "off", "lines": []},
        "downloads": {
            "pending": pending if pending is not None else 0,
            "batches": [_download_batch(batch) for batch in batches],
        },
        "prompts": prompts.list_prompts(),
        "user": None,
    }


def principal_display(bot, principal):
    if not principal:
        return None
    user_id = principal.get("user_id")
    display = _user_name(bot, user_id)
    if display:
        return display
    if principal.get("kind") == "master":
        return "Master" if user_id is None else f"User {user_id}"
    if user_id is not None:
        return f"User {user_id}"
    return "Guest"


def state_for_user(state, bot, principal):
    """Attach the caller's identity to a state snapshot."""
    if not principal:
        return state
    state = dict(state)
    state["user"] = {
        "id": principal.get("user_id"),
        "display_name": principal_display(bot, principal),
        "kind": principal.get("kind"),
    }
    return state


def state_for_client(state, bot, principal, client_id, lyrics_payload=None):
    """Personalize user identity and per-session lyrics state."""
    state = dict(state_for_user(state, bot, principal))
    if lyrics_payload is None:
        enabled = lyrics_service.is_enabled(client_id)
        state["lyrics_enabled"] = enabled
        state["lyrics"] = lyrics_service.snapshot(
            song_management.get_song(), enabled
        )
    else:
        state["lyrics_enabled"] = bool(lyrics_payload.get("enabled"))
        state["lyrics"] = lyrics_payload
    return state

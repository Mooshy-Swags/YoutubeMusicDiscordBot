import asyncio
import json
import os
import time
import discord

from . import lyrics as lyrics_lib
from . import music, prompts, song_management
from .config import env_float, env_int, env_str
from .controls import ControlView, QueueView, SearchView
from .paths import PLAYER_STATE as _PLAYER_STATE_PATH

channel = None
_bot = None
last_user_id = None
seek_previous = False
seek_next = False
seek_start = False
seek_end = False
seek_target = None
seek_position = None
seek_paused = False
_force_repost = False
panel_message = None
queue_message = None
download_message = None
download_text = None
playlist_download_messages = {}
queue_page = 0
refresh_lock = asyncio.Lock()
download_lock = asyncio.Lock()
_channel_edit_lock = asyncio.Lock()
_last_channel_edit = 0.0

PLAYER_STATE = str(_PLAYER_STATE_PATH)
_saved_channel_id = None
_saved_voice_channel_id = None
_saved_panel_message_id = None
_saved_queue_message_id = None

ANNOUNCE_DEBOUNCE = env_float("ANNOUNCE_DEBOUNCE", 0.75, 0.05)
PROGRESS_UPDATE_INTERVAL = env_float("PROGRESS_UPDATE_INTERVAL", 2.5, 0.25)
# Discord edits are rate limited per channel; keep a floor between every bot
# message edit so panel/lyrics ticks coalesce instead of repeatedly hitting 429.
CHANNEL_EDIT_INTERVAL = env_float("CHANNEL_EDIT_INTERVAL", 6.0, 0.0)
SEEK_STEP = env_int("SEEK_STEP", 15, 1)
TRANSITION_WATCHDOG = env_float("TRANSITION_WATCHDOG", 5.0, 0.5)
PLAYLIST_GEO_TIMEOUT = env_int("PLAYLIST_GEO_TIMEOUT", 15, 5)
SINGLE_GEO_TIMEOUT = env_int("SINGLE_GEO_TIMEOUT", 30, 5)
_announce_buffer = []
_announce_task = None

LOOP_NONE = 0
LOOP_PLAYLIST = 1
LOOP_SINGLE = 2
loop_mode = LOOP_NONE

lyrics_enabled = False
translation_enabled = False
_lyrics_song_id = None
_lyrics_result = None
_lyrics_loading = False
_lyrics_task = None
_translation_task = None
_last_panel_signature = None
_last_queue_signature = None
_prefetch_tasks = set()
_prefetch_song_ids = set()
_lyrics_prefetch_semaphore = asyncio.Semaphore(2)


def save_state():
    data = {
        "channel_id": _saved_channel_id,
        "voice_channel_id": _saved_voice_channel_id,
        "panel_message_id": _saved_panel_message_id,
        "queue_message_id": _saved_queue_message_id,
        "queue_page": queue_page,
        "loop_mode": loop_mode,
        "lyrics_enabled": lyrics_enabled,
        "translation_enabled": translation_enabled,
    }
    tmp = PLAYER_STATE + ".tmp"
    try:
        with open(tmp, "w") as f:
            json.dump(data, f, indent=2)
        os.replace(tmp, PLAYER_STATE)
    except Exception:
        try:
            os.remove(tmp)
        except OSError:
            pass


def load_state():
    global _saved_channel_id, _saved_panel_message_id, _saved_queue_message_id
    global _saved_voice_channel_id
    global queue_page, loop_mode, lyrics_enabled, translation_enabled
    try:
        with open(PLAYER_STATE, "r") as f:
            data = json.load(f)
    except Exception:
        return
    if not isinstance(data, dict):
        return
    channel_id = data.get("channel_id")
    if isinstance(channel_id, int):
        _saved_channel_id = channel_id
    voice_channel_id = data.get("voice_channel_id")
    if isinstance(voice_channel_id, int):
        _saved_voice_channel_id = voice_channel_id
    panel_id = data.get("panel_message_id")
    if isinstance(panel_id, int):
        _saved_panel_message_id = panel_id
    queue_id = data.get("queue_message_id")
    if isinstance(queue_id, int):
        _saved_queue_message_id = queue_id
    page = data.get("queue_page")
    if isinstance(page, int) and page >= 0:
        queue_page = page
    mode = data.get("loop_mode")
    if mode in (LOOP_NONE, LOOP_PLAYLIST, LOOP_SINGLE):
        loop_mode = mode
    enabled = data.get("lyrics_enabled")
    if isinstance(enabled, bool):
        lyrics_enabled = enabled
    translate = data.get("translation_enabled")
    if isinstance(translate, bool):
        translation_enabled = translate


def set_bot(bot):
    """Remember the Discord client so API actions can find its voice clients."""
    global _bot
    _bot = bot


def find_voice_client(bot=None):
    """Return the first connected voice client, with or without a text panel."""
    bot = bot or _bot
    guild = getattr(channel, "guild", None)
    if guild is not None:
        vc = getattr(guild, "voice_client", None)
        if vc is not None:
            return vc
    if bot is not None:
        for candidate in getattr(bot, "guilds", []):
            vc = getattr(candidate, "voice_client", None)
            if vc is not None:
                return vc
    return None


def set_channel(new_channel):
    global channel, _saved_channel_id
    channel = new_channel
    channel_id = getattr(new_channel, "id", None)
    if isinstance(channel_id, int):
        _saved_channel_id = channel_id
    save_state()


def set_voice_channel(new_voice_channel):
    global _saved_voice_channel_id
    channel_id = getattr(new_voice_channel, "id", None)
    if not isinstance(channel_id, int):
        return
    if channel_id == _saved_voice_channel_id:
        return
    _saved_voice_channel_id = channel_id
    save_state()


def voice_client_connected(vc):
    if vc is None:
        return False
    is_connected = getattr(vc, "is_connected", None)
    if callable(is_connected):
        try:
            return bool(is_connected())
        except Exception:
            return False
    return True


async def ensure_user_voice(interaction):
    """Return a connected voice client, joining the user's channel if needed."""
    guild = getattr(interaction, "guild", None)
    vc = getattr(guild, "voice_client", None) if guild is not None else None
    if voice_client_connected(vc):
        set_voice_channel(getattr(vc, "channel", None))
        return vc
    user_voice = getattr(
        getattr(interaction.user, "voice", None), "channel", None
    )
    if user_voice is None:
        return None
    if vc is not None:
        disconnect = getattr(vc, "disconnect", None)
        if callable(disconnect):
            try:
                await disconnect(force=True)
            except Exception:
                pass
    vc = await user_voice.connect()
    set_voice_channel(user_voice)
    return vc


def set_queue_page(page):
    global queue_page
    queue_page = page
    save_state()


def _remember_panel_ids():
    global _saved_panel_message_id, _saved_queue_message_id
    _saved_panel_message_id = getattr(panel_message, "id", None)
    _saved_queue_message_id = getattr(queue_message, "id", None)
    save_state()


def toggle_loop():
    global loop_mode
    loop_mode = (loop_mode + 1) % 3
    save_state()
    return loop_mode


def _embed_signature(embed):
    if embed is None:
        return None
    to_dict = getattr(embed, "to_dict", None)
    if callable(to_dict):
        try:
            return json.dumps(to_dict(), sort_keys=True, default=str)
        except Exception:
            pass
    fields = getattr(embed, "fields", None) or []
    parts = [
        getattr(embed, "title", None),
        getattr(embed, "description", None),
        tuple(
            (getattr(f, "name", None), getattr(f, "value", None),
             getattr(f, "inline", None))
            for f in fields
        ),
    ]
    footer = getattr(embed, "footer", None)
    parts.append(getattr(footer, "text", None))
    return repr(parts)


def _cancel_lyrics_task():
    global _lyrics_task
    if _lyrics_task is not None and not _lyrics_task.done():
        _lyrics_task.cancel()
    _lyrics_task = None


def _cancel_translation_task():
    global _translation_task
    if _translation_task is not None and not _translation_task.done():
        _translation_task.cancel()
    _translation_task = None


def _clear_lyrics():
    global _lyrics_song_id, _lyrics_result, _lyrics_loading
    _cancel_lyrics_task()
    _cancel_translation_task()
    _lyrics_song_id = None
    _lyrics_result = None
    _lyrics_loading = False


async def _fetch_translations(result, song, song_id):
    try:
        changed = await asyncio.to_thread(
            lyrics_lib.ensure_translations, result, song
        )
    except asyncio.CancelledError:
        raise
    except Exception as e:
        print(f"[player] translation error: {e!r}")
        return
    if _lyrics_song_id != song_id or _lyrics_result is not result:
        return
    lyrics_lib.save_lyrics(song_id, result)
    if changed:
        try:
            await refresh_panel()
        except Exception as e:
            print(f"[player] translation refresh error: {e!r}")


async def _fetch_lyrics_for(song, song_id):
    global _lyrics_result, _lyrics_loading
    try:
        result = await lyrics_lib.fetch_lyrics_async(song)
    except asyncio.CancelledError:
        raise
    except Exception as e:
        print(f"[player] lyrics fetch error: {e!r}")
        result = lyrics_lib.unavailable_result()
    if _lyrics_song_id != song_id or not lyrics_enabled:
        return
    _lyrics_result = result
    _lyrics_loading = False
    try:
        await refresh_panel()
    except Exception as e:
        print(f"[player] lyrics refresh error: {e!r}")


def prepare_lyrics(song):
    global _lyrics_song_id, _lyrics_result, _lyrics_loading, _lyrics_task
    global _translation_task
    _cancel_lyrics_task()
    _cancel_translation_task()
    song_id = song.get("song_id") if isinstance(song, dict) else None
    _lyrics_song_id = song_id
    _lyrics_result = None
    _lyrics_loading = False
    if not lyrics_enabled or not song_id:
        return
    cached = lyrics_lib.load_lyrics_for_song(song)
    if cached is not None:
        _lyrics_result = cached
        if lyrics_lib.needs_translation(cached, song):
            _translation_task = asyncio.create_task(
                _fetch_translations(cached, song, song_id)
            )
        return
    _lyrics_loading = True
    _lyrics_task = asyncio.create_task(_fetch_lyrics_for(song, song_id))


async def toggle_lyrics():
    global lyrics_enabled
    lyrics_enabled = not lyrics_enabled
    save_state()
    song = song_management.get_song()
    if lyrics_enabled and song is not None and _voice_is_active():
        prepare_lyrics(song)
    else:
        _clear_lyrics()
    return lyrics_enabled


def toggle_translation():
    global translation_enabled
    translation_enabled = not translation_enabled
    save_state()
    return translation_enabled


async def apply_refreshed_lyrics(song_id, result):
    """Update the displayed lyrics after a forced refresh of the current song."""
    global _lyrics_song_id, _lyrics_result, _lyrics_loading
    if not lyrics_enabled or not song_id or result is None:
        return
    song = song_management.get_song()
    if song is None or song.get("song_id") != song_id:
        return
    if getattr(result, "error", False) and _lyrics_result is not None:
        return
    _cancel_lyrics_task()
    _lyrics_song_id = song_id
    _lyrics_loading = False
    _lyrics_result = result
    try:
        await refresh_panel()
    except Exception as e:
        print(f"[player] lyrics panel refresh error: {e!r}")


def _schedule_lyrics_prefetch(songs):
    if not lyrics_enabled:
        return
    for song in songs:
        if not isinstance(song, dict):
            continue
        song_id = song.get("song_id")
        if not song_id:
            continue
        if song_id == _lyrics_song_id and _lyrics_result is not None:
            continue
        if song_id in _prefetch_song_ids:
            continue
        if lyrics_lib.has_valid_local_lyrics(song):
            continue
        _prefetch_song_ids.add(song_id)
        task = asyncio.create_task(_prefetch_lyrics_song(song, song_id))
        _prefetch_tasks.add(task)
        task.add_done_callback(_prefetch_tasks.discard)


async def _prefetch_lyrics_song(song, song_id):
    try:
        async with _lyrics_prefetch_semaphore:
            await lyrics_lib.fetch_lyrics_async(song)
    except asyncio.CancelledError:
        raise
    except Exception:
        pass
    finally:
        _prefetch_song_ids.discard(song_id)


def request_repost():
    global _force_repost
    _force_repost = True


PANEL_REPOST_DELAY = env_float("PANEL_REPOST_DELAY", 2.5, 0.1)
_panel_repost_pending = False
_panel_repost_task = None
_panel_reposting = False


def schedule_panel_repost():
    """Move the control/queue panel to the bottom after activity settles."""
    global _panel_repost_pending, _panel_repost_task
    if channel is None:
        return
    _panel_repost_pending = True
    if _panel_repost_task is None:
        _panel_repost_task = asyncio.create_task(_panel_repost_loop())


async def _panel_repost_loop():
    global _panel_repost_pending, _panel_repost_task
    try:
        while True:
            await asyncio.sleep(PANEL_REPOST_DELAY)
            if song_management.pending_count() > 0:
                # Don't move the panel while downloads are in flight; just
                # keep the request pending and poll cheaply.
                _panel_repost_pending = True
                continue
            _panel_repost_pending = False
            try:
                await refresh_panel(force=True)
            except Exception as e:
                print(f"[player] panel repost failed: {e!r}")
            if not _panel_repost_pending:
                break
    finally:
        _panel_repost_task = None

play_started = None
paused_total = 0.0
paused_at = None
progress_task = None
_starting_playback = False
_advancing = False
_stop_pending = False
_stop_generation = None
_stop_token = 0
_direct_transition = False
_playback_generation = 0

UNIT = env_str("PROGRESS_BAR_FILLED", "▰")
EMPTY = env_str("PROGRESS_BAR_EMPTY", "▱")

def _start_timer(offset=0.0):
    global play_started, paused_total, paused_at
    play_started = time.monotonic() - max(0.0, offset)
    paused_total = 0.0
    paused_at = None

def mark_pause():
    global paused_at
    if play_started is not None and paused_at is None:
        paused_at = time.monotonic()

def mark_resume():
    global paused_total, paused_at
    if play_started is not None and paused_at is not None:
        paused_total += time.monotonic() - paused_at
        paused_at = None

def _elapsed():
    if play_started is None:
        return 0.0
    base = paused_at if paused_at is not None else time.monotonic()
    return max(base - play_started - paused_total, 0.0)

def build_progress_line():
    song = song_management.get_song()
    if song is None:
        return None
    duration = song.get("song_duration")
    if not duration:
        return None
    elapsed = _elapsed()
    ratio = min(elapsed / duration, 1.0)
    filled = round(ratio * 10)
    bar = UNIT * filled + EMPTY * (10 - filled)
    elapsed_str = format_time(elapsed)
    total_str = format_time(duration)
    return f"{bar} {int(ratio * 100)}%  {elapsed_str} / {total_str}"

def format_time(seconds):
    seconds = int(seconds)
    hours, remainder = divmod(seconds, 3600)
    minutes, secs = divmod(remainder, 60)
    if hours:
        return f"{hours}:{minutes:02d}:{secs:02d}"
    return f"{minutes}:{secs:02d}"


def elapsed():
    """Public accessor for the current playback position in seconds."""
    return _elapsed()


def _voice_is_active():
    guild = getattr(channel, "guild", None)
    vc = getattr(guild, "voice_client", None)
    return vc is not None and (vc.is_playing() or vc.is_paused())


def _youtube_url(song):
    song_id = song.get("song_id") if isinstance(song, dict) else None
    if not song_id:
        return None
    return f"https://www.youtube.com/watch?v={song_id}"


def build_panel_embed():
    song = song_management.get_song()
    if song is None:
        if song_management.songs_queue:
            embed = discord.Embed(
                title="Nothing currently playing",
                description="The queue is stopped.",
                color=discord.Color.blurple(),
            )
            return embed
        return None
    name = song.get("song_name") or "Unknown title"
    artist = song.get("song_artist") or "Unknown artist"
    cover = song.get("song_cover")
    youtube = _youtube_url(song)
    link_line = f"\n[Open on YouTube]({youtube})" if youtube else ""
    if not _voice_is_active():
        embed = discord.Embed(
            title="Nothing currently playing",
            description=f"Next: **{name}** — {artist}{link_line}",
            color=discord.Color.blurple(),
        )
        if cover:
            embed.set_thumbnail(url=cover)
        return embed
    embed = discord.Embed(
        title="Currently playing",
        description=f"**{name}** — {artist}{link_line}",
        color=discord.Color.green(),
    )
    if cover:
        embed.set_thumbnail(url=cover)
    progress = build_progress_line()
    if progress:
        embed.add_field(name="Progress", value=progress, inline=False)
    if lyrics_enabled:
        if _lyrics_loading or _lyrics_song_id != song.get("song_id"):
            lyrics_text = lyrics_lib.LOADING_TEXT
        elif _lyrics_result is not None:
            lyrics_text = lyrics_lib.render_field(
                _lyrics_result,
                _elapsed(),
                song.get("song_duration"),
                show_translation=translation_enabled,
            )
        else:
            lyrics_text = lyrics_lib.UNAVAILABLE_TEXT
        embed.add_field(name="Lyrics", value=lyrics_text, inline=False)
    return embed

def _panel_update_delay(progress_interval):
    """When the lyrics board is open, its updater drives progress too."""
    if lyrics_enabled:
        return lyrics_lib.LYRICS_UPDATE_INTERVAL
    return progress_interval


async def _edit_channel_message(message, **kwargs):
    """Edit one of the bot's channel messages with a shared channel cooldown."""
    global _last_channel_edit
    if message is None:
        return
    async with _channel_edit_lock:
        delay = _last_channel_edit + CHANNEL_EDIT_INTERVAL - time.monotonic()
        if delay > 0:
            await asyncio.sleep(delay)
        try:
            await message.edit(**kwargs)
        finally:
            _last_channel_edit = time.monotonic()


async def update_progress(vc, interval=PROGRESS_UPDATE_INTERVAL):
    global _last_panel_signature
    while channel is not None:
        if panel_message is None and not _panel_reposting:
            if song_management.get_song() is None:
                break
            # The panel refresh may still be in flight; wait for it.
            await asyncio.sleep(min(_panel_update_delay(interval), 0.25))
            continue
        async with refresh_lock:
            message = panel_message
            if message is not None:
                embed = build_panel_embed()
                if embed is not None:
                    signature = _embed_signature(embed)
                    if signature != _last_panel_signature:
                        try:
                            await _edit_channel_message(
                                message, content=None, embed=embed
                            )
                            _last_panel_signature = signature
                        except (discord.NotFound, discord.HTTPException):
                            # The panel may have just been reposted at the bottom.
                            if panel_message is message:
                                break
        await asyncio.sleep(_panel_update_delay(interval))

def build_queue_embed(page):
    pages = song_management.page_count()
    page = max(0, min(page, pages - 1))
    queue_list = song_management.get_queue(page)
    start = page * song_management.MAX_DISPLAY
    current = song_management.current_song
    played = song_management.songs_played
    lines = []
    for i, song in enumerate(queue_list):
        index = start + i
        marker = "▶ " if index == current else "  "
        name = str(song.get("song_name") or "Unknown title")[:60]
        artist = str(song.get("song_artist") or "Unknown artist")[:40]
        lines.append(f"{marker}`{played + index + 1}.` **{name}** — {artist}")
    embed = discord.Embed(
        title="Queue",
        description="\n".join(lines) or "The queue is empty.",
        color=discord.Color.blurple(),
    )
    embed.set_footer(text=f"Page {page + 1} of {pages}")
    return embed

async def _delete_message(message):
    if message is not None:
        try:
            await message.delete()
        except (discord.NotFound, discord.HTTPException):
            pass

async def _render_download():
    global download_message, download_text
    async with download_lock:
        if channel is None:
            download_message = None
            download_text = None
            return
        batches = await song_management.playlist_batches()
        batch_ids = set()
        active_ids = set()
        for batch in batches:
            batch_id = batch.get("id")
            if batch_id is None:
                continue
            batch_ids.add(batch_id)
            if batch.get("active", int(batch.get("done") or 0) < int(batch.get("total") or 0)):
                active_ids.add(batch_id)
            embed = build_playlist_download_embed(batch)
            signature = _embed_signature(embed)
            current = playlist_download_messages.get(batch_id)
            if current is None:
                try:
                    message = await channel.send(embed=embed)
                except Exception as e:
                    print(f"[player] playlist progress send failed: {e!r}")
                    continue
                playlist_download_messages[batch_id] = {
                    "message": message,
                    "signature": signature,
                }
                schedule_panel_repost()
                continue
            if signature == current["signature"]:
                continue
            try:
                await _edit_channel_message(current["message"], embed=embed)
                current["signature"] = signature
            except (discord.NotFound, discord.HTTPException):
                try:
                    message = await channel.send(embed=embed)
                except Exception as e:
                    print(f"[player] playlist progress resend failed: {e!r}")
                    continue
                playlist_download_messages[batch_id] = {
                    "message": message,
                    "signature": signature,
                }
        for batch_id in list(playlist_download_messages):
            if batch_id in batch_ids:
                continue
            await _delete_message(playlist_download_messages[batch_id]["message"])
            del playlist_download_messages[batch_id]
            schedule_panel_repost()
        if active_ids:
            if download_message is not None:
                await _delete_message(download_message)
                download_message = None
                download_text = None
                schedule_panel_repost()
            return
        remaining = await song_management.download_progress()
        if remaining is None:
            had_progress = download_message is not None
            if download_message is not None:
                await _delete_message(download_message)
                download_message = None
            download_text = None
            if had_progress:
                schedule_panel_repost()
            return
        text = f"**Downloading queue:** {remaining} song(s) still downloading"
        if text == download_text and download_message is not None:
            return
        embed = discord.Embed(description=text, color=discord.Color.blurple())
        if download_message is None:
            download_message = await channel.send(embed=embed)
            schedule_panel_repost()
        else:
            try:
                await _edit_channel_message(download_message, embed=embed)
            except (discord.NotFound, discord.HTTPException):
                download_message = None
                download_message = await channel.send(embed=embed)
        download_text = text

async def on_download_progress():
    try:
        await _render_download()
    except Exception as e:
        print(f"[player] download progress error: {e!r}")

async def start_playback(vc: discord.VoiceClient, offset=0.0, paused=False, *,
                         internal=False):
    global _starting_playback
    if _starting_playback:
        return False
    if not internal and is_transitioning():
        return False
    song = song_management.get_song()
    if song is None:
        return False
    set_voice_channel(getattr(vc, "channel", None))
    _starting_playback = True
    try:
        await _play(vc, song, offset=offset, paused=paused)
    finally:
        _starting_playback = False
    return True

async def refresh_panel(force=False, in_place=False):
    global panel_message, queue_message, queue_page, _force_repost, _panel_reposting
    global _last_panel_signature, _last_queue_signature
    async with refresh_lock:
        if in_place:
            # API/app actions edit the existing panel and queue messages
            # instead of deleting and reposting them.
            force_repost = False
        else:
            force_repost = force or _force_repost
            _force_repost = False

        if channel is None:
            return

        if force_repost and song_management.pending_count() > 0:
            # Commands/restores during a download batch must not teleport the
            # panel; update it in place and move it once downloads finish.
            force_repost = False
            schedule_panel_repost()

        panel_embed = build_panel_embed()
        if panel_embed is None:
            _last_panel_signature = None
            _last_queue_signature = None
            await _delete_message(panel_message)
            await _delete_message(queue_message)
            panel_message = queue_message = None
            _remember_panel_ids()
            return
        _last_panel_signature = _embed_signature(panel_embed)

        pages = song_management.page_count()
        queue_page = max(0, min(queue_page, pages - 1))
        embed = build_queue_embed(queue_page)
        has_current = 0 <= song_management.current_song < len(song_management.songs_queue)
        current_page = (
            song_management.current_song // song_management.MAX_DISPLAY
            if _voice_is_active() and has_current else -1
        )
        queue_signature = (
            _embed_signature(embed), queue_page, pages, current_page
        )
        panel_view = ControlView()
        queue_view = QueueView(queue_page)

        async def post_panels():
            global panel_message, queue_message, _last_queue_signature
            panel_message = None
            queue_message = None
            try:
                panel_message = await channel.send(embed=panel_embed, view=panel_view)
                queue_message = await channel.send(embed=embed, view=queue_view)
                _last_queue_signature = queue_signature
            except Exception as e:
                print(f"[player] panel send failed: {e!r}")
            _remember_panel_ids()

        if force_repost:
            _panel_reposting = True
            try:
                await _delete_message(panel_message)
                await _delete_message(queue_message)
                panel_message = queue_message = None
                await post_panels()
            finally:
                _panel_reposting = False
            return

        if panel_message is not None:
            try:
                await _edit_channel_message(
                    panel_message,
                    content=None,
                    embed=panel_embed,
                    view=panel_view,
                )
            except (discord.NotFound, discord.HTTPException):
                panel_message = None
        if queue_message is not None and queue_signature != _last_queue_signature:
            try:
                await _edit_channel_message(
                    queue_message, embed=embed, view=queue_view
                )
                _last_queue_signature = queue_signature
            except (discord.NotFound, discord.HTTPException):
                queue_message = None

        if panel_message is not None and queue_message is not None:
            _remember_panel_ids()
            return

        _panel_reposting = True
        try:
            await _delete_message(panel_message)
            await _delete_message(queue_message)
            panel_message = queue_message = None
            await post_panels()
        finally:
            _panel_reposting = False


def _resolve_saved_channel(bot):
    channel_id = _saved_channel_id
    if channel_id is None:
        return None
    try:
        found = bot.get_channel(channel_id)
    except Exception:
        found = None
    if found is not None:
        return found
    for guild in getattr(bot, "guilds", []):
        try:
            thread = guild.get_thread(channel_id)
        except Exception:
            thread = None
        if thread is not None:
            return thread
    return None


async def _fetch_saved_message(channel, message_id):
    try:
        return await channel.fetch_message(message_id)
    except Exception:
        return None


async def restore(bot):
    """Reattach the saved queue panel after a reconnect or restart."""
    global channel, panel_message, queue_message
    if channel is None:
        channel = _resolve_saved_channel(bot)
    if channel is None:
        return
    try:
        if panel_message is None and _saved_panel_message_id is not None:
            panel_message = await _fetch_saved_message(channel, _saved_panel_message_id)
        if queue_message is None and _saved_queue_message_id is not None:
            queue_message = await _fetch_saved_message(channel, _saved_queue_message_id)
        await refresh_panel(force=True)
        _remember_panel_ids()
    except Exception as e:
        print(f"[player] could not restore queue panel: {e!r}")


def _resolve_saved_voice_channel(bot):
    channel_id = _saved_voice_channel_id
    if channel_id is None:
        return None
    for guild in getattr(bot, "guilds", []):
        try:
            found = guild.get_channel(channel_id)
        except Exception:
            found = None
        if found is not None:
            return found
    try:
        return bot.get_channel(channel_id)
    except Exception:
        return None


async def reconnect_voice(bot):
    """Rejoin the saved voice channel after a restart or gateway resume."""
    target = _resolve_saved_voice_channel(bot)
    if target is None or not callable(getattr(target, "connect", None)):
        return
    guild = getattr(target, "guild", None)
    vc = getattr(guild, "voice_client", None) if guild is not None else None
    if voice_client_connected(vc):
        if getattr(getattr(vc, "channel", None), "id", None) != getattr(target, "id", None):
            move_to = getattr(vc, "move_to", None)
            if callable(move_to):
                try:
                    await move_to(target)
                except Exception as e:
                    print(f"[player] could not move to saved voice channel: {e!r}")
                    return
        set_voice_channel(target)
        return
    if vc is not None:
        disconnect = getattr(vc, "disconnect", None)
        if callable(disconnect):
            try:
                await disconnect(force=True)
            except Exception:
                pass
    try:
        await target.connect()
        set_voice_channel(target)
    except Exception as e:
        print(f"[player] could not rejoin voice channel: {e!r}")


async def _play(vc, song, offset=0.0, paused=False):
    global progress_task, _playback_generation, _stop_pending, _stop_generation

    song_id = song.get("song_id")
    path = music.get_path(song_id)
    # Validates an existing file cheaply and re-downloads it if it is missing,
    # empty, truncated or otherwise not a plausible MP3.
    ok = await asyncio.to_thread(music.ensure_audio, song)
    path = music.get_path(song_id)
    if not ok or not os.path.exists(path):
        print(f"[player] couldn't prepare {song.get('song_name')!r}; not playing")
        if progress_task is not None:
            progress_task.cancel()
            progress_task = None
        _clear_lyrics()
        if channel is not None:
            try:
                label = clip_text(song.get("song_name") or "unknown", 60)
                embed = discord.Embed(
                    description=(
                        f"Couldn't prepare `{label}` — use /skip or /removeall."
                    ),
                    color=discord.Color.red(),
                )
                await channel.send(embed=embed)
            except Exception as e:
                print(f"[player] could not report playback failure: {e!r}")
            schedule_panel_repost()
        return
    offset = max(0.0, float(offset or 0.0))
    if offset > 0:
        source = discord.FFmpegPCMAudio(path, before_options=f"-ss {offset:.3f}")
    else:
        source = discord.FFmpegPCMAudio(path)
    _start_timer(offset)
    _playback_generation += 1
    generation = _playback_generation
    # A new source supersedes any pending seek/stop from the previous one.
    _stop_pending = False
    _stop_generation = None
    reset_seek()
    print(f"[player] playing {song.get('song_name')!r} ({path})", flush=True)
    connection = getattr(vc, "_connection", None)
    if connection is not None:
        try:
            print(
                "[player] voice state: "
                f"dave_version={getattr(connection, 'dave_protocol_version', 0)} "
                f"dave_ready={bool(getattr(connection, 'can_encrypt', False))} "
                f"mode={getattr(connection, 'mode', getattr(vc, 'mode', '?'))}",
                flush=True,
            )
        except Exception:
            pass

    def _after_playback(error, playback_vc=vc, gen=generation):
        if error is not None:
            print(f"[player] playback error: {error!r}", flush=True)
        asyncio.run_coroutine_threadsafe(
            _maybe_next(playback_vc, gen), playback_vc.loop
        )

    vc.play(source, after=_after_playback)
    if paused:
        vc.pause()
        mark_pause()

    prepare_lyrics(song)
    if progress_task is not None:
        progress_task.cancel()
    progress_task = asyncio.create_task(update_progress(vc))

    async def _refresh_after_start():
        try:
            await refresh_panel()
        except Exception as e:
            print(f"[player] panel refresh after start failed: {e!r}")

    # Don't hold the transition flags while talking to the Discord API.
    asyncio.create_task(_refresh_after_start())

async def remove_panel():
    global panel_message, queue_message, queue_page, _last_panel_signature
    async with refresh_lock:
        _clear_lyrics()
        await _delete_message(panel_message)
        await _delete_message(queue_message)
        panel_message = queue_message = None
        queue_page = 0
        _last_panel_signature = None
        _remember_panel_ids()

def reset_seek():
    global seek_previous, seek_next, seek_start, seek_end, seek_target
    global seek_position, seek_paused
    seek_previous = seek_next = seek_start = seek_end = False
    seek_target = None
    seek_position = None
    seek_paused = False


def is_transitioning():
    """True while a skip/seek/playback start is being processed."""
    return (_advancing or _starting_playback or _stop_pending
            or _direct_transition)


def begin_seek(vc, *, next=False, previous=False, start=False, end=False,
               target=None, position=None, paused=False):
    """Reserve a stop-triggered transition, ignoring overlapping requests."""
    global seek_previous, seek_next, seek_start, seek_end, seek_target
    global seek_position, seek_paused, _stop_pending, _stop_generation, _stop_token
    if is_transitioning():
        return False
    reset_seek()
    if next:
        seek_next = True
    elif previous:
        seek_previous = True
    elif start:
        seek_start = True
    elif end:
        seek_end = True
    elif target is not None:
        seek_target = target
    elif position is not None:
        seek_position = position
        seek_paused = paused
    _stop_pending = True
    _stop_generation = _playback_generation
    _stop_token += 1
    token = _stop_token
    try:
        vc.stop()
    except Exception:
        _stop_pending = False
        _stop_generation = None
        reset_seek()
        raise

    async def _watchdog():
        await asyncio.sleep(TRANSITION_WATCHDOG)
        global _stop_pending, _stop_generation
        if (
            _stop_pending
            and _stop_token == token
            and _stop_generation == _playback_generation
        ):
            if not (_advancing or _starting_playback or _direct_transition):
                print("[player] clearing stuck track transition", flush=True)
                _stop_pending = False
                _stop_generation = None
                reset_seek()

    try:
        asyncio.get_running_loop().create_task(_watchdog())
    except RuntimeError:
        pass
    return True


def begin_direct_transition():
    """Reserve a skip/start transition that does not use vc.stop()."""
    global _direct_transition, _playback_generation
    if is_transitioning():
        return False
    _direct_transition = True
    # Invalidate any stale completion callback from a track that just ended.
    _playback_generation += 1
    return True


def end_direct_transition():
    global _direct_transition
    _direct_transition = False


def request_relative_seek(vc, delta):
    """Restart the current track at its current position plus `delta` seconds."""
    if is_transitioning():
        return False
    if not (vc.is_playing() or vc.is_paused()):
        return False
    song = song_management.get_song()
    if song is None:
        return False
    target = _elapsed() + delta
    if target < 0:
        target = 0.0
    try:
        duration = float(song.get("song_duration") or 0.0)
    except (TypeError, ValueError):
        duration = 0.0
    was_paused = vc.is_paused()
    if duration > 0 and target >= duration:
        # Skip past the end behaves like the track finishing naturally.
        if was_paused:
            vc.resume()
        return begin_seek(vc)
    if was_paused:
        vc.resume()
    return begin_seek(vc, position=target, paused=was_paused)

async def clear_download_panel():
    global download_message, download_text
    async with download_lock:
        await _delete_message(download_message)
        download_message = None
        download_text = None
        for entry in list(playlist_download_messages.values()):
            await _delete_message(entry["message"])
        playlist_download_messages.clear()

async def _maybe_next(vc, generation=None):
    global seek_previous, seek_next, seek_start, seek_end, seek_target
    global _advancing, _stop_pending, _stop_generation

    if generation is not None and generation != _playback_generation:
        # Stale after-callback from a source that has already been replaced.
        if _stop_generation == generation:
            _stop_pending = False
            _stop_generation = None
        return
    if _advancing or _starting_playback or _direct_transition:
        if _stop_generation == generation:
            _stop_pending = False
            _stop_generation = None
        return
    _advancing = True
    _stop_pending = False
    _stop_generation = None
    try:
        seek_start_now = seek_start
        seek_end_now = seek_end
        seek_target_now = seek_target
        seek_previous_now = seek_previous
        seek_next_now = seek_next
        seek_position_now = seek_position
        seek_paused_now = seek_paused
        reset_seek()

        if not song_management.songs_queue:
            await remove_panel()
            return

        if seek_position_now is not None:
            song = song_management.get_song()
            if song is None:
                await remove_panel()
                return
            await start_playback(
                vc, offset=seek_position_now, paused=seek_paused_now, internal=True
            )
            return

        if seek_start_now:
            song = song_management.go_to_start()
        elif seek_end_now:
            song = song_management.go_to_end()
        elif seek_target_now is not None:
            song = song_management.go_to(seek_target_now)
            if song is None:
                # The target disappeared (e.g. removed between command and callback).
                song = song_management.go_to_end()
        elif seek_previous_now:
            song = song_management.move_previous()
        elif seek_next_now:
            song = song_management.move_next()
            if song is None and loop_mode != LOOP_NONE:
                song = song_management.go_to_start()
        elif loop_mode == LOOP_SINGLE:
            song = song_management.get_song()
        else:
            song = song_management.move_next()
            if song is None and loop_mode == LOOP_PLAYLIST:
                song = song_management.go_to_start()

        if song is not None:
            await start_playback(vc, internal=True)
        else:
            await remove_panel()
    finally:
        _advancing = False

def clip_text(value, limit):
    value = str(value)
    return value if len(value) <= limit else value[:limit - 1] + "…"

def _current_number(song, fallback):
    """Recompute a song's queue number at send time (it may have shifted)."""
    song_id = song.get("song_id")
    if song_id is None:
        return fallback
    try:
        index = song_management.id_queue.index(song_id)
    except ValueError:
        return fallback
    return song_management.songs_played + index + 1


_FAILURE_HELP_LINKS = {
    "GEO_BLOCKED": ("YouTube Help: region restrictions",
                    "https://support.google.com/youtube/answer/92571"),
    "BOT_CHECK": ("yt-dlp FAQ: sign-in / bot checks",
                  "https://github.com/yt-dlp/yt-dlp/wiki/FAQ"),
}


def build_failure_embed(song, geo=False, code=None, reason=None):
    label = clip_text(song.get("song_name") or "Unknown title", 256)
    code = code or ("GEO_BLOCKED" if geo else "DOWNLOAD_FAILED")
    description = f"Couldn't download `{label}`."
    if geo:
        description += " The video is geo-blocked here."
    song_id = song.get("song_id")
    video_url = f"https://www.youtube.com/watch?v={song_id}" if song_id else None
    embed = discord.Embed(
        title="Download failed",
        description=description,
        color=discord.Color.red(),
        url=video_url,
    )
    embed.add_field(name="Error code", value=clip_text(code, 1024), inline=True)
    if reason:
        embed.add_field(name="Reason", value=clip_text(reason, 1024), inline=False)
    if code in _FAILURE_HELP_LINKS:
        label_text, link = _FAILURE_HELP_LINKS[code]
        embed.add_field(name="Details", value=f"[{label_text}]({link})", inline=False)
    elif video_url:
        embed.add_field(name="Details", value=f"[Open video]({video_url})", inline=False)
    return embed


def build_download_embed(song, number):
    """Card shown once a song has finished downloading."""
    embed = discord.Embed(
        title=clip_text(song.get("song_name") or "Unknown title", 256),
        color=discord.Color.green(),
    )
    embed.add_field(
        name="Artist",
        value=clip_text(song.get("song_artist") or "Unknown artist", 1024),
        inline=True,
    )
    album = song.get("song_album")
    if album:
        embed.add_field(
            name="Album",
            value=clip_text(album, 1024),
            inline=True,
        )
    embed.set_footer(text=f"Downloaded • now #{number} in the queue")
    cover = song.get("song_cover")
    if cover:
        # Referenced by URL only; always shown full-size in the embed.
        embed.set_image(url=cover)
    return embed


def build_playlist_download_embed(batch):
    """Progress card for a playlist download, formatted like a track card."""
    total = max(0, int(batch.get("total") or 0))
    done = max(0, min(int(batch.get("done") or 0), total)) if total else 0
    failed = max(0, int(batch.get("failed") or 0))
    ratio = (done / total) if total else 1.0
    ratio = max(0.0, min(1.0, ratio))
    filled = round(ratio * 10)
    bar = UNIT * filled + EMPTY * (10 - filled)
    percent = int(ratio * 100) if total else 100
    progress_line = f"{bar} {percent}%  ({done}/{total} completed)"
    if failed:
        progress_line += f"  •  {failed} failed"
    playlist_name = clip_text(batch.get("title") or "Playlist", 256)
    latest = batch.get("latest") or {}
    song = latest.get("song")
    if isinstance(song, dict):
        title = clip_text(song.get("song_name") or "Unknown title", 256)
        embed = discord.Embed(
            title=title,
            description=f"{progress_line}\nPlaylist: **{playlist_name}**",
            color=discord.Color.green(),
        )
        embed.add_field(
            name="Artist",
            value=clip_text(song.get("song_artist") or "Unknown artist", 1024),
            inline=True,
        )
        album = song.get("song_album")
        if album:
            embed.add_field(
                name="Album",
                value=clip_text(album, 1024),
                inline=True,
            )
        number = latest.get("number")
        footer = "Downloaded"
        if number is not None:
            footer += f" • now #{number} in the queue"
        embed.set_footer(text=footer)
        cover = song.get("song_cover") or batch.get("cover")
    else:
        embed = discord.Embed(
            title=playlist_name,
            description=progress_line,
            color=discord.Color.blurple(),
        )
        embed.set_footer(text="Preparing playlist download…")
        cover = batch.get("cover")
    failures = batch.get("failures") or []
    if failures:
        lines = []
        for item in failures[:5]:
            label = clip_text(item.get("song_name") or "Unknown title", 60)
            code = item.get("code") or "DOWNLOAD_FAILED"
            lines.append(f"• {label} — {code}")
        if len(failures) > 5:
            lines.append(f"+{len(failures) - 5} more")
        embed.add_field(
            name=f"Failed ({len(failures)})",
            value=clip_text("\n".join(lines), 1024),
            inline=False,
        )
    if cover:
        embed.set_image(url=cover)
    return embed

def build_search_embed(query, options):
    """List of search results to choose from, numbered to match the menu."""
    lines = []
    for i, option in enumerate(options, 1):
        name = clip_text(option.get("song_name") or "Unknown title", 80)
        artist = clip_text(option.get("song_artist") or "Unknown artist", 40)
        duration = option.get("song_duration")
        length = format_time(duration) if duration else "?:??"
        lines.append(f"`{i}.` **{name}** — {artist} • `{length}`")
    embed = discord.Embed(
        title=f"Search results for “{clip_text(query, 200)}”",
        description="\n".join(lines),
        color=discord.Color.blurple(),
    )
    embed.set_footer(text="Pick the result you want to download.")
    return embed

def build_selected_embed(song):
    """Confirmation shown after a search result has been chosen."""
    name = clip_text(song.get("song_name") or "Unknown title", 256)
    artist = clip_text(song.get("song_artist") or "Unknown artist", 1024)
    description = f"**{name}** — {artist}"
    duration = song.get("song_duration")
    if duration:
        description += f" • `{format_time(duration)}`"
    embed = discord.Embed(
        title="Selected",
        description=description,
        color=discord.Color.green(),
    )
    embed.set_footer(text="Downloading…")
    cover = song.get("song_cover")
    if cover:
        embed.set_thumbnail(url=cover)
    return embed


def build_playlist_embed(playlist_name, count, cover=None):
    """Confirmation shown after a playlist URL is accepted."""
    name = clip_text(playlist_name or "Unknown playlist", 256)
    embed = discord.Embed(
        title="Found playlist",
        description=f"**{name}**\n{count} song(s) • Downloading now…",
        color=discord.Color.blurple(),
    )
    if cover:
        embed.set_image(url=cover)
    return embed


def _queue_announcement(announcements, failures):
    global _announce_task
    _announce_buffer.append((announcements, failures))
    if _announce_task is None:
        _announce_task = asyncio.create_task(_flush_announcements())


async def _flush_announcements():
    global _announce_task
    try:
        while True:
            await asyncio.sleep(ANNOUNCE_DEBOUNCE)
            announcements = []
            failures = []
            while _announce_buffer:
                flushed_ann, flushed_fail = _announce_buffer.pop(0)
                announcements.extend(flushed_ann)
                failures.extend(flushed_fail)
            if announcements or failures:
                await _announce(announcements, failures)
            if not _announce_buffer:
                break
    finally:
        _announce_task = None


def cancel_announcements():
    global _announce_task
    _announce_buffer.clear()
    if _announce_task is not None:
        _announce_task.cancel()
        _announce_task = None


async def _announce(announcements, failures):
    if not (announcements or failures):
        return
    direct_announcements = [
        item for item in announcements
        if len(item) < 3 or not item[2]
    ]
    single_failures = [
        item[0]
        for item in failures
        if not item[2]
    ]
    direct_failures = [item for item in failures if not item[2]]
    if direct_announcements or direct_failures:
        embeds = [
            build_download_embed(item[0], _current_number(item[0], item[1]))
            for item in direct_announcements
        ]
        for song, geo, _playlist, code, reason, _batch_id in direct_failures:
            embeds.append(build_failure_embed(song, geo, code, reason))
        for start in range(0, len(embeds), 10):
            try:
                await channel.send(embeds=embeds[start:start + 10])
            except Exception as e:
                print(f"[player] announcement failed: {e!r}")
    for song in single_failures:
        await _offer_alternatives(song)
    schedule_panel_repost()


async def _create_replacement_prompt(
    query,
    options,
    requester_id,
    *,
    timeout,
    auto_pick,
    source,
    footer_text,
):
    """Create a shared replacement-choice prompt for the app and Discord."""
    prompt = prompts.create(
        "replacement",
        query,
        options,
        requester_id=requester_id,
        timeout=timeout,
        auto_pick=auto_pick,
        source=source,
    )
    future = prompt.future

    if channel is not None:
        embed = build_search_embed(query, options)
        if requester_id:
            embed.description = f"<@{requester_id}>\n{embed.description}"
        embed.set_footer(text=footer_text)
        view = SearchView(
            options,
            query,
            requester_id,
            timeout=timeout,
            auto_pick_on_timeout=False,
            selection_future=future,
            skip_label="Skip",
        )
        try:
            message = await channel.send(
                embed=embed,
                view=view,
                allowed_mentions=discord.AllowedMentions(users=True, roles=False, everyone=False),
            )
            view.message = message
        except Exception as e:
            print(f"[player] replacement prompt failed: {e!r}")
            view = None
        if view is not None and view.message is not None:

            def _on_prompt_done(done):
                if view._picked:
                    return
                view._picked = True
                try:
                    option = done.result()
                except Exception:
                    option = None
                if option is None:
                    result_embed = discord.Embed(
                        title="Skipped",
                        description="Skipped this song.",
                        color=discord.Color.dark_grey(),
                    )
                else:
                    result_embed = build_selected_embed(option)

                async def _edit_result_message():
                    try:
                        await view.message.edit(embed=result_embed, view=None)
                    except (discord.NotFound, discord.HTTPException):
                        pass

                asyncio.create_task(_edit_result_message())

            future.add_done_callback(_on_prompt_done)
    return prompt


async def _prompt_playlist_replacement(song, batch_id=None):
    """Ask for a replacement after any playlist-song failure."""
    try:
        alternatives = await song_management.find_alternatives(song)
    except Exception as e:
        print(f"[player] replacement search failed: {e!r}")
        return None
    if not alternatives:
        return None
    options = alternatives.get("options") or []
    if not options:
        return None
    query = alternatives.get("query") or ""
    requester_id = song.get("requester_id") or last_user_id
    prompt = await _create_replacement_prompt(
        query,
        options,
        requester_id,
        timeout=PLAYLIST_GEO_TIMEOUT,
        auto_pick=True,
        source="playlist",
        footer_text=(
            "That video couldn't be played — auto-selecting the first result "
            f"in {PLAYLIST_GEO_TIMEOUT}s. Use Skip to drop it."
        ),
    )
    return await prompt.future


async def _offer_replacement_options(query, options, requester_id):
    prompt = await _create_replacement_prompt(
        query,
        options,
        requester_id,
        timeout=SINGLE_GEO_TIMEOUT,
        auto_pick=True,
        source="single",
        footer_text=(
            "That video couldn't be played — auto-selecting the first result "
            f"in {SINGLE_GEO_TIMEOUT}s. Use Skip to drop it."
        ),
    )
    asyncio.create_task(_resolve_single_replacement(prompt, requester_id))


async def _resolve_single_replacement(prompt, requester_id):
    option = await prompt.future
    if option is None:
        return
    try:
        result = await song_management.add_selection(
            option, requester_id=requester_id
        )
    except Exception as e:
        print(f"[player] replacement selection failed: {e!r}")
        result = None
    if result is None:
        if channel is not None:
            name = clip_text(option.get("song_name") or "Unknown title", 80)
            try:
                await channel.send(embed=discord.Embed(
                    description=f"Couldn't queue `{name}` — skipped.",
                    color=discord.Color.red(),
                ))
            except Exception as e:
                print(f"[player] replacement failure notice failed: {e!r}")
        return
    if result.get("search"):
        options = result.get("options") or []
        if options:
            await _offer_replacement_options(
                result.get("query") or prompt.query,
                options,
                requester_id,
            )
        return
    vc = find_voice_client()
    if vc is not None and voice_client_connected(vc) \
            and not (vc.is_playing() or vc.is_paused()):
        await start_playback(vc)
    if channel is not None:
        await refresh_panel()


async def _offer_alternatives(song):
    """Offer other uploads after a single song fails to download."""
    try:
        alternatives = await song_management.find_alternatives(song)
    except Exception as e:
        print(f"[player] alternative search failed: {e!r}")
        return
    if not alternatives:
        return
    options = alternatives.get("options") or []
    if not options:
        return
    requester_id = song.get("requester_id") or last_user_id
    await _offer_replacement_options(
        alternatives.get("query") or "",
        options,
        requester_id,
    )


async def on_songs_flushed(announcements, failures, generation=None):
    if generation is not None and generation != song_management.queue_generation:
        # The queue was cleared after this flush was scheduled.
        return
    vc = find_voice_client()
    announced = bool(announcements or failures)
    try:
        if announced:
            still_queued = [
                item for item in announcements
                if item[0].get("song_id") in song_management.id_queue
            ]
            if channel is not None and (still_queued or failures):
                _queue_announcement(still_queued, failures)
            if lyrics_enabled and still_queued:
                _schedule_lyrics_prefetch([item[0] for item in still_queued])
        if vc is not None and not (vc.is_playing() or vc.is_paused()):
            await start_playback(vc)
        if channel is not None and vc is not None:
            await refresh_panel()
        await _render_download()
        schedule_panel_repost()
    except Exception as e:
        print(f"[player] on_songs_flushed error: {e!r}")

song_management.set_flush_hook(on_songs_flushed)
song_management.set_download_hook(on_download_progress)
song_management.set_geo_replacement_hook(_prompt_playlist_replacement)

load_state()


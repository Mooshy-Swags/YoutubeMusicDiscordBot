import asyncio
import json
import os
import time
import discord

from . import music, song_management
from .controls import ControlView, QueueView, SearchView
from .paths import PLAYER_STATE as _PLAYER_STATE_PATH

channel = None
last_user_id = None
seek_previous = False
seek_next = False
seek_start = False
seek_end = False
seek_target = None
_force_repost = False
panel_message = None
queue_message = None
download_message = None
download_text = None
queue_page = 0
refresh_lock = asyncio.Lock()
download_lock = asyncio.Lock()

PLAYER_STATE = str(_PLAYER_STATE_PATH)
_saved_channel_id = None
_saved_panel_message_id = None
_saved_queue_message_id = None

ANNOUNCE_DEBOUNCE = 0.75
_announce_buffer = []
_announce_task = None

LOOP_NONE = 0
LOOP_PLAYLIST = 1
LOOP_SINGLE = 2
loop_mode = LOOP_NONE


def save_state():
    data = {
        "channel_id": _saved_channel_id,
        "panel_message_id": _saved_panel_message_id,
        "queue_message_id": _saved_queue_message_id,
        "queue_page": queue_page,
        "loop_mode": loop_mode,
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
    global queue_page, loop_mode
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


def set_channel(new_channel):
    global channel, _saved_channel_id
    channel = new_channel
    channel_id = getattr(new_channel, "id", None)
    if isinstance(channel_id, int):
        _saved_channel_id = channel_id
    save_state()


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


def request_repost():
    global _force_repost
    _force_repost = True

play_started = None
paused_total = 0.0
paused_at = None
progress_task = None
_starting_playback = False

UNIT = "▰"
EMPTY = "▱"

def _start_timer():
    global play_started, paused_total, paused_at
    play_started = time.monotonic()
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

def _voice_is_active():
    guild = getattr(channel, "guild", None)
    vc = getattr(guild, "voice_client", None)
    return vc is not None and (vc.is_playing() or vc.is_paused())


def build_panel_text():
    song = song_management.get_song()
    if song is None:
        if song_management.songs_queue:
            return "Nothing currently playing."
        return None
    name = song.get("song_name") or "Unknown title"
    artist = song.get("song_artist") or "Unknown artist"
    if not _voice_is_active():
        return f"Nothing currently playing. Next: `{name}` by `{artist}`"
    text = f"Currently playing: `{name}` by `{artist}`"
    progress = build_progress_line()
    if progress:
        text += "\n" + progress
    return text

async def update_progress(vc, interval=2.5):
    global panel_message
    while panel_message is not None:
        text = build_panel_text()
        if text is not None:
            try:
                await panel_message.edit(content=text)
            except (discord.NotFound, discord.HTTPException):
                break
        await asyncio.sleep(interval)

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
        remaining = await song_management.download_progress()
        if remaining is None:
            if download_message is not None:
                await _delete_message(download_message)
                download_message = None
            download_text = None
            return
        text = f"**Downloading queue:** {remaining} song(s) still downloading"
        if text == download_text and download_message is not None:
            return
        if download_message is None:
            download_message = await channel.send(text)
        else:
            try:
                await download_message.edit(content=text)
            except (discord.NotFound, discord.HTTPException):
                download_message = None
                download_message = await channel.send(text)
        download_text = text

async def on_download_progress():
    try:
        await _render_download()
    except Exception as e:
        print(f"[player] download progress error: {e!r}")

async def start_playback(vc: discord.VoiceClient):
    global _starting_playback
    if _starting_playback:
        return
    song = song_management.get_song()
    if song is None:
        return
    _starting_playback = True
    try:
        await _play(vc, song)
    finally:
        _starting_playback = False

async def refresh_panel():
    global panel_message, queue_message, queue_page, _force_repost
    async with refresh_lock:
        force_repost = _force_repost
        _force_repost = False

        if channel is None:
            return

        text = build_panel_text()
        if text is None:
            await _delete_message(panel_message)
            await _delete_message(queue_message)
            panel_message = queue_message = None
            _remember_panel_ids()
            return

        pages = song_management.page_count()
        queue_page = max(0, min(queue_page, pages - 1))
        embed = build_queue_embed(queue_page)
        panel_view = ControlView()
        queue_view = QueueView(queue_page)

        async def post_panels():
            global panel_message, queue_message
            panel_message = None
            queue_message = None
            try:
                panel_message = await channel.send(text, view=panel_view)
                queue_message = await channel.send(embed=embed, view=queue_view)
            except Exception as e:
                print(f"[player] panel send failed: {e!r}")
            _remember_panel_ids()

        if force_repost:
            await _delete_message(panel_message)
            await _delete_message(queue_message)
            panel_message = queue_message = None
            await post_panels()
            return

        if panel_message is not None:
            try:
                await panel_message.edit(content=text, view=panel_view)
            except (discord.NotFound, discord.HTTPException):
                panel_message = None
        if queue_message is not None:
            try:
                await queue_message.edit(embed=embed, view=queue_view)
            except (discord.NotFound, discord.HTTPException):
                queue_message = None

        if panel_message is not None and queue_message is not None:
            _remember_panel_ids()
            return

        await _delete_message(panel_message)
        await _delete_message(queue_message)
        panel_message = queue_message = None
        await post_panels()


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
        await refresh_panel()
        _remember_panel_ids()
    except Exception as e:
        print(f"[player] could not restore queue panel: {e!r}")


async def _play(vc, song):
    global progress_task
    _start_timer()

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
        if channel is not None:
            try:
                label = clip_text(song.get("song_name") or "unknown", 60)
                await channel.send(f"Couldn't prepare `{label}` — use /skip or /removeall.")
            except Exception as e:
                print(f"[player] could not report playback failure: {e!r}")
        return
    vc.play(discord.FFmpegPCMAudio(path), after=lambda e: asyncio.run_coroutine_threadsafe(_maybe_next(vc), vc.loop))

    await refresh_panel()
    if progress_task is not None:
        progress_task.cancel()
    progress_task = asyncio.create_task(update_progress(vc))

async def remove_panel():
    global panel_message, queue_message, queue_page
    async with refresh_lock:
        await _delete_message(panel_message)
        await _delete_message(queue_message)
        panel_message = queue_message = None
        queue_page = 0
        _remember_panel_ids()

def reset_seek():
    global seek_previous, seek_next, seek_start, seek_end, seek_target
    seek_previous = seek_next = seek_start = seek_end = False
    seek_target = None

async def clear_download_panel():
    global download_message, download_text
    async with download_lock:
        await _delete_message(download_message)
        download_message = None
        download_text = None

async def _maybe_next(vc):
    global seek_previous, seek_next, seek_start, seek_end, seek_target

    seek_start_now = seek_start
    seek_end_now = seek_end
    seek_target_now = seek_target
    seek_previous_now = seek_previous
    seek_next_now = seek_next
    reset_seek()

    if not song_management.songs_queue:
        await remove_panel()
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
        await start_playback(vc)
    else:
        await remove_panel()
        if channel is not None:
            try:
                await channel.send("No more songs in queue.")
            except Exception as e:
                print(f"[player] could not announce end of queue: {e!r}")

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


def build_download_embed(song, number, compact=False):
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
    embed.add_field(
        name="Album",
        value=clip_text(song.get("song_album") or "Unknown album", 1024),
        inline=True,
    )
    embed.set_footer(text=f"Downloaded • now #{number} in the queue")
    cover = song.get("song_cover")
    if cover:
        # Referenced by URL only; the image is never saved locally.
        if compact:
            embed.set_thumbnail(url=cover)
        else:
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
    count = len(announcements) + len(failures)
    playlist_geo = [song for song, geo, playlist in failures if geo and playlist]
    single_geo = [song for song, geo, playlist in failures if geo and not playlist]
    geo_note = (
        f"{len(playlist_geo)} song(s) were skipped due to geo restrictions."
        if playlist_geo else None
    )
    if count > song_management.MAX_CACHE:
        lines = [f"Queued {len(announcements)} song(s)."]
        if failures:
            names = ", ".join(
                clip_text(song.get("song_name") or "Unknown title", 60)
                for song, _, _ in failures[:5]
            )
            if len(failures) > 5:
                names += f" (+{len(failures) - 5} more)"
            lines.append(f"Couldn't download: {names}.")
        if geo_note:
            lines.append(geo_note)
        try:
            await channel.send("\n".join(lines))
        except Exception as e:
            print(f"[player] announcement failed: {e!r}")
    else:
        compact = count > 1
        embeds = [build_download_embed(song, _current_number(song, number), compact)
                  for song, number in announcements]
        for song, geo, _playlist in failures:
            label = clip_text(song.get("song_name") or "Unknown title", 256)
            description = f"Couldn't download `{label}` — skipped."
            if geo:
                description += " The video is geo-blocked here."
            embeds.append(discord.Embed(
                title="Download failed",
                description=description,
                color=discord.Color.red(),
            ))
        try:
            await channel.send(content=geo_note, embeds=embeds)
        except Exception as e:
            print(f"[player] announcement failed: {e!r}")
    if single_geo:
        await _offer_alternatives(single_geo[0])


async def _offer_alternatives(song):
    """Offer other uploads of a song that could not be played here."""
    try:
        alternatives = await song_management.find_alternatives(song)
    except Exception as e:
        print(f"[player] alternative search failed: {e!r}")
        return
    if alternatives is None:
        return
    embed = build_search_embed(alternatives["query"], alternatives["options"])
    embed.set_footer(text="That video is geo-blocked — pick another upload.")
    view = SearchView(alternatives["options"], alternatives["query"], last_user_id)
    try:
        message = await channel.send(embed=embed, view=view)
    except Exception as e:
        print(f"[player] alternative search failed: {e!r}")
        return
    view.message = message


async def on_songs_flushed(announcements, failures, generation=None):
    if channel is None:
        return
    if generation is not None and generation != song_management.queue_generation:
        # The queue was cleared after this flush was scheduled.
        return
    vc = channel.guild.voice_client
    announced = bool(announcements or failures)
    try:
        if announced:
            still_queued = [
                item for item in announcements
                if item[0].get("song_id") in song_management.id_queue
            ]
            if still_queued or failures:
                _queue_announcement(still_queued, failures)
        if vc is not None and not (vc.is_playing() or vc.is_paused()):
            await start_playback(vc)
        if vc is not None:
            await refresh_panel()
        await _render_download()
    except Exception as e:
        print(f"[player] on_songs_flushed error: {e!r}")

song_management.set_flush_hook(on_songs_flushed)
song_management.set_download_hook(on_download_progress)

load_state()


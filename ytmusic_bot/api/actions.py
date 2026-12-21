"""Control actions exposed by the local API.

These mirror the Discord slash commands but identify the caller through their
API token instead of a Discord interaction.  Voice joining is intentionally
left to Discord: the app only controls the bot once it is already in a call.
"""

import asyncio

from .. import controls, player, prompts, song_management
from . import events, lyrics_service
from .state import public_song

NOT_IN_VC = "The bot is not in a call. Join a voice channel from Discord first."
TRANSITIONING = "A track change is already in progress."

_background_tasks = set()


class ActionError(Exception):
    def __init__(self, message, status=400):
        super().__init__(str(message))
        self.message = str(message)
        self.status = status


def _require_voice(bot):
    vc = player.find_voice_client(bot)
    if not player.voice_client_connected(vc):
        raise ActionError(NOT_IN_VC, status=409)
    return vc


def _spawn(coro):
    task = asyncio.create_task(coro)
    _background_tasks.add(task)

    def _done(done_task):
        _background_tasks.discard(done_task)
        if done_task.cancelled():
            return
        exc = done_task.exception()
        if exc is not None:
            print(f"[api] background task failed: {exc!r}")

    task.add_done_callback(_done)
    return task


def _search_prompt(requester_id, query, options, geo=False, replacement=False):
    failed = bool(geo or replacement)
    timeout = (player.SINGLE_GEO_TIMEOUT
               if failed else controls.SEARCH_VIEW_TIMEOUT)
    kind = "replacement" if replacement else ("geo" if geo else "search")
    prompt = prompts.create(
        kind,
        query,
        options,
        requester_id=requester_id,
        timeout=timeout,
        auto_pick=failed,
        source="api",
    )
    _spawn(_resolve_search_prompt(prompt, requester_id))
    return prompt


_panel_tasks = set()


async def _refresh_panel_in_place():
    """Update the Discord panel/queue messages via edits, never a repost.

    Runs in the background so slow Discord API calls can't delay app requests
    or state broadcasts.
    """
    if player.channel is None:
        return

    async def _run():
        try:
            await player.refresh_panel(in_place=True)
        except Exception as exc:
            print(f"[api] panel refresh failed: {exc!r}")

    task = asyncio.create_task(_run())
    _panel_tasks.add(task)
    task.add_done_callback(_panel_tasks.discard)


async def _resolve_search_prompt(prompt, requester_id):
    option = await prompt.future
    if option is None:
        return
    result = await song_management.add_selection(option, requester_id=requester_id)
    if result is None:
        events.notify_notice("Couldn't download the selected song.", "error")
        events.notify_state()
        return
    if result.get("search"):
        options = result.get("options") or []
        if options:
            _search_prompt(
                requester_id,
                result.get("query") or prompt.query,
                options,
                geo=bool(result.get("geo")),
                replacement=bool(result.get("replacement")),
            )
        events.notify_state()
        return
    vc = player.find_voice_client()
    if vc is not None and player.voice_client_connected(vc) \
            and not (vc.is_playing() or vc.is_paused()):
        await player.start_playback(vc)
    events.notify_state()


async def play(bot, query, requester_id):
    query = str(query or "").strip()
    if not query:
        raise ActionError("Provide a song name, URL or playlist.")
    if len(query) > 2048:
        raise ActionError("That request is too long.")
    vc = _require_voice(bot)
    player.last_user_id = requester_id
    result = await song_management.add(query, requester_id=requester_id)
    if result is None:
        raise ActionError(f"Couldn't find or access `{query}`.")

    if result.get("search"):
        options = result.get("options") or []
        if not options:
            raise ActionError(f"No results for `{query}`.")
        geo = bool(result.get("geo"))
        replacement = bool(result.get("replacement"))
        prompt = _search_prompt(
            requester_id,
            result.get("query") or query,
            options,
            geo=geo,
            replacement=replacement,
        )
        return {"status": "prompt", "prompt": prompt.public()}

    if result.get("playlist"):
        count = result.get("count", 0)
        if count == 0:
            raise ActionError("That playlist has no downloadable songs.")
        return {
            "status": "playlist",
            "playlist_name": result.get("playlist_name") or "Playlist",
            "count": count,
        }

    if not (vc.is_playing() or vc.is_paused()):
        await player.start_playback(vc)
    else:
        await _refresh_panel_in_place()
    return {"status": "queued", "song": public_song(result)}


async def pause(bot):
    vc = _require_voice(bot)
    if vc.is_playing():
        vc.pause()
        player.mark_pause()
        await _refresh_panel_in_place()
        return {"status": "paused"}
    raise ActionError("Already paused or nothing playing.")


async def resume(bot):
    vc = _require_voice(bot)
    if vc.is_paused():
        vc.resume()
        player.mark_resume()
        await _refresh_panel_in_place()
        return {"status": "playing"}
    raise ActionError("Nothing was paused.")


async def toggle_playback(bot):
    vc = _require_voice(bot)
    if vc.is_paused():
        return await resume(bot)
    if vc.is_playing():
        return await pause(bot)
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if not player.begin_direct_transition():
        raise ActionError(TRANSITIONING)
    try:
        if song_management.get_song() is None:
            if song_management.go_to_start() is None:
                if song_management.pending_count() > 0:
                    return {"status": "waiting"}
                raise ActionError("The queue is empty.")
        await player.start_playback(vc, internal=True)
    finally:
        player.end_direct_transition()
    return {"status": "playing"}


async def skip(bot):
    vc = _require_voice(bot)
    if player.is_transitioning():
        # A skip/seek is already happening (e.g. double-tap); ignore quietly.
        return {"status": "busy"}
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            return {"status": "busy"}
        try:
            song = song_management.move_next()
            if song is None:
                raise ActionError("Nothing to skip.")
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return {"status": "skipped"}
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, next=True):
        return {"status": "busy"}
    return {"status": "skipped"}


async def previous(bot):
    vc = _require_voice(bot)
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            raise ActionError(TRANSITIONING)
        try:
            song = song_management.move_previous()
            if song is None:
                raise ActionError("No previous song to go back to.")
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return {"status": "playing"}
    if song_management.current_song == 0:
        raise ActionError("No previous song to go back to.")
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, previous=True):
        raise ActionError(TRANSITIONING)
    return {"status": "playing"}


async def _direct_jump(vc, move_fn, empty_message):
    if not player.begin_direct_transition():
        raise ActionError(TRANSITIONING)
    try:
        song = move_fn()
        if song is None:
            raise ActionError(empty_message)
        await player.start_playback(vc, internal=True)
    finally:
        player.end_direct_transition()


async def top(bot):
    vc = _require_voice(bot)
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if not (vc.is_playing() or vc.is_paused()):
        await _direct_jump(vc, song_management.go_to_start, "The queue is empty.")
        return {"status": "playing"}
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, start=True):
        raise ActionError(TRANSITIONING)
    return {"status": "playing"}


async def bottom(bot):
    vc = _require_voice(bot)
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if not (vc.is_playing() or vc.is_paused()):
        await _direct_jump(vc, song_management.go_to_end, "The queue is empty.")
        return {"status": "playing"}
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, end=True):
        raise ActionError(TRANSITIONING)
    return {"status": "playing"}


async def seek(bot, delta=None, position=None):
    vc = _require_voice(bot)
    if not (vc.is_playing() or vc.is_paused()):
        raise ActionError("Nothing is playing.")
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if delta is not None:
        try:
            delta = float(delta)
        except (TypeError, ValueError):
            raise ActionError("Invalid seek amount.")
        if not player.request_relative_seek(vc, delta):
            raise ActionError(TRANSITIONING)
        return {"status": "seeking"}
    if position is None:
        raise ActionError("Provide a delta or position.")
    try:
        position = max(0.0, float(position))
    except (TypeError, ValueError):
        raise ActionError("Invalid seek position.")
    song = song_management.get_song()
    duration = song.get("song_duration") if isinstance(song, dict) else None
    if duration:
        try:
            duration = float(duration)
        except (TypeError, ValueError):
            duration = None
    if duration and position > duration:
        position = max(0.0, duration - 0.25)
    was_paused = vc.is_paused()
    if was_paused:
        vc.resume()
    if not player.begin_seek(vc, position=position, paused=was_paused):
        raise ActionError(TRANSITIONING)
    return {"status": "seeking"}


async def set_loop(mode=None):
    if mode is None:
        state = player.toggle_loop()
    else:
        try:
            mode = int(mode)
        except (TypeError, ValueError):
            raise ActionError("Loop mode must be 0, 1 or 2.")
        if mode not in (player.LOOP_NONE, player.LOOP_PLAYLIST, player.LOOP_SINGLE):
            raise ActionError("Loop mode must be 0, 1 or 2.")
        player.loop_mode = mode
        player.save_state()
        state = mode
    await _refresh_panel_in_place()
    return {"loop_mode": state}


async def set_lyrics(enabled=None, client_id="default"):
    """Toggle one app session's lyrics view; never touches Discord."""
    if enabled is None:
        enabled = not lyrics_service.is_enabled(client_id)
    lyrics_service.set_enabled(client_id, bool(enabled))
    return {"lyrics_enabled": lyrics_service.is_enabled(client_id)}


async def queue_play(bot, number):
    try:
        number = int(number)
    except (TypeError, ValueError):
        raise ActionError("Invalid song number.")
    target = number - 1 - song_management.songs_played
    total = len(song_management.songs_queue)
    if not (0 <= target < total):
        raise ActionError(
            f"No song number {number} in the queue (has {total} song(s))."
        )
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    vc = _require_voice(bot)
    if vc.is_playing() or vc.is_paused():
        if vc.is_paused():
            vc.resume()
        if not player.begin_seek(vc, target=target):
            raise ActionError(TRANSITIONING)
        return {"status": "playing"}
    if not player.begin_direct_transition():
        raise ActionError(TRANSITIONING)
    try:
        song_management.go_to(target)
        await player.start_playback(vc, internal=True)
    finally:
        player.end_direct_transition()
    return {"status": "playing"}


async def queue_remove(bot, number=None, last=None):
    if player.is_transitioning():
        raise ActionError(TRANSITIONING)
    if number is None:
        if last is not None:
            raise ActionError("Provide a starting song number to remove a range.")
        start_index = song_management.current_song
        end_index = start_index
    else:
        try:
            number = int(number)
        except (TypeError, ValueError):
            raise ActionError("Invalid song number.")
        start_index = number - 1 - song_management.songs_played
        if last is None:
            end_index = start_index
        else:
            try:
                last = int(last)
            except (TypeError, ValueError):
                raise ActionError("Invalid ending song number.")
            end_index = last - 1 - song_management.songs_played
    if end_index < start_index:
        raise ActionError(
            "The ending song number must be greater than or equal to the starting song number."
        )
    was_current = start_index <= song_management.current_song <= end_index
    removed = song_management.remove_songs(start_index, end_index)
    if not removed:
        total = len(song_management.songs_queue)
        if number is None:
            raise ActionError("There are no songs to remove.")
        raise ActionError(
            f"No song number {number} in the queue (has {total} song(s))."
        )
    vc = player.find_voice_client(bot)
    if was_current and vc is not None and (vc.is_playing() or vc.is_paused()):
        if vc.is_paused():
            vc.resume()
        next_song = song_management.get_song()
        if next_song is not None:
            player.begin_seek(vc, target=song_management.current_song)
        else:
            player.begin_seek(vc)
    else:
        await _refresh_panel_in_place()
    return {"removed": len(removed)}


async def queue_move(bot, number, to_number):
    try:
        number = int(number)
        to_number = int(to_number)
    except (TypeError, ValueError):
        raise ActionError("Invalid song number.")
    played = song_management.songs_played
    index = number - 1 - played
    target = to_number - 1 - played
    total = len(song_management.songs_queue)
    if not (0 <= index < total):
        raise ActionError(
            f"No song number {number} in the queue (has {total} song(s))."
        )
    if not (0 <= target < total):
        raise ActionError(
            f"No song number {to_number} in the queue (has {total} song(s))."
        )
    if index == target:
        return {"moved": False}
    if not song_management.move_song(index, target):
        raise ActionError("Couldn't move that song.")
    await _refresh_panel_in_place()
    return {"moved": True}


async def interject_downloads(bot):
    """Stop pending downloads after any currently active download finishes."""
    result = await song_management.interject_downloads()
    await _refresh_panel_in_place()
    return {"status": "interjected", **result}


async def queue_clear(bot):
    if not player.begin_direct_transition():
        raise ActionError(TRANSITIONING)
    try:
        queue_count = len(song_management.songs_queue)
        pending = song_management.pending_count()
        if queue_count == 0 and pending == 0:
            raise ActionError("The queue is already empty.")
        song_management.clear_queue()
        player.cancel_announcements()
        player.reset_seek()
        vc = player.find_voice_client(bot)
        if vc is not None and (vc.is_playing() or vc.is_paused()):
            vc.stop()
        await player.remove_panel()
        await player.clear_download_panel()
    finally:
        player.end_direct_transition()
    return {"cleared": True}


async def export_queue():
    chain = song_management.export_queue_ids()
    return {
        "ids": chain,
        "count": len(chain.split(",")) if chain else 0,
    }


async def load_playlist(bot, ids, mode="append", title="Playlist",
                        requester_id=None):
    """Append a YouTube ID chain to the queue or replace the queue with it."""
    parsed = song_management.parse_id_chain(ids)
    if not parsed:
        raise ActionError("No valid YouTube video IDs found.", status=400)
    mode = str(mode or "append").strip().lower()
    if mode not in ("append", "replace"):
        raise ActionError("Mode must be 'append' or 'replace'.", status=400)
    title = str(title or "Playlist").strip()[:120] or "Playlist"

    if mode == "append":
        result = await song_management.import_playlist_ids(
            parsed, requester_id=requester_id, title=title, append=True,
        )
        if result is None:
            raise ActionError("Couldn't queue that playlist.")
        await _refresh_panel_in_place()
        return {
            "status": "playlist",
            "mode": "append",
            "playlist_name": result.get("playlist_name") or title,
            "count": result.get("count", len(parsed)),
        }

    if not player.begin_direct_transition():
        raise ActionError(TRANSITIONING)
    try:
        player.cancel_announcements()
        player.reset_seek()
        vc = player.find_voice_client(bot)
        if vc is not None and (vc.is_playing() or vc.is_paused()):
            vc.stop()
        await player.remove_panel()
        song_management.clear_queue()
        await player.clear_download_panel()
    finally:
        player.end_direct_transition()
    # Metadata resolution and downloads happen after releasing the transition
    # lock so playback can start from the first finished song while the rest
    # of the playlist is still being prepared.
    result = await song_management.import_playlist_ids(
        parsed, requester_id=requester_id, title=title, append=True,
    )
    if result is None:
        raise ActionError("Couldn't queue that playlist.")
    return {
        "status": "playlist",
        "mode": "replace",
        "playlist_name": result.get("playlist_name") or title,
        "count": result.get("count", len(parsed)),
    }

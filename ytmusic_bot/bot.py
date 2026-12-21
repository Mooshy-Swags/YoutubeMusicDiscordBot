import asyncio
import os
import time

import discord
from discord import app_commands
from discord.ext import commands
from dotenv import load_dotenv

from . import api, song_management, player, controls, lyrics
from .voice_check import check_voice_environment
from .config import env_str

load_dotenv()
TOKEN = os.getenv("DISCORD_TOKEN")

COMMAND_PREFIX = env_str("COMMAND_PREFIX", "!")
bot = commands.Bot(command_prefix=COMMAND_PREFIX, intents=discord.Intents.default())


async def _global_interaction_check(interaction: discord.Interaction):
    try:
        song_management.maybe_purge_trash()
    except Exception as e:
        print(f"[trash] purge check failed: {e!r}")
    player.schedule_panel_repost()
    return True


bot.tree.interaction_check = _global_interaction_check


@bot.check
async def _global_prefix_check(ctx):
    try:
        song_management.maybe_purge_trash()
    except Exception as e:
        print(f"[trash] purge check failed: {e!r}")
    player.schedule_panel_repost()
    return True

NOT_IN_VC = "The bot is currently not in a voice channel."


def _notice_embed(message, color=None):
    return discord.Embed(
        description=str(message),
        color=color or discord.Color.blurple(),
    )


async def _ack_silently(interaction: discord.Interaction):
    """Acknowledge a slash command without leaving a visible message."""
    await interaction.response.send_message(embed=_notice_embed("​"), ephemeral=True)
    try:
        await interaction.delete_original_response()
    except (discord.NotFound, discord.HTTPException):
        pass


ADMIN_USER_IDS = {
    int(part.strip())
    for part in env_str("ADMIN_USER_IDS", "").replace(" ", ",").split(",")
    if part.strip().isdigit()
}
_owner_id = None


async def _is_admin(interaction: discord.Interaction) -> bool:
    global _owner_id
    user = interaction.user
    if user.id in ADMIN_USER_IDS:
        return True
    guild = interaction.guild
    if guild is not None:
        if getattr(guild, "owner_id", None) == user.id:
            return True
        perms = getattr(user, "guild_permissions", None)
        if perms is not None and getattr(perms, "administrator", False):
            return True
    if _owner_id is None:
        try:
            _owner_id = (await bot.application_info()).owner.id
        except Exception as exc:
            print(f"[admin] could not fetch application info: {exc!r}")
            return False
    return user.id == _owner_id


async def _require_admin(interaction: discord.Interaction) -> bool:
    if await _is_admin(interaction):
        return True
    await interaction.response.send_message(
        embed=_notice_embed("Only admins can use this command."), ephemeral=True
    )
    return False


# READY

@bot.event
async def on_ready():
    player.set_bot(bot)
    try:
        song_management.maybe_purge_trash()
    except Exception as e:
        print(f"[trash] purge check failed: {e!r}")
    for guild in bot.guilds:
        bot.tree.copy_global_to(guild=guild)
        await bot.tree.sync(guild=guild)
    await player.restore(bot)
    try:
        await player.reconnect_voice(bot)
    except Exception as e:
        print(f"[persistence] voice reconnect failed: {e!r}")
    print(f"Logged in as {bot.user}")


@bot.event
async def on_disconnect():
    try:
        song_management.save_cache()
        player.save_state()
    except Exception as e:
        print(f"[persistence] disconnect save failed: {e!r}")


@bot.event
async def on_resumed():
    try:
        song_management.save_cache()
        player.save_state()
    except Exception as e:
        print(f"[persistence] resume save failed: {e!r}")
    try:
        await player.restore(bot)
    except Exception as e:
        print(f"[persistence] panel restore failed: {e!r}")
    try:
        await player.reconnect_voice(bot)
    except Exception as e:
        print(f"[persistence] voice reconnect failed: {e!r}")

# JOIN CALL

@bot.tree.command(name="join")
@discord.app_commands.describe(channel="Optional: a specific voice channel to join")
async def join(interaction: discord.Interaction, channel: discord.VoiceChannel = None):
    target = channel or getattr(interaction.user.voice, "channel", None)
    if target is None:
        await interaction.response.send_message(embed=_notice_embed(
            "You're not in a voice channel and none was specified."), ephemeral=True
        )
        return

    player.set_channel(interaction.channel)
    client = interaction.guild.voice_client
    if client:
        await client.move_to(target)
        player.set_voice_channel(target)
        await _ack_silently(interaction)
    else:
        await target.connect()
        player.set_voice_channel(target)
        await _ack_silently(interaction)
    player.schedule_panel_repost()


@bot.tree.command(name="play")
@discord.app_commands.describe(query="Queue/Play a Song or playlist URL or Youtube Song search")
async def play(interaction: discord.Interaction, query: str):
    if not interaction.user.voice or not interaction.user.voice.channel:
        await interaction.response.send_message(embed=_notice_embed("You are not in a voice channel. Please join one before queuing a song or playlist."), ephemeral=True)
        return

    player.set_channel(interaction.channel)
    player.last_user_id = interaction.user.id
    await interaction.response.send_message(embed=_notice_embed(
        f"Currently looking for `{query}`..."), ephemeral=True
    )
    msg = await interaction.original_response()

    voice_channel = interaction.user.voice.channel
    try:
        vc = await player.ensure_user_voice(interaction)
    except Exception as exc:
        await msg.edit(embed=_notice_embed(f"Couldn't join the voice channel: {exc}"))
        return
    if vc is None:
        await msg.edit(embed=_notice_embed("You are not in a voice channel."))
        return
    player.set_voice_channel(getattr(vc, "channel", None) or voice_channel)
    song_info = await song_management.add(query, requester_id=interaction.user.id)

    if song_info is None:
        await msg.edit(embed=_notice_embed(f"Couldn't find or access `{query}`."))
        return

    if song_info.get("search"):
        options = song_info.get("options") or []
        search_query = song_info.get("query", query)
        embed = player.build_search_embed(search_query, options)
        geo = bool(song_info.get("geo"))
        replacement = bool(song_info.get("replacement"))
        failed_search = bool(geo or replacement)
        if failed_search:
            embed.description = f"<@{interaction.user.id}>\n{embed.description}"
            embed.set_footer(
                text=(
                    "That video couldn't be played — auto-selecting the first "
                    f"result in {player.SINGLE_GEO_TIMEOUT}s. Use Skip to drop it."
                )
            )
        view = controls.SearchView(
            options,
            search_query,
            interaction.user.id,
            timeout=(player.SINGLE_GEO_TIMEOUT
                     if failed_search else controls.SEARCH_VIEW_TIMEOUT),
            auto_pick_on_timeout=failed_search,
            skip_label="Skip" if failed_search else "Cancel",
        )
        send_kwargs = {"embed": embed, "view": view}
        if failed_search:
            send_kwargs["allowed_mentions"] = discord.AllowedMentions(users=True, roles=False, everyone=False)
        try:
            message = await interaction.followup.send(**send_kwargs)
        except Exception as exc:
            await msg.edit(embed=_notice_embed(f"Couldn't show search results: {exc}"))
            return
        try:
            await interaction.delete_original_response()
        except (discord.NotFound, discord.HTTPException):
            pass
        view.message = message
        return

    if song_info.get("playlist"):
        playlist_name = song_info.get("playlist_name")
        count = song_info.get("count", 0)
        if count == 0:
            await msg.edit(embed=_notice_embed("That playlist has no downloadable songs."))
            return
        embed = player.build_playlist_embed(
            playlist_name, count, song_info.get("playlist_cover")
        )
        try:
            await interaction.followup.send(embed=embed)
        except Exception as exc:
            await msg.edit(embed=_notice_embed(f"Couldn't show playlist: {exc}"))
            return
        try:
            await interaction.delete_original_response()
        except (discord.NotFound, discord.HTTPException):
            pass

    else:
        name = song_info.get("song_name") or "Unknown title"
        artist = song_info.get("song_artist") or "Unknown artist"
        await msg.edit(embed=_notice_embed(f"Found `{name}` by `{artist}`"))

    if not (vc.is_playing() or vc.is_paused()):
        player.request_repost()
        await player.start_playback(vc)
    else:
        player.request_repost()
        await player.refresh_panel()


@bot.tree.command(name="queue")
async def queue(interaction: discord.Interaction):
    player.set_channel(interaction.channel)
    queue_list = song_management.get_queue()
    if not queue_list:
        remaining = await song_management.download_progress()
        if remaining:
            message = f"{remaining} song(s) are still downloading."
        elif remaining is not None:
            message = "Finishing downloads…"
        else:
            message = "The queue is empty."
        await interaction.response.send_message(embed=_notice_embed(message), ephemeral=True)
        return

    await _ack_silently(interaction)
    player.request_repost()
    await player.refresh_panel()


@bot.tree.command(name="pause")
async def pause(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if vc.is_playing():
        vc.pause()
        player.mark_pause()
        player.request_repost()
        await _ack_silently(interaction)
        await player.refresh_panel()
    else:
        await interaction.response.send_message(embed=_notice_embed(
            "Already paused or nothing playing."), ephemeral=True
        )

@bot.tree.command(name="resume")
async def resume(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if vc.is_paused():
        vc.resume()
        player.mark_resume()
        player.request_repost()
        await _ack_silently(interaction)
        await player.refresh_panel()
    else:
        await interaction.response.send_message(embed=_notice_embed(
            "Nothing was paused. No music in queue."), ephemeral=True
        )

@bot.tree.command(name="skip")
async def skip(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            await interaction.response.send_message(embed=_notice_embed(
                "A track change is already in progress."), ephemeral=True
            )
            return
        try:
            song = song_management.move_next()
            if song is None:
                await interaction.response.send_message(embed=_notice_embed("Nothing to skip."), ephemeral=True)
                return
            player.set_channel(interaction.channel)
            await _ack_silently(interaction)
            player.request_repost()
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, next=True):
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    player.request_repost()
    await _ack_silently(interaction)

@bot.tree.command(name="top")
async def top(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            await interaction.response.send_message(embed=_notice_embed(
                "A track change is already in progress."), ephemeral=True
            )
            return
        try:
            song = song_management.go_to_start()
            if song is None:
                await interaction.response.send_message(embed=_notice_embed("The queue is empty."), ephemeral=True)
                return
            player.set_channel(interaction.channel)
            await _ack_silently(interaction)
            player.request_repost()
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, start=True):
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    player.request_repost()
    await _ack_silently(interaction)

@bot.tree.command(name="bottom")
async def bottom(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            await interaction.response.send_message(embed=_notice_embed(
                "A track change is already in progress."), ephemeral=True
            )
            return
        try:
            song = song_management.go_to_end()
            if song is None:
                await interaction.response.send_message(embed=_notice_embed("The queue is empty."), ephemeral=True)
                return
            player.set_channel(interaction.channel)
            await _ack_silently(interaction)
            player.request_repost()
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, end=True):
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    player.request_repost()
    await _ack_silently(interaction)

@bot.tree.command(name="toggleloop")
async def toggleloop(interaction: discord.Interaction):
    player.toggle_loop()
    player.request_repost()
    await _ack_silently(interaction)
    await player.refresh_panel()

@bot.tree.command(name="skipto")
@discord.app_commands.describe(number="Song number to play, as shown in /queue")
async def skipto(interaction: discord.Interaction, number: int):
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    target = number - 1 - song_management.songs_played
    if not (0 <= target < len(song_management.songs_queue)):
        await interaction.response.send_message(embed=_notice_embed(
            f"No song number {number} in the queue (has {len(song_management.songs_queue)} song(s))."),
            ephemeral=True,
        )
        return
    vc = interaction.guild.voice_client
    if vc is not None and (vc.is_playing() or vc.is_paused()):
        if vc.is_paused():
            vc.resume()
        if not player.begin_seek(vc, target=target):
            await interaction.response.send_message(embed=_notice_embed(
                "A track change is already in progress."), ephemeral=True
            )
            return
        player.request_repost()
        await _ack_silently(interaction)
        return
    user_channel = getattr(getattr(interaction.user, "voice", None), "channel", None)
    if not player.voice_client_connected(vc) and user_channel is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if not player.begin_direct_transition():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    try:
        await _ack_silently(interaction)
        try:
            vc = await player.ensure_user_voice(interaction)
        except Exception as exc:
            print(f"[player] could not join voice channel: {exc!r}")
            return
        if vc is None:
            return
        song_management.go_to(target)
        player.set_channel(interaction.channel)
        player.request_repost()
        await player.start_playback(vc, internal=True)
    finally:
        player.end_direct_transition()

@bot.tree.command(name="removesong")
@discord.app_commands.describe(
    number="Song number to remove, as shown in /queue (leave empty for the current song)",
    last="Optional ending song number to remove a range (inclusive)",
)
async def removesong(interaction: discord.Interaction, number: int = None, last: int = None):
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    if number is None:
        if last is not None:
            await interaction.response.send_message(embed=_notice_embed(
                "Provide a starting song number to remove a range."), ephemeral=True
            )
            return
        start_index = song_management.current_song
        end_index = start_index
    else:
        start_index = number - 1 - song_management.songs_played
        end_index = start_index if last is None else last - 1 - song_management.songs_played

    if end_index < start_index:
        await interaction.response.send_message(embed=_notice_embed(
            "The ending song number must be greater than or equal to the starting song number."),
            ephemeral=True,
        )
        return

    was_current = start_index <= song_management.current_song <= end_index
    removed = song_management.remove_songs(start_index, end_index)
    if not removed:
        if number is None:
            await interaction.response.send_message(embed=_notice_embed("There are no songs to remove."), ephemeral=True)
        else:
            await interaction.response.send_message(embed=_notice_embed(
                f"No song number {number} in the queue (has {len(song_management.songs_queue)} song(s))."),
                ephemeral=True,
            )
        return
    vc = interaction.guild.voice_client
    if was_current and vc is not None and (vc.is_playing() or vc.is_paused()):
        if vc.is_paused():
            vc.resume()
        player.request_repost()
        next_song = song_management.get_song()
        if next_song is not None:
            player.begin_seek(vc, target=song_management.current_song)
        else:
            player.begin_seek(vc)
        await _ack_silently(interaction)
    else:
        player.request_repost()
        await _ack_silently(interaction)
        await player.refresh_panel()

@bot.tree.command(name="removeall")
async def removeall(interaction: discord.Interaction):
    if not player.begin_direct_transition():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    try:
        queue_count = len(song_management.songs_queue)
        pending = song_management.pending_count()
        if queue_count == 0 and pending == 0:
            await interaction.response.send_message(embed=_notice_embed("The queue is already empty."), ephemeral=True)
            return
        await _ack_silently(interaction)
        song_management.clear_queue()
        player.cancel_announcements()
        player.reset_seek()
        vc = interaction.guild.voice_client
        if vc is not None and (vc.is_playing() or vc.is_paused()):
            vc.stop()
        await player.remove_panel()
        await player.clear_download_panel()
    finally:
        player.end_direct_transition()


@bot.tree.command(name="interjectdownloads")
async def interjectdownloads(interaction: discord.Interaction):
    result = await song_management.interject_downloads()
    stopped = result.get("stopped", 0)
    finishing = result.get("finishing", 0)
    stopped_batches = result.get("stopped_batches", 0)
    if stopped == 0 and finishing == 0 and stopped_batches == 0:
        message = "No downloads are pending."
    elif finishing > 0:
        message = (
            f"Stopping remaining downloads. Finishing {finishing} active "
            f"download{'s' if finishing != 1 else ''} first"
            + (
                f"; {stopped} queued download{'s' if stopped != 1 else ''} cancelled."
                if stopped
                else "."
            )
        )
    elif stopped > 0:
        message = f"Stopped {stopped} queued download{'s' if stopped != 1 else ''}."
    else:
        message = f"Stopped {stopped_batches} download batch{'es' if stopped_batches != 1 else ''}."
    await interaction.response.send_message(embed=_notice_embed(message), ephemeral=True)


def _id_chain_chunks(chain, limit=1900):
    chunks = []
    current = ""
    for video_id in chain.split(","):
        candidate = video_id if not current else f"{current},{video_id}"
        if len(candidate) > limit and current:
            chunks.append(current)
            current = video_id
        else:
            current = candidate
    if current:
        chunks.append(current)
    return chunks


@bot.tree.command(name="exportqueue")
async def exportqueue(interaction: discord.Interaction):
    chain = song_management.export_queue_ids()
    if not chain:
        await interaction.response.send_message(
            embed=_notice_embed("The queue is empty."), ephemeral=True
        )
        return
    chunks = _id_chain_chunks(chain)
    await interaction.response.send_message(content=chunks[0], ephemeral=True)
    for chunk in chunks[1:]:
        await interaction.followup.send(content=chunk, ephemeral=True)


@bot.tree.command(name="importqueue")
@discord.app_commands.describe(
    ids="Comma-separated YouTube video IDs (for example from /exportqueue)",
    append="Add to the end of the queue instead of replacing the whole queue",
)
async def importqueue(interaction: discord.Interaction, ids: str, append: bool = False):
    parsed = song_management.parse_id_chain(ids)
    if not parsed:
        await interaction.response.send_message(
            embed=_notice_embed("No valid YouTube video IDs found."), ephemeral=True
        )
        return
    if append:
        await interaction.response.defer(ephemeral=True)
        result = await song_management.import_playlist_ids(
            parsed, requester_id=interaction.user.id, title="Imported playlist",
            append=True,
        )
        if result is None:
            await interaction.followup.send(
                embed=_notice_embed("Couldn't queue that playlist."), ephemeral=True
            )
            return
        await interaction.followup.send(embed=_notice_embed(
            f"Adding {len(parsed)} song(s) to the queue. They join as they finish downloading."
        ), ephemeral=True)
        return
    if not player.begin_direct_transition():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    try:
        await interaction.response.defer(ephemeral=True)
        player.cancel_announcements()
        player.reset_seek()
        vc = interaction.guild.voice_client if interaction.guild else None
        if vc is not None and (vc.is_playing() or vc.is_paused()):
            vc.stop()
        await player.remove_panel()
        song_management.clear_queue()
        await player.clear_download_panel()
    finally:
        player.end_direct_transition()
    result = await song_management.import_playlist_ids(
        parsed, requester_id=interaction.user.id, title="Imported playlist",
        append=True,
    )
    if result is None:
        await interaction.followup.send(
            embed=_notice_embed("Couldn't queue that playlist."), ephemeral=True
        )
        return
    await interaction.followup.send(embed=_notice_embed(
        f"Importing {len(parsed)} song(s) into the queue. They join as they finish downloading."
    ), ephemeral=True)

_REFRESH_PROGRESS_INTERVAL = 1.0


def _refresh_progress_bar(done, total):
    ratio = (done / total) if total else 1.0
    ratio = max(0.0, min(1.0, ratio))
    filled = round(ratio * 10)
    return player.UNIT * filled + player.EMPTY * (10 - filled)


def _refresh_progress_text(stats, total):
    done = stats.get("completed", 0)
    percentage = int((done / total) * 100) if total else 100
    bar = _refresh_progress_bar(done, total)
    return f"Refreshing lyrics… {done}/{total}\n{bar} {percentage}%"


@bot.tree.command(name="refreshlyrics")
async def refreshlyrics(interaction: discord.Interaction):
    if not await _require_admin(interaction):
        return
    songs_by_id = {}
    for song in list(song_management.songs_queue):
        song_id = song.get("song_id")
        if song_id and song_id not in songs_by_id:
            songs_by_id[song_id] = dict(song)
    if not songs_by_id:
        await interaction.response.send_message(embed=_notice_embed("The queue is empty."), ephemeral=True)
        return
    total = len(songs_by_id)
    await interaction.response.defer(ephemeral=True)
    stats = {
        "completed": 0,
        "ready": 0,
        "instrumental": 0,
        "unavailable": 0,
        "failed": 0,
    }
    progress_message = await interaction.followup.send(embed=_notice_embed(
        _refresh_progress_text(stats, total)), ephemeral=True
    )
    state_lock = asyncio.Lock()
    edit_lock = asyncio.Lock()
    last_edit = 0.0
    semaphore = asyncio.Semaphore(3)
    current_song = song_management.get_song()
    current_id = current_song.get("song_id") if current_song else None

    async def refresh_one(song_id, song):
        nonlocal last_edit
        async with semaphore:
            try:
                result = await lyrics.refresh_lyrics_async(song)
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                print(f"[lyrics] refresh task failed: {exc!r}")
                result = lyrics.unavailable_result(error=True)
        if getattr(result, "error", False):
            category = "failed"
        elif result.status == "ready":
            category = "ready"
        elif result.status == "instrumental":
            category = "instrumental"
        else:
            category = "unavailable"
        update_text = None
        async with state_lock:
            stats["completed"] += 1
            stats[category] += 1
            now = time.monotonic()
            if (stats["completed"] < total
                    and now - last_edit >= _REFRESH_PROGRESS_INTERVAL):
                last_edit = now
                update_text = _refresh_progress_text(stats, total)
        if update_text is not None:
            async with edit_lock:
                try:
                    await progress_message.edit(embed=_notice_embed(update_text))
                except (discord.NotFound, discord.HTTPException):
                    pass
        return song_id, result

    results = await asyncio.gather(
        *(refresh_one(song_id, song) for song_id, song in songs_by_id.items()),
        return_exceptions=True,
    )
    current_result = None
    for item in results:
        if isinstance(item, BaseException):
            stats["failed"] += 1
            stats["completed"] = min(total, stats["completed"] + 1)
            continue
        song_id, result = item
        if song_id == current_id and not getattr(result, "error", False):
            current_result = result
    if current_result is not None and current_id:
        await player.apply_refreshed_lyrics(current_id, current_result)
    summary = f"Refreshed lyrics for {total} song(s): {stats['ready']} synced"
    if stats["instrumental"]:
        summary += f", {stats['instrumental']} instrumental"
    if stats["unavailable"]:
        summary += f", {stats['unavailable']} unavailable"
    if stats["failed"]:
        summary += f", {stats['failed']} failed"
    summary += "."
    final_text = f"{_refresh_progress_bar(total, total)} 100%\n{summary}"
    try:
        await progress_message.edit(embed=_notice_embed(final_text, color=discord.Color.green()))
    except (discord.NotFound, discord.HTTPException):
        await interaction.followup.send(embed=_notice_embed(final_text, color=discord.Color.green()), ephemeral=True)


@bot.tree.command(name="reloadcommands")
async def reloadcommands(interaction: discord.Interaction):
    if not await _require_admin(interaction):
        return
    await interaction.response.defer(ephemeral=True)
    app_id = bot.application_id
    await bot.http.bulk_upsert_global_commands(app_id, payload=[])
    for guild in bot.guilds:
        await bot.http.bulk_upsert_guild_commands(app_id, guild.id, payload=[])
        bot.tree.copy_global_to(guild=guild)
        await bot.tree.sync(guild=guild)
    await interaction.followup.send(embed=_notice_embed("All commands wiped and re-synced."), ephemeral=True)
    player.schedule_panel_repost()

@bot.tree.command(name="resyncmetadata")
async def resyncmetadata(interaction: discord.Interaction):
    if not await _require_admin(interaction):
        return
    unique_ids = {
        song.get("song_id") or song_id
        for song, song_id in zip(song_management.songs_queue, song_management.id_queue)
        if song.get("song_id") or song_id
    }
    if not unique_ids:
        await interaction.response.send_message(
            embed=_notice_embed("The queue is empty."), ephemeral=True
        )
        return
    await interaction.response.send_message(embed=_notice_embed(
        f"Resyncing metadata for {len(unique_ids)} song(s)…"), ephemeral=True)
    try:
        total, updated, failed = await song_management.resync_metadata()
    except Exception as exc:
        print(f"[metadata] resync failed: {exc!r}")
        return
    print(f"[metadata] resynced {updated}/{total} song(s), {failed} failed")
    if updated and player.channel is not None:
        try:
            await player.refresh_panel()
        except Exception as exc:
            print(f"[player] panel refresh after metadata resync failed: {exc!r}")


@bot.tree.command(name="previous")
async def previous(interaction: discord.Interaction):
    vc = interaction.guild.voice_client
    if vc is None:
        await interaction.response.send_message(embed=_notice_embed(NOT_IN_VC), ephemeral=True)
        return
    if player.is_transitioning():
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    if not (vc.is_playing() or vc.is_paused()):
        if not player.begin_direct_transition():
            await interaction.response.send_message(embed=_notice_embed(
                "A track change is already in progress."), ephemeral=True
            )
            return
        try:
            song = song_management.move_previous()
            if song is None:
                await interaction.response.send_message(embed=_notice_embed(
                    "No previous song to go back to."), ephemeral=True
                )
                return
            player.set_channel(interaction.channel)
            await _ack_silently(interaction)
            player.request_repost()
            await player.start_playback(vc, internal=True)
        finally:
            player.end_direct_transition()
        return
    if song_management.current_song == 0:
        await interaction.response.send_message(embed=_notice_embed("No previous song to go back to."), ephemeral=True)
        return
    if vc.is_paused():
        vc.resume()
    if not player.begin_seek(vc, previous=True):
        await interaction.response.send_message(embed=_notice_embed(
            "A track change is already in progress."), ephemeral=True
        )
        return
    player.request_repost()
    await _ack_silently(interaction)

async def _setup_hook():
    player.set_bot(bot)
    try:
        await api.start(bot)
    except Exception as e:
        print(f"[api] failed to start local API: {e!r}")


bot.setup_hook = _setup_hook

_original_close = bot.close


async def _close_with_api():
    try:
        await api.stop()
    except Exception as e:
        print(f"[api] shutdown failed: {e!r}")
    await _original_close()


bot.close = _close_with_api


def run():
    check_voice_environment()
    try:
        bot.run(TOKEN)
    finally:
        player.save_state()
        song_management.save_cache()

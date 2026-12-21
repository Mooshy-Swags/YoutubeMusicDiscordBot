import discord

from . import song_management
from .config import env_int

SEARCH_VIEW_TIMEOUT = env_int("SEARCH_VIEW_TIMEOUT", 300, 5)
QUEUE_PAGE_WINDOW = env_int("QUEUE_PAGE_WINDOW", 5, 1, 5)
if QUEUE_PAGE_WINDOW % 2 == 0:
    QUEUE_PAGE_WINDOW -= 1


class ControlView(discord.ui.View):
    def __init__(self):
        super().__init__(timeout=None)
        for child in self.children:
            if not isinstance(child, discord.ui.Button):
                continue
            if child.custom_id == "loop":
                if player.loop_mode == player.LOOP_PLAYLIST:
                    child.emoji = "🔁"
                    child.style = discord.ButtonStyle.primary
                elif player.loop_mode == player.LOOP_SINGLE:
                    child.emoji = "🔂"
                    child.style = discord.ButtonStyle.primary
                else:
                    child.emoji = "🔁"
                    child.style = discord.ButtonStyle.secondary
            elif child.custom_id == "toggle":
                if player.paused_at is not None:
                    child.emoji = "▶"
                elif player.play_started is not None:
                    child.emoji = "⏸"
            elif child.custom_id == "lyrics":
                child.style = (discord.ButtonStyle.primary
                               if player.lyrics_enabled
                               else discord.ButtonStyle.secondary)
            elif child.custom_id == "translation":
                child.style = (discord.ButtonStyle.primary
                               if player.translation_enabled
                               else discord.ButtonStyle.secondary)

    @discord.ui.button(emoji="⏮", custom_id="previous", style=discord.ButtonStyle.secondary)
    async def previous(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        if song_management.current_song == 0:
            return
        if player.is_transitioning():
            return
        if vc.is_paused():
            vc.resume()
        player.begin_seek(vc, previous=True)

    @discord.ui.button(emoji="⏪", custom_id="seek_back", style=discord.ButtonStyle.secondary)
    async def seek_back(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        player.request_relative_seek(vc, -player.SEEK_STEP)

    @discord.ui.button(emoji="⏯", custom_id="toggle", style=discord.ButtonStyle.primary)
    async def toggle(self, interaction: discord.Interaction, button: discord.ui.Button):
        vc = interaction.guild.voice_client
        if vc is None:
            if not interaction.user.voice or not interaction.user.voice.channel:
                await interaction.response.defer()
                return
            await interaction.response.defer()
            vc = await interaction.user.voice.channel.connect()
            player.set_voice_channel(interaction.user.voice.channel)
            if not player.begin_direct_transition():
                return
            try:
                if song_management.get_song() is None:
                    if song_management.go_to_start() is None:
                        return
                player.set_channel(interaction.channel)
                await player.start_playback(vc, internal=True)
            finally:
                player.end_direct_transition()
            return
        if player.is_transitioning():
            await interaction.response.defer()
            return
        if vc.is_paused():
            vc.resume()
            player.mark_resume()
            button.emoji = "⏸"
        elif vc.is_playing():
            vc.pause()
            player.mark_pause()
            button.emoji = "▶"
        else:
            if not player.voice_client_connected(vc):
                try:
                    vc = await player.ensure_user_voice(interaction)
                except Exception:
                    vc = None
                if vc is None:
                    await interaction.response.defer()
                    return
            if not player.begin_direct_transition():
                await interaction.response.defer()
                return
            try:
                if song_management.get_song() is None:
                    if song_management.go_to_start() is None:
                        await interaction.response.defer()
                        return
                await interaction.response.defer()
                player.set_channel(interaction.channel)
                await player.start_playback(vc, internal=True)
            finally:
                player.end_direct_transition()
            return
        await interaction.response.edit_message(view=self)

    @discord.ui.button(emoji="⏩", custom_id="seek_forward", style=discord.ButtonStyle.secondary)
    async def seek_forward(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        player.request_relative_seek(vc, player.SEEK_STEP)

    @discord.ui.button(emoji="⏭", custom_id="skip", style=discord.ButtonStyle.secondary)
    async def skip(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        if player.is_transitioning():
            return
        if vc.is_paused():
            vc.resume()
        player.begin_seek(vc, next=True)

    @discord.ui.button(emoji="🔁", custom_id="loop", style=discord.ButtonStyle.secondary)
    async def loop(self, interaction: discord.Interaction, button: discord.ui.Button):
        loop_state = player.toggle_loop()
        if loop_state == player.LOOP_NONE:
            button.emoji = "🔁"
            button.style = discord.ButtonStyle.secondary
        elif loop_state == player.LOOP_PLAYLIST:
            button.emoji = "🔁"
            button.style = discord.ButtonStyle.primary
        else:
            button.emoji = "🔂"
            button.style = discord.ButtonStyle.primary
        await interaction.response.edit_message(view=self)

    @discord.ui.button(emoji="📜", custom_id="lyrics", style=discord.ButtonStyle.secondary)
    async def lyrics(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        await player.toggle_lyrics()
        await player.refresh_panel()

    @discord.ui.button(emoji="🌐", custom_id="translation", style=discord.ButtonStyle.secondary)
    async def translation(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        player.toggle_translation()
        await player.refresh_panel()


class SearchView(discord.ui.View):
    """Numbered buttons for search results; the chosen song is queued and downloaded."""

    def __init__(self, options, query, user_id, timeout=SEARCH_VIEW_TIMEOUT,
                 auto_pick_on_timeout=False, selection_future=None,
                 skip_label="Cancel"):
        super().__init__(timeout=timeout)
        self.options = options
        self.query = query
        self.user_id = user_id
        self.auto_pick_on_timeout = auto_pick_on_timeout
        self.selection_future = selection_future
        self._picked = False
        self.message = None
        self.buttons = []
        # Search results are limited to five; reserve room for a Skip/Cancel
        # button within Discord's five-row limit.
        for index in range(min(len(options), 24)):
            button = discord.ui.Button(
                label=str(index + 1),
                style=discord.ButtonStyle.secondary,
                custom_id=f"search_pick_{index}",
                row=index // 5,
            )
            button.callback = self._make_pick_callback(index)
            self.buttons.append(button)
            self.add_item(button)
        self.skip_button = discord.ui.Button(
            label=skip_label,
            style=discord.ButtonStyle.secondary,
            custom_id="search_skip",
            row=min(4, len(self.buttons) // 5),
        )
        self.skip_button.callback = self._skip_callback
        self.add_item(self.skip_button)

    def _make_pick_callback(self, index):
        async def callback(interaction: discord.Interaction):
            await self._pick(interaction, index)
        return callback

    async def _skip_callback(self, interaction: discord.Interaction):
        await interaction.response.defer()
        if self._picked:
            return
        self._picked = True
        for button in self.buttons:
            button.disabled = True
        if self.skip_button is not None:
            self.skip_button.disabled = True
        skipped = self.selection_future is not None
        if skipped and not self.selection_future.done():
            self.selection_future.set_result(None)
        embed = discord.Embed(
            title="Skipped" if skipped else "Cancelled",
            description="Skipped this song." if skipped else "Prompt cancelled.",
            color=discord.Color.dark_grey(),
        )
        await self._edit_result(embed, interaction)

    async def interaction_check(self, interaction: discord.Interaction):
        if self.user_id is not None and interaction.user.id != self.user_id:
            await interaction.response.defer()
            return False
        return True

    async def _edit_result(self, embed, interaction=None):
        if interaction is not None:
            try:
                await interaction.edit_original_response(embed=embed, view=None)
            except (discord.NotFound, discord.HTTPException):
                pass
            return
        if self.message is None:
            return
        try:
            await self.message.edit(embed=embed, view=None)
        except (discord.NotFound, discord.HTTPException):
            pass

    async def _pick(self, interaction: discord.Interaction, index: int):
        await interaction.response.defer()
        await self._choose(index, interaction)

    async def _choose(self, index, interaction=None):
        if self._picked or not (0 <= index < len(self.options)):
            return
        self._picked = True
        for button in self.buttons:
            button.disabled = True
        if self.skip_button is not None:
            self.skip_button.disabled = True
        option = self.options[index]
        name = player.clip_text(option.get("song_name") or "Unknown title", 80)
        embed = player.build_selected_embed(option)
        await self._edit_result(embed, interaction)
        if self.selection_future is not None:
            if not self.selection_future.done():
                self.selection_future.set_result(option)
            return
        result = await song_management.add_selection(
            option, requester_id=self.user_id
        )
        if result is None:
            failed = discord.Embed(
                title="Selected",
                description=f"**{name}** — couldn't download.",
                color=discord.Color.red(),
            )
            failed.set_footer(text="Skipped.")
            await self._edit_result(failed, interaction)
            return
        if result.get("search"):
            await self._show_alternatives(interaction, result)

    async def _show_alternatives(self, interaction, result):
        options = result.get("options") or []
        if not options:
            return
        query = result.get("query") or ""
        embed = player.build_search_embed(query, options)
        if self.user_id:
            embed.description = f"<@{self.user_id}>\n{embed.description}"
        embed.set_footer(text="That video couldn't be played — pick another upload.")
        view = SearchView(options, query, self.user_id, skip_label="Cancel")
        if interaction is not None:
            try:
                await interaction.edit_original_response(embed=embed, view=view)
            except (discord.NotFound, discord.HTTPException):
                return
            view.message = interaction.message
        else:
            if self.message is None:
                return
            try:
                await self.message.edit(embed=embed, view=view)
            except (discord.NotFound, discord.HTTPException):
                return
            view.message = self.message

    async def on_timeout(self):
        if self._picked:
            return
        if self.auto_pick_on_timeout and self.options:
            await self._choose(0)
            return
        if self.message is None:
            return
        try:
            await self.message.edit(view=None)
        except (discord.NotFound, discord.HTTPException):
            pass


class QueueView(discord.ui.View):
    """Song picker plus a five-button page selector."""

    def __init__(self, page):
        super().__init__(timeout=None)
        pages = song_management.page_count()
        self.page = max(0, min(page, pages - 1))
        start = self.page * song_management.MAX_DISPLAY
        songs = song_management.get_queue(self.page)

        if songs:
            options = []
            for offset, song in enumerate(songs):
                index = start + offset
                number = song_management.songs_played + index + 1
                name = player.clip_text(song.get("song_name") or "Unknown title", 80)
                artist = player.clip_text(song.get("song_artist") or "Unknown artist", 80)
                duration = song.get("song_duration")
                length = player.format_time(duration) if duration else "?:??"
                options.append(discord.SelectOption(
                    label=f"{number}. {name}",
                    description=player.clip_text(f"{artist} \u2022 {length}", 100),
                    value=str(index),
                ))
            select = discord.ui.Select(
                placeholder="Select a song to play",
                options=options,
                custom_id="queue_play_select",
            )
            select.callback = self._play_selected
            self.select = select
            self.add_item(select)

        # The viewed page sits on the middle button; missing pages show a
        # disabled "-" button. Green marks the page with the playing song,
        # blue marks other existing pages.
        current_page = -1
        if player._voice_is_active() and 0 <= song_management.current_song < len(song_management.songs_queue):
            current_page = song_management.current_song // song_management.MAX_DISPLAY
        radius = (QUEUE_PAGE_WINDOW - 1) // 2
        for offset in range(-radius, radius + 1):
            target = self.page + offset
            exists = 0 <= target < pages
            if exists:
                style = (discord.ButtonStyle.success
                         if target == current_page
                         else discord.ButtonStyle.primary)
            else:
                style = discord.ButtonStyle.secondary
            button = discord.ui.Button(
                label=str(target + 1) if exists else "-",
                style=style,
                custom_id=f"queue_page_{offset}",
                disabled=not exists,
            )
            if exists:
                button.callback = self._make_page_callback(target)
            self.add_item(button)

    def _make_page_callback(self, target):
        async def callback(interaction: discord.Interaction):
            page = max(0, min(target, song_management.page_count() - 1))
            player.set_queue_page(page)
            await interaction.response.edit_message(
                embed=player.build_queue_embed(page),
                view=QueueView(page),
            )
        return callback

    async def _play_selected(self, interaction: discord.Interaction):
        await interaction.response.defer()
        value = self.select.values[0] if self.select.values else None
        try:
            index = int(value)
        except (TypeError, ValueError):
            index = -1
        if not (0 <= index < len(song_management.songs_queue)):
            return
        vc = interaction.guild.voice_client
        user_channel = getattr(getattr(interaction.user, "voice", None), "channel", None)
        if not player.voice_client_connected(vc) and user_channel is None:
            return
        try:
            try:
                vc = await player.ensure_user_voice(interaction)
            except Exception as exc:
                print(f"[player] could not join voice channel: {exc!r}")
                return
            if vc is None:
                return
            if not (0 <= index < len(song_management.songs_queue)):
                return
            player.set_channel(interaction.channel)
            if player.is_transitioning():
                return
            if vc.is_playing() or vc.is_paused():
                if vc.is_paused():
                    vc.resume()
                player.request_repost()
                player.begin_seek(vc, target=index)
            else:
                if not player.begin_direct_transition():
                    return
                try:
                    song_management.go_to(index)
                    player.request_repost()
                    await player.start_playback(vc, internal=True)
                finally:
                    player.end_direct_transition()
        except Exception as exc:
            print(f"[player] could not start selected song: {exc!r}")


# Imported last so the player <-> controls cycle works regardless of which
# module is imported first.
from . import player  # noqa: E402
import discord

from . import player, song_management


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

    @discord.ui.button(emoji="⏮", custom_id="to_start", style=discord.ButtonStyle.secondary)
    async def to_start(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        player.seek_start = True
        if vc.is_paused():
            vc.resume()
        vc.stop()

    @discord.ui.button(emoji="⏪", custom_id="previous", style=discord.ButtonStyle.secondary)
    async def previous(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        if song_management.current_song == 0:
            return
        player.seek_previous = True
        if vc.is_paused():
            vc.resume()
        vc.stop()

    @discord.ui.button(emoji="⏯", custom_id="toggle", style=discord.ButtonStyle.primary)
    async def toggle(self, interaction: discord.Interaction, button: discord.ui.Button):
        vc = interaction.guild.voice_client
        if vc is None:
            if not interaction.user.voice or not interaction.user.voice.channel:
                await interaction.response.defer()
                return
            await interaction.response.defer()
            vc = await interaction.user.voice.channel.connect()
            if song_management.get_song() is None:
                if song_management.go_to_start() is None:
                    return
            player.set_channel(interaction.channel)
            await player.start_playback(vc)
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
            if song_management.get_song() is None:
                if song_management.go_to_start() is None:
                    await interaction.response.defer()
                    return
            await interaction.response.defer()
            player.set_channel(interaction.channel)
            await player.start_playback(vc)
            return
        await interaction.response.edit_message(view=self)

    @discord.ui.button(emoji="⏩", custom_id="skip", style=discord.ButtonStyle.secondary)
    async def skip(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        if vc.is_paused():
            vc.resume()
        player.seek_next = True
        vc.stop()

    @discord.ui.button(emoji="⏭", custom_id="to_end", style=discord.ButtonStyle.secondary)
    async def to_end(self, interaction: discord.Interaction, button: discord.ui.Button):
        await interaction.response.defer()
        vc = interaction.guild.voice_client
        if vc is None or not (vc.is_playing() or vc.is_paused()):
            return
        player.seek_end = True
        if vc.is_paused():
            vc.resume()
        vc.stop()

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


class SearchView(discord.ui.View):
    """Menu of search results; the chosen song is queued and downloaded."""

    def __init__(self, options, query, user_id, timeout=300):
        super().__init__(timeout=timeout)
        self.options = options
        self.query = query
        self.user_id = user_id
        self.message = None
        select = discord.ui.Select(
            placeholder="Choose a song to download",
            options=[
                discord.SelectOption(
                    label=player.clip_text(option.get("song_name") or "Unknown title", 100),
                    description=player.clip_text(
                        f"{option.get('song_artist') or 'Unknown artist'} • "
                        f"{player.format_time(option['song_duration']) if option.get('song_duration') else '?:??'}",
                        100,
                    ),
                    value=str(i),
                )
                for i, option in enumerate(options)
            ],
        )
        select.callback = self.pick
        self.select = select
        self.add_item(select)

    async def interaction_check(self, interaction: discord.Interaction):
        if self.user_id is not None and interaction.user.id != self.user_id:
            await interaction.response.send_message(
                "Only the person who ran /play can pick a result.", ephemeral=True
            )
            return False
        return True

    async def pick(self, interaction: discord.Interaction):
        await interaction.response.defer()
        self.select.disabled = True
        index = int(self.select.values[0])
        option = self.options[index]
        name = player.clip_text(option.get("song_name") or "Unknown title", 80)
        embed = player.build_search_embed(self.query, self.options)
        embed.set_footer(text=f"Selected “{name}” — downloading…")
        try:
            await interaction.edit_original_response(embed=embed, view=None)
        except (discord.NotFound, discord.HTTPException):
            pass
        result = await song_management.add_selection(option)
        if result is None:
            try:
                await interaction.followup.send(
                    f"Couldn't download `{name}` — skipped.", ephemeral=True
                )
            except discord.HTTPException:
                pass
            return
        if result.get("search"):
            await self._show_alternatives(interaction, result)

    async def _show_alternatives(self, interaction, result):
        options = result.get("options") or []
        if not options:
            return
        query = result.get("query") or ""
        embed = player.build_search_embed(query, options)
        embed.set_footer(text="That video is geo-blocked — pick another upload.")
        view = SearchView(options, query, self.user_id)
        try:
            await interaction.edit_original_response(embed=embed, view=view)
        except (discord.NotFound, discord.HTTPException):
            return
        view.message = interaction.message

    async def on_timeout(self):
        if self.message is None:
            return
        try:
            await self.message.edit(view=None)
        except (discord.NotFound, discord.HTTPException):
            pass


class QueueView(discord.ui.View):
    def __init__(self, page):
        super().__init__(timeout=None)
        self.page = page
        total = song_management.page_count()
        current_page = song_management.current_song // song_management.MAX_DISPLAY
        for child in self.children:
            if not isinstance(child, discord.ui.Button):
                continue
            if child.custom_id == "queue_prev":
                if page == 0:
                    child.disabled = True
                    child.style = discord.ButtonStyle.secondary
                elif current_page < page:
                    child.style = discord.ButtonStyle.success
                else:
                    child.style = discord.ButtonStyle.primary
            elif child.custom_id == "queue_next":
                if page >= total - 1:
                    child.disabled = True
                    child.style = discord.ButtonStyle.secondary
                elif current_page > page:
                    child.style = discord.ButtonStyle.success
                else:
                    child.style = discord.ButtonStyle.primary

    @discord.ui.button(label="\u25c0", custom_id="queue_prev", style=discord.ButtonStyle.secondary)
    async def queue_prev(self, interaction: discord.Interaction, button: discord.ui.Button):
        page = max(0, self.page - 1)
        player.set_queue_page(page)
        await interaction.response.edit_message(
            embed=player.build_queue_embed(page),
            view=QueueView(page),
        )

    @discord.ui.button(label="\u25b6", custom_id="queue_next", style=discord.ButtonStyle.secondary)
    async def queue_next(self, interaction: discord.Interaction, button: discord.ui.Button):
        page = min(song_management.page_count() - 1, self.page + 1)
        player.set_queue_page(page)
        await interaction.response.edit_message(
            embed=player.build_queue_embed(page),
            view=QueueView(page),
        )
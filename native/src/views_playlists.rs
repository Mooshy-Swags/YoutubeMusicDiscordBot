use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Layout, Margin, RichText, Sense, Stroke, Ui,
    vec2,
};

use crate::app::{
    App, IdImportTarget, ModalState, PlaylistOrderDragState, PlaylistSongDragState,
};
use crate::config::{Playlist, PlaylistSong};
use crate::events::{ApiTag, ToastLevel};
use crate::widgets::{
    self, BORDER, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button, text_input,
};

impl App {
    pub(crate) fn unique_playlist_name(&self, base: &str) -> String {
        if !self
            .playlists
            .playlists
            .iter()
            .any(|playlist| playlist.name == base)
        {
            return base.to_string();
        }
        let mut index = 2;
        loop {
            let candidate = format!("{base} {index}");
            if !self
                .playlists
                .playlists
                .iter()
                .any(|playlist| playlist.name == candidate)
            {
                return candidate;
            }
            index += 1;
        }
    }

    pub(crate) fn draw_playlists_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        if self
            .selected_playlist
            .as_ref()
            .is_none_or(|id| self.playlists.find(id).is_none())
        {
            self.selected_playlist = self
                .playlists
                .playlists
                .first()
                .map(|playlist| playlist.id.clone());
        }
        let width = ui.available_width();
        let column_height = if self.page_scroll {
            0.0
        } else {
            (ui.available_height() - 16.0).max(180.0)
        };
        if width >= 820.0 {
            let sidebar_width = 286.0;
            let gap = 16.0;
            let detail_width = (width - sidebar_width - gap).max(320.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(sidebar_width, column_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_playlist_sidebar(ui, ctx, column_height);
                    },
                );
                ui.add_space(gap);
                ui.allocate_ui_with_layout(
                    vec2(detail_width, column_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_playlist_detail(ui, ctx, column_height);
                    },
                );
            });
        } else if self.page_scroll {
            self.draw_playlist_sidebar(ui, ctx, 0.0);
            ui.add_space(12.0);
            self.draw_playlist_detail(ui, ctx, 0.0);
        } else {
            // Narrow windows stack the two cards; scroll them internally so
            // the Playlists tab never overflows as the window is resized.
            egui::ScrollArea::vertical()
                .id_salt("playlists-stacked-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.draw_playlist_sidebar(ui, ctx, 0.0);
                    ui.add_space(12.0);
                    self.draw_playlist_detail(ui, ctx, 0.0);
                    ui.add_space(16.0);
                });
        }
    }

    fn draw_playlist_sidebar(&mut self, ui: &mut Ui, ctx: &Context, card_height: f32) {
        let width = ui.available_width();
        let mut ghost: Option<Playlist> = None;
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width().max(240.0).min(width));
            if card_height > 0.0 {
                let inner_height = (card_height - 40.0).max(160.0);
                ui.set_min_height(inner_height);
                ui.set_max_height(inner_height);
            }
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                widgets::paint_icon(ui.painter(), rect, Icon::Playlist, TEXT);
                ui.label(
                    RichText::new("Playlists")
                        .size(18.0)
                        .strong()
                        .variation("wght", 700.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(self.playlists.playlists.len().to_string())
                            .size(11.5)
                            .color(MUTED_2),
                    );
                });
            });
            ui.add_space(4.0);
            if widgets::full_width_button(ui, "+ New playlist", ButtonStyle::Primary, true)
                .clicked()
            {
                self.modal = ModalState::NewPlaylist {
                    name: String::new(),
                    error: None,
                };
                self.playlist_delete_confirm_until = None;
            }
            ui.add_space(2.0);
            if self.playlist_fetch_busy || self.import_ids_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(if self.playlist_fetch_busy {
                            "Fetching playlist…"
                        } else {
                            "Resolving IDs…"
                        })
                        .size(12.0)
                        .color(MUTED),
                    );
                });
            }
            ui.add_space(4.0);
            widgets::hline(ui);
            ui.add_space(4.0);
            if self.playlists.playlists.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(
                        "No playlists yet. Create one, import a YouTube playlist, or paste an ID chain.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(8.0);
                return;
            }
            let playlists: Vec<Playlist> = self.playlists.playlists.clone();
            let mut select_id: Option<String> = None;
            let mut drag_state = self.playlist_order_drag.clone().filter(|drag| {
                playlists
                    .iter()
                    .any(|playlist| playlist.id == drag.source_id)
            });
            let mut new_drag: Option<PlaylistOrderDragState> = None;
            let mut finish_drag: Option<(PlaylistOrderDragState, bool)> = None;
            const SIDEBAR_ROW_STEP: f32 = 65.0;
            let max_list = if self.page_scroll {
                560.0
            } else {
                (ui.available_height() - 6.0).clamp(68.0, 560.0)
            };
            widgets::scrollable_fit(
                ui,
                Id::new("playlist-sidebar-scroll"),
                max_list,
                |ui| {
                    let list_top = ui.cursor().top();
                    let pointer = ctx.pointer_interact_pos();
                    let pointer_down = ui.input(|i| i.pointer.primary_down());
                    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if let Some(drag) = drag_state.as_mut() {
                        if let Some(pointer) = pointer {
                            let count = playlists.len();
                            if count > 0 {
                                let slot = ((pointer.y - list_top) / SIDEBAR_ROW_STEP).floor() as i64;
                                drag.target_index = slot.clamp(0, count as i64 - 1) as usize;
                            }
                        }
                        if !pointer_down || escaped {
                            finish_drag = Some((drag.clone(), escaped));
                        }
                    }
                    let mut display: Vec<Playlist> = playlists.clone();
                    let mut dragging_id: Option<String> = None;
                    if let Some(drag) = &drag_state {
                        if let Some(position) = display
                            .iter()
                            .position(|playlist| playlist.id == drag.source_id)
                        {
                            let item = display.remove(position);
                            let insert_at = drag.target_index.min(display.len());
                            display.insert(insert_at, item);
                            dragging_id = Some(drag.source_id.clone());
                        }
                    }
                    if finish_drag.is_none() {
                        let active_id = dragging_id.as_deref().or_else(|| {
                            new_drag.as_ref().map(|drag| drag.source_id.as_str())
                        });
                        if let Some(id) = active_id {
                            ghost = playlists
                                .iter()
                                .find(|playlist| playlist.id == id)
                                .cloned();
                        }
                    }
                    for playlist in &display {
                        let selected =
                            self.selected_playlist.as_deref() == Some(playlist.id.as_str());
                        let is_source = dragging_id.as_deref() == Some(playlist.id.as_str());
                        let row = ui.scope(|ui| {
                            if is_source {
                                ui.multiply_opacity(0.32);
                            }
                            Frame::new()
                                .fill(if selected {
                                    Color32::from_rgba_unmultiplied_const(88, 101, 242, 26)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if selected {
                                    Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied_const(88, 101, 242, 110),
                                    )
                                } else {
                                    Stroke::new(1.0, BORDER)
                                })
                                .corner_radius(14)
                                .shadow(egui::Shadow {
                                    offset: [0, 2],
                                    blur: 6,
                                    spread: 0,
                                    color: Color32::from_black_alpha(38),
                                })
                                .inner_margin(Margin::symmetric(8, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let width = ui.available_width();
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        vec2(width, 48.0),
                                        Sense::hover(),
                                    );
                                    let mut row_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(row_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    row_ui.spacing_mut().item_spacing.x = 8.0;
                                    self.covers.draw(
                                        &mut row_ui,
                                        &self.tx,
                                        ctx,
                                        playlist.cover_url().as_deref(),
                                        48.0,
                                        10,
                                    );
                                    let text_width = row_ui.available_width();
                                    let (text_rect, _) = row_ui.allocate_exact_size(
                                        vec2(text_width, 48.0),
                                        Sense::hover(),
                                    );
                                    widgets::paint_two_line(
                                        row_ui.painter(),
                                        text_rect,
                                        &playlist.name,
                                        &format!(
                                            "{} song{}",
                                            playlist.songs.len(),
                                            if playlist.songs.len() == 1 { "" } else { "s" }
                                        ),
                                        13.5,
                                        TEXT,
                                        11.5,
                                        MUTED,
                                    );
                                })
                        });
                        let response = ui.interact(
                            row.inner.response.rect,
                            Id::new(("playlist-order", playlist.id.as_str())),
                            if is_source {
                                Sense::hover()
                            } else {
                                Sense::click_and_drag()
                            },
                        );
                        if response.hovered() && !is_source {
                            ctx.set_cursor_icon(CursorIcon::Grab);
                        }
                        if !is_source && drag_state.is_none() && response.dragged() {
                            let source_index = playlists
                                .iter()
                                .position(|candidate| candidate.id == playlist.id)
                                .unwrap_or(0);
                            new_drag = Some(PlaylistOrderDragState {
                                source_id: playlist.id.clone(),
                                source_index,
                                target_index: source_index,
                            });
                        }
                        if !is_source && drag_state.is_none() && response.clicked() {
                            select_id = Some(playlist.id.clone());
                        }
                        ui.add_space(3.0);
                    }
                },
            );
            if let Some((finished, cancelled)) = finish_drag {
                if !cancelled && finished.source_index != finished.target_index {
                    if let Some(position) = self
                        .playlists
                        .playlists
                        .iter()
                        .position(|playlist| playlist.id == finished.source_id)
                    {
                        let item = self.playlists.playlists.remove(position);
                        let insert_at = finished.target_index.min(self.playlists.playlists.len());
                        self.playlists.playlists.insert(insert_at, item);
                        self.playlists.save();
                    }
                }
                self.playlist_order_drag = None;
            } else if let Some(new_drag) = new_drag {
                self.playlist_order_drag = Some(new_drag);
            } else if let Some(drag) = drag_state {
                self.playlist_order_drag = Some(drag);
            }
            if let Some(id) = select_id {
                self.selected_playlist = Some(id);
                self.playlist_delete_confirm_until = None;
            }
        });
        if let Some(playlist) = ghost {
            if let Some(pointer) = ctx.pointer_interact_pos() {
                crate::views_library::paint_drag_ghost(
                    ctx,
                    &mut self.covers,
                    &self.tx,
                    &playlist.name,
                    &format!(
                        "{} song{}",
                        playlist.songs.len(),
                        if playlist.songs.len() == 1 { "" } else { "s" }
                    ),
                    playlist.cover_url().as_deref(),
                    pointer,
                    250.0,
                );
            }
        }
    }

    fn draw_playlist_detail(&mut self, ui: &mut Ui, ctx: &Context, card_height: f32) {
        let Some(selected_id) = self.selected_playlist.clone() else {
            widgets::card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.label(
                        RichText::new("Choose or create a playlist")
                            .size(17.0)
                            .strong()
                            .variation("wght", 700.0),
                    );
                    ui.label(
                        RichText::new(
                            "Playlists are stored locally with each song's ID, title, artist and cover art.",
                        )
                        .size(12.5)
                        .color(MUTED),
                    );
                    ui.add_space(10.0);
                });
            });
            return;
        };
        let Some(mut playlist) = self.playlists.find(&selected_id).cloned() else {
            self.selected_playlist = None;
            return;
        };
        let mut changed = false;
        let mut delete_playlist = false;
        let width = ui.available_width();
        let state = self.state.clone();
        let mut ghost_song: Option<PlaylistSong> = None;

        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width().max(280.0).min(width));
            if card_height > 0.0 {
                let inner_height = (card_height - 40.0).max(160.0);
                ui.set_min_height(inner_height);
                ui.set_max_height(inner_height);
            }
            ui.horizontal_top(|ui| {
                self.covers.draw(
                    ui,
                    &self.tx,
                    ctx,
                    playlist.cover_url().as_deref(),
                    112.0,
                    18,
                );
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 4.0).max(160.0));
                    widgets::eyebrow(ui, "Playlist");
                    let mut name = playlist.name.clone();
                    let response = text_input(
                        ui,
                        Id::new(("playlist-name", &playlist.id)),
                        &mut name,
                        "Playlist name",
                        (ui.available_width() - 30.0).max(120.0),
                        false,
                    );
                    if name != playlist.name {
                        playlist.name = name;
                        changed = true;
                    }
                    let _ = response;
                    ui.label(
                        RichText::new(format!(
                            "{} song{} · local playlist",
                            playlist.songs.len(),
                            if playlist.songs.len() == 1 { "" } else { "s" }
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let has_songs = !playlist.songs.is_empty();
                        if button(ui, "Replace queue", ButtonStyle::Primary, has_songs).clicked() {
                            let chain = playlist.id_chain();
                            if chain.is_empty() {
                                self.add_toast(
                                    "This playlist has no video IDs.",
                                    ToastLevel::Info,
                                );
                            } else {
                                self.post_timeout(
                                    ctx,
                                    "/api/queue/import",
                                    Some(serde_json::json!({
                                        "ids": chain,
                                        "mode": "replace",
                                        "title": playlist.name
                                    })),
                                    ApiTag::ImportQueue {
                                        mode: "replace".to_string(),
                                        title: playlist.name.clone(),
                                    },
                                    Some(Duration::from_secs(300)),
                                );
                                self.add_toast(
                                    format!("Loading “{}” into the queue…", playlist.name),
                                    ToastLevel::Info,
                                );
                            }
                        }
                        if button(ui, "Append to queue", ButtonStyle::Ghost, has_songs).clicked() {
                            let chain = playlist.id_chain();
                            if chain.is_empty() {
                                self.add_toast(
                                    "This playlist has no video IDs.",
                                    ToastLevel::Info,
                                );
                            } else {
                                self.post_timeout(
                                    ctx,
                                    "/api/queue/import",
                                    Some(serde_json::json!({
                                        "ids": chain,
                                        "mode": "append",
                                        "title": playlist.name
                                    })),
                                    ApiTag::ImportQueue {
                                        mode: "append".to_string(),
                                        title: playlist.name.clone(),
                                    },
                                    Some(Duration::from_secs(300)),
                                );
                                self.add_toast(
                                    format!("Adding “{}” to the queue…", playlist.name),
                                    ToastLevel::Info,
                                );
                            }
                        }
                        if button(ui, "Export IDs", ButtonStyle::Ghost, has_songs).clicked() {
                            let chain = playlist.id_chain();
                            if chain.is_empty() {
                                self.add_toast(
                                    "This playlist has no video IDs.",
                                    ToastLevel::Info,
                                );
                            } else {
                                self.modal = ModalState::ExportText {
                                    title: "Export playlist IDs".to_string(),
                                    text: chain,
                                };
                            }
                        }
                        if button(ui, "Import IDs", ButtonStyle::Ghost, true).clicked() {
                            self.modal = ModalState::ImportIds {
                                target: IdImportTarget::AppendToPlaylist(playlist.id.clone()),
                                ids_text: String::new(),
                                name: String::new(),
                                error: None,
                            };
                        }
                        let confirming = self
                            .playlist_delete_confirm_until
                            .map(|until| Instant::now() < until)
                            .unwrap_or(false);
                        if widgets::button_sized(
                            ui,
                            if confirming { "Confirm?" } else { "Delete" },
                            ButtonStyle::Danger,
                            true,
                            38.0,
                            17.0,
                            102.0,
                        )
                        .clicked()
                        {
                            if confirming {
                                delete_playlist = true;
                            } else {
                                self.playlist_delete_confirm_until =
                                    Some(Instant::now() + Duration::from_millis(3500));
                            }
                        }
                    });
                    if let Some(state) = &state {
                        if !state.queue.items.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if button(
                                    ui,
                                    "Import queue into playlist",
                                    ButtonStyle::Ghost,
                                    true,
                                )
                                .clicked()
                                {
                                    let mut added = 0usize;
                                    for item in &state.queue.items {
                                        let Some(id) = item
                                            .song
                                            .song_id
                                            .as_deref()
                                            .filter(|id| !id.is_empty())
                                        else {
                                            continue;
                                        };
                                        playlist.songs.push(PlaylistSong::new(
                                            id,
                                            item.song.title_or_unknown(),
                                            item.song.artist_or_unknown(),
                                            item.song.cover_url(),
                                        ));
                                        added += 1;
                                    }
                                    if added > 0 {
                                        changed = true;
                                        self.add_toast(
                                            format!("Added {added} song(s) from the queue"),
                                            ToastLevel::Success,
                                        );
                                    } else {
                                        self.add_toast(
                                            "The queue has no video IDs to import.",
                                            ToastLevel::Info,
                                        );
                                    }
                                }
                            });
                        }
                    }
                });
            });
            ui.add_space(6.0);
            widgets::hline(ui);
            ui.add_space(6.0);

            let mut remove_index: Option<usize> = None;
            let mut move_request: Option<(usize, usize)> = None;
            let mut queue_song: Option<PlaylistSong> = None;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Songs ({})", playlist.songs.len()))
                        .size(14.0)
                        .strong()
                        .variation("wght", 700.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            "Drag the dots to reorder · cover art comes from the first song.",
                        )
                        .size(11.0)
                        .color(MUTED_2),
                    );
                });
            });
            if playlist.songs.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "This playlist is empty. Import IDs, import a YouTube playlist, or add songs from the Queue and Search tabs.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(6.0);
            } else {
                let fixed_height = !self.page_scroll;
                let max_songs_height = if fixed_height {
                    (ui.available_height() - 112.0 - 16.0).clamp(110.0, 520.0)
                } else {
                    330.0
                };
                const SONG_ROW_CONTENT: f32 = 42.0;
                const SONG_ROW_STEP: f32 = 56.0;
                let mut drag_state = self.playlist_song_drag.clone().filter(|drag| {
                    drag.playlist_id == playlist.id
                        && drag.source_index < playlist.songs.len()
                });
                let mut new_drag: Option<PlaylistSongDragState> = None;
                let mut finish_drag: Option<(PlaylistSongDragState, bool)> = None;
                widgets::scrollable_fit(
                    ui,
                    Id::new(("playlist-songs", playlist.id.clone())),
                    max_songs_height,
                    |ui| {
                        let list_top = ui.cursor().top();
                        let pointer = ctx.pointer_interact_pos();
                        let pointer_down = ui.input(|i| i.pointer.primary_down());
                        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if let Some(drag) = drag_state.as_mut() {
                            if let Some(pointer) = pointer {
                                let count = playlist.songs.len();
                                if count > 0 {
                                    let slot = ((pointer.y - list_top) / SONG_ROW_STEP).floor()
                                        as i64;
                                    drag.target_index = slot.clamp(0, count as i64 - 1) as usize;
                                }
                            }
                            if !pointer_down || escaped {
                                finish_drag = Some((drag.clone(), escaped));
                            }
                        }
                        let mut display: Vec<(usize, PlaylistSong)> = playlist
                            .songs
                            .iter()
                            .enumerate()
                            .map(|(index, song)| (index, song.clone()))
                            .collect();
                        let mut dragging_index: Option<usize> = None;
                        if let Some(drag) = &drag_state {
                            if drag.source_index < display.len() {
                                let item = display.remove(drag.source_index);
                                let insert_at = drag.target_index.min(display.len());
                                display.insert(insert_at, item);
                                dragging_index = Some(drag.source_index);
                            }
                        }
                        if finish_drag.is_none() {
                            let active_index = dragging_index.or_else(|| {
                                new_drag.as_ref().map(|drag| drag.source_index)
                            });
                            if let Some(index) = active_index {
                                ghost_song = playlist.songs.get(index).cloned();
                            }
                        }
                        for (display_index, (source_index, song)) in display.iter().enumerate() {
                            let number = display_index + 1;
                            let is_source = dragging_index == Some(*source_index);
                            let row = ui.scope(|ui| {
                                if is_source {
                                    ui.multiply_opacity(0.32);
                                }
                                Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 5))
                                    .stroke(Stroke::new(1.0, BORDER))
                                    .corner_radius(12)
                                    .shadow(egui::Shadow {
                                        offset: [0, 2],
                                        blur: 6,
                                        spread: 0,
                                        color: Color32::from_black_alpha(38),
                                    })
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let width = ui.available_width();
                                        let (row_rect, _) = ui.allocate_exact_size(
                                            vec2(width, SONG_ROW_CONTENT),
                                            Sense::hover(),
                                        );
                                        let mut row_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(row_rect)
                                                .layout(Layout::left_to_right(Align::Center)),
                                        );
                                        row_ui.spacing_mut().item_spacing.x = 8.0;
                                        let handle_rect = if is_source {
                                            let (rect, _) = row_ui.allocate_exact_size(
                                                vec2(18.0, SONG_ROW_CONTENT),
                                                Sense::hover(),
                                            );
                                            rect
                                        } else {
                                            let (rect, response) = row_ui.allocate_exact_size(
                                                vec2(18.0, SONG_ROW_CONTENT),
                                                Sense::drag(),
                                            );
                                            if response.hovered() {
                                                ctx.set_cursor_icon(CursorIcon::Grab);
                                            }
                                            if drag_state.is_none()
                                                && (response.dragged() || response.drag_started())
                                            {
                                                new_drag = Some(PlaylistSongDragState {
                                                    playlist_id: playlist.id.clone(),
                                                    source_index: *source_index,
                                                    target_index: *source_index,
                                                });
                                            }
                                            rect
                                        };
                                        widgets::paint_icon(
                                            row_ui.painter(),
                                            egui::Rect::from_center_size(
                                                handle_rect.center(),
                                                vec2(18.0, 18.0),
                                            ),
                                            Icon::Drag,
                                            MUTED_2,
                                        );
                                        self.covers.draw(
                                            &mut row_ui,
                                            &self.tx,
                                            ctx,
                                            song.cover_url().as_deref(),
                                            SONG_ROW_CONTENT,
                                            10,
                                        );
                                        let (num_rect, _) = row_ui.allocate_exact_size(
                                            vec2(18.0, SONG_ROW_CONTENT),
                                            Sense::hover(),
                                        );
                                        row_ui.painter().text(
                                            num_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            number.to_string(),
                                            egui::FontId::proportional(11.0),
                                            MUTED_2,
                                        );
                                        row_ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if !is_source {
                                                    if widgets::icon_button(
                                                        ui,
                                                        Icon::Trash,
                                                        30.0,
                                                        true,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        remove_index = Some(*source_index);
                                                    }
                                                    if widgets::icon_button(
                                                        ui,
                                                        Icon::Plus,
                                                        30.0,
                                                        !song.id.trim().is_empty(),
                                                        false,
                                                    )
                                                    .on_hover_text("Add this song to the queue")
                                                    .clicked()
                                                    {
                                                        queue_song = Some(song.clone());
                                                    }
                                                }
                                                let text_width = ui.available_width();
                                                let (text_rect, _) = ui.allocate_exact_size(
                                                    vec2(text_width, SONG_ROW_CONTENT),
                                                    Sense::hover(),
                                                );
                                                widgets::paint_two_line(
                                                    ui.painter(),
                                                    text_rect,
                                                    song.display_title(),
                                                    &format!(
                                                        "{} · {}",
                                                        song.display_artist(),
                                                        song.id
                                                    ),
                                                    13.0,
                                                    TEXT,
                                                    11.0,
                                                    MUTED,
                                                );
                                            },
                                        );
                                    })
                            });
                            let _ = row;
                            ui.add_space(2.0);
                        }
                    },
                );
                if let Some((finished, cancelled)) = finish_drag {
                    if !cancelled && finished.source_index != finished.target_index {
                        move_request = Some((finished.source_index, finished.target_index));
                    }
                    self.playlist_song_drag = None;
                } else if let Some(new_drag) = new_drag {
                    self.playlist_song_drag = Some(new_drag);
                } else if let Some(drag) = drag_state {
                    self.playlist_song_drag = Some(drag);
                }
            }
            if let Some(song) = queue_song {
                if song.id.trim().is_empty() {
                    self.add_toast("That song has no YouTube ID.", ToastLevel::Info);
                } else {
                    let title = song.display_title().to_string();
                    self.post_timeout(
                        ctx,
                        "/api/queue/import",
                        Some(serde_json::json!({
                            "ids": song.id,
                            "mode": "append",
                            "title": title
                        })),
                        ApiTag::ImportQueue {
                            mode: "append".to_string(),
                            title,
                        },
                        Some(Duration::from_secs(300)),
                    );
                    self.add_toast("Adding song to the queue…", ToastLevel::Info);
                }
            }
            if let Some(index) = remove_index {
                if index < playlist.songs.len() {
                    playlist.songs.remove(index);
                    changed = true;
                }
            }
            if let Some((from, to)) = move_request {
                if from < playlist.songs.len() && to < playlist.songs.len() && from != to {
                    let song = playlist.songs.remove(from);
                    playlist.songs.insert(to, song);
                    changed = true;
                }
            }
            ui.add_space(4.0);
        });

        if let Some(song) = ghost_song {
            if let Some(pointer) = ctx.pointer_interact_pos() {
                crate::views_library::paint_drag_ghost(
                    ctx,
                    &mut self.covers,
                    &self.tx,
                    song.display_title(),
                    song.display_artist(),
                    song.cover_url().as_deref(),
                    pointer,
                    width.min(360.0),
                );
            }
        }
        if delete_playlist {
            self.playlists
                .playlists
                .retain(|item| item.id != selected_id);
            self.playlists.save();
            self.selected_playlist = self
                .playlists
                .playlists
                .first()
                .map(|item| item.id.clone());
            self.playlist_delete_confirm_until = None;
            self.add_toast("Playlist deleted", ToastLevel::Info);
            return;
        }
        if changed {
            if let Some(existing) = self.playlists.find_mut(&selected_id) {
                *existing = playlist;
            }
            self.playlists.save();
        }
    }
}

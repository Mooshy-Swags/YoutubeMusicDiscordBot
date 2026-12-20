use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Label, Layout, Margin, RichText, Sense, Stroke,
    Ui, vec2,
};

use crate::app::{App, IdImportTarget, ModalState};
use crate::config::{Playlist, PlaylistSong};
use crate::events::{ApiTag, ToastLevel};
use crate::models::format_time;
use crate::widgets::{
    self, ACCENT_LIGHT, BORDER, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button, text_input,
};
use crate::ytdlp;

#[derive(Clone, Copy)]
struct PlaylistDrag {
    index: usize,
}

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
                        self.draw_playlist_sidebar(ui, ctx);
                    },
                );
                ui.add_space(gap);
                ui.allocate_ui_with_layout(
                    vec2(detail_width, column_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_playlist_detail(ui, ctx);
                    },
                );
            });
        } else {
            self.draw_playlist_sidebar(ui, ctx);
            ui.add_space(12.0);
            self.draw_playlist_detail(ui, ctx);
        }
    }

    fn draw_playlist_sidebar(&mut self, ui: &mut Ui, ctx: &Context) {
        let width = ui.available_width();
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width().max(240.0).min(width));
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
            let mut select_id: Option<String> = None;
            let playlists: Vec<Playlist> = self.playlists.playlists.clone();
            let max_list = if self.page_scroll {
                560.0
            } else {
                (ui.available_height() - 6.0).clamp(68.0, 560.0)
            };
            widgets::scrollable_fit(ui, Id::new("playlist-sidebar-scroll"), max_list, |ui| {
                for playlist in &playlists {
                    let selected = self.selected_playlist.as_deref() == Some(playlist.id.as_str());
                    let frame = Frame::new()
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
                            ui.horizontal(|ui| {
                                self.covers.draw(
                                    ui,
                                    &self.tx,
                                    ctx,
                                    playlist.cover_url().as_deref(),
                                    48.0,
                                    10,
                                );
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(&playlist.name)
                                                .size(13.5)
                                                .strong()
                                                .variation("wght", 700.0)
                                                .color(if selected { TEXT } else { TEXT }),
                                        )
                                        .truncate(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} song{}",
                                            playlist.songs.len(),
                                            if playlist.songs.len() == 1 { "" } else { "s" }
                                        ))
                                        .size(11.5)
                                        .color(MUTED),
                                    );
                                });
                            });
                        });
                    let response = frame.response.interact(Sense::click());
                    if response.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        select_id = Some(playlist.id.clone());
                    }
                    ui.add_space(3.0);
                }
            });
            if let Some(id) = select_id {
                self.selected_playlist = Some(id);
                self.playlist_search_results.clear();
                self.playlist_delete_confirm_until = None;
            }
        });
    }

    fn draw_playlist_detail(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(selected_id) = self.selected_playlist.clone() else {
            widgets::card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.label(RichText::new("Choose or create a playlist").size(17.0).strong().variation("wght", 700.0));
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

        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width().max(280.0).min(width));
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
                                self.add_toast("This playlist has no video IDs.", ToastLevel::Info);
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
                                self.add_toast("This playlist has no video IDs.", ToastLevel::Info);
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
                                self.add_toast("This playlist has no video IDs.", ToastLevel::Info);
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
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(state) = &state {
                            if !state.queue.items.is_empty() {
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
                            }
                            if let Some(song) = state.current_song() {
                                let can_save =
                                    song.song_id.as_deref().is_some_and(|id| !id.is_empty());
                                if button(ui, "Add now playing", ButtonStyle::Ghost, can_save)
                                    .clicked()
                                {
                                    if let Some(id) = song.song_id.as_deref() {
                                        playlist.songs.push(PlaylistSong::new(
                                            id,
                                            song.title_or_unknown(),
                                            song.artist_or_unknown(),
                                            song.cover_url(),
                                        ));
                                        changed = true;
                                        self.add_toast("Added now playing", ToastLevel::Success);
                                    }
                                }
                            }
                        }
                    });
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
                        "This playlist is empty. Search with yt-dlp below, import IDs, import a YouTube playlist, or save songs/queue from the Queue tab.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(6.0);
            } else {
                let fixed_height = !self.page_scroll;
                let search_results_h = if self.playlist_search_results.is_empty() {
                    0.0
                } else if fixed_height {
                    (self.playlist_search_results.len() as f32 * 58.0).clamp(70.0, 220.0)
                } else {
                    (self.playlist_search_results.len() as f32 * 58.0).clamp(58.0, 300.0)
                };
                let max_songs_height = if fixed_height {
                    (ui.available_height() - 112.0 - search_results_h - 16.0).clamp(110.0, 520.0)
                } else {
                    330.0
                };
                widgets::scrollable_fit(
                    ui,
                    Id::new(("playlist-songs", playlist.id.clone())),
                    max_songs_height,
                    |ui| {
                        let len = playlist.songs.len();
                        for (index, song) in playlist.songs.iter().enumerate() {
                            let row = Frame::new()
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
                                    ui.horizontal(|ui| {
                                        ui.dnd_drag_source(
                                            Id::new(("playlist-drag", playlist.id.as_str(), index)),
                                            PlaylistDrag { index },
                                            |ui| {
                                                let (rect, _) = ui.allocate_exact_size(
                                                    vec2(18.0, 38.0),
                                                    Sense::hover(),
                                                );
                                                widgets::paint_icon(
                                                    ui.painter(),
                                                    rect,
                                                    Icon::Drag,
                                                    MUTED_2,
                                                );
                                            },
                                        );
                                        self.covers.draw(
                                            ui,
                                            &self.tx,
                                            ctx,
                                            song.cover_url().as_deref(),
                                            42.0,
                                            10,
                                        );
                                        ui.label(
                                            RichText::new(format!("{}", index + 1))
                                                .size(11.0)
                                                .color(MUTED_2),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Trash,
                                                    30.0,
                                                    true,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    remove_index = Some(index);
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Down,
                                                    30.0,
                                                    index + 1 < len,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    move_request = Some((index, index + 1));
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Up,
                                                    30.0,
                                                    index > 0,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    move_request = Some((index, index - 1));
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
                                                ui.with_layout(
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.vertical(|ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(
                                                                        song.display_title(),
                                                                    )
                                                                    .size(13.0)
                                                                    .strong()
                                                                    .variation("wght", 600.0),
                                                                )
                                                                .truncate(),
                                                            );
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(format!(
                                                                        "{} · {}",
                                                                        song.display_artist(),
                                                                        song.id
                                                                    ))
                                                                    .size(11.0)
                                                                    .color(MUTED),
                                                                )
                                                                .truncate(),
                                                            );
                                                        });
                                                    },
                                                );
                                            },
                                        );
                                    });
                                });
                            let row_rect = row.response.rect;
                            let row_response = row.response;
                            if row_response.dnd_hover_payload::<PlaylistDrag>().is_some() {
                                ui.painter().rect_stroke(
                                    row_rect.shrink(1.0),
                                    egui::CornerRadius::same(12),
                                    Stroke::new(1.5, ACCENT_LIGHT),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if let Some(payload) =
                                row_response.dnd_release_payload::<PlaylistDrag>()
                            {
                                if payload.index != index {
                                    move_request = Some((payload.index, index));
                                }
                            }
                            ui.add_space(2.0);
                        }
                    },
                );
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

            ui.add_space(8.0);
            widgets::hline(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
                widgets::paint_icon(ui.painter(), rect, Icon::Search, TEXT);
                ui.label(
                    RichText::new("Search YouTube with yt-dlp")
                        .size(14.0)
                        .strong()
                        .variation("wght", 700.0),
                );
            });
            ui.label(
                RichText::new(
                    "Metadata only — no audio is downloaded. Add results to this playlist.",
                )
                .size(11.5)
                .color(MUTED_2),
            );
            let mut submit_search = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let button_w = 104.0f32;
                let input_width = (ui.available_width() - button_w - 10.0 - 28.0).max(120.0);
                let before = self.playlist_search_query.clone();
                let input = widgets::search_input(
                    ui,
                    Id::new("playlist-search-input"),
                    &mut self.playlist_search_query,
                    "Song or artist to search on YouTube…",
                    input_width,
                );
                if self.playlist_search_query != before {
                    self.playlist_search_results.clear();
                    self.playlist_search_request = 0;
                    self.playlist_search_busy = false;
                }
                if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_search = true;
                }
                if widgets::button_sized(
                    ui,
                    if self.playlist_search_busy {
                        "Searching…"
                    } else {
                        "Search"
                    },
                    ButtonStyle::Primary,
                    !self.playlist_search_busy && !self.playlist_search_query.trim().is_empty(),
                    48.0,
                    24.0,
                    button_w,
                )
                .clicked()
                {
                    submit_search = true;
                }
            });
            if submit_search && !self.playlist_search_busy {
                let query = self.playlist_search_query.trim().to_string();
                if !query.is_empty() {
                    let request_id = self.next_search_id();
                    self.playlist_search_request = request_id;
                    self.playlist_search_busy = true;
                    self.playlist_search_results.clear();
                    ytdlp::spawn_search(self.tx.clone(), ctx.clone(), request_id, query);
                }
            }
            if self.playlist_search_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Searching with yt-dlp…")
                            .size(12.0)
                            .color(MUTED),
                    );
                });
            }
            if !self.playlist_search_results.is_empty() {
                ui.add_space(4.0);
                let mut add_song: Option<PlaylistSong> = None;
                let fixed_height = !self.page_scroll;
                let max_results_height = if fixed_height {
                    let available = (ui.available_height() - 10.0).max(70.0);
                    let desired =
                        (self.playlist_search_results.len() as f32 * 58.0).clamp(70.0, 240.0);
                    desired.min(available)
                } else {
                    300.0
                };
                widgets::scrollable_fit(
                    ui,
                    Id::new("playlist-search-results"),
                    max_results_height,
                    |ui| {
                        for hit in &self.playlist_search_results {
                            Frame::new()
                                .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 4))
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
                                    ui.horizontal(|ui| {
                                        self.covers.draw(
                                            ui,
                                            &self.tx,
                                            ctx,
                                            Some(&hit.cover),
                                            40.0,
                                            9,
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if button(ui, "+ Add", ButtonStyle::Active, true)
                                                    .clicked()
                                                {
                                                    add_song = Some(PlaylistSong::new(
                                                        hit.id.clone(),
                                                        hit.title.clone(),
                                                        hit.artist.clone(),
                                                        Some(hit.cover.clone()),
                                                    ));
                                                }
                                                ui.label(
                                                    RichText::new(format_time(hit.duration))
                                                        .size(11.0)
                                                        .color(MUTED_2),
                                                );
                                                ui.with_layout(
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.vertical(|ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(&hit.title)
                                                                        .size(12.5)
                                                                        .strong()
                                                                        .variation("wght", 600.0),
                                                                )
                                                                .truncate(),
                                                            );
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(format!(
                                                                        "{} · {}",
                                                                        hit.artist, hit.id
                                                                    ))
                                                                    .size(11.0)
                                                                    .color(MUTED),
                                                                )
                                                                .truncate(),
                                                            );
                                                        });
                                                    },
                                                );
                                            },
                                        );
                                    });
                                });
                            ui.add_space(2.0);
                        }
                    },
                );
                if let Some(song) = add_song {
                    let title = song.title.clone();
                    playlist.songs.push(song);
                    changed = true;
                    self.add_toast(format!("Added “{title}”"), ToastLevel::Success);
                }
            }
            ui.add_space(4.0);
        });

        if delete_playlist {
            self.playlists
                .playlists
                .retain(|item| item.id != selected_id);
            self.playlists.save();
            self.selected_playlist = self.playlists.playlists.first().map(|item| item.id.clone());
            self.playlist_delete_confirm_until = None;
            self.playlist_search_results.clear();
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

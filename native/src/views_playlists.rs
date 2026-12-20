use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Label, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, Ui, vec2,
};

use crate::app::{App, IdImportTarget, ModalState};
use crate::config::{Playlist, PlaylistSong};
use crate::events::{ApiTag, ToastLevel};
use crate::models::format_time;
use crate::widgets::{self, BORDER, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button, text_input};
use crate::ytdlp;

impl App {
    fn unique_playlist_name(&self, base: &str) -> String {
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
        if width >= 820.0 {
            let sidebar_width = 286.0;
            let gap = 16.0;
            let detail_width = (width - sidebar_width - gap).max(320.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(sidebar_width, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_playlist_sidebar(ui, ctx);
                    },
                );
                ui.add_space(gap);
                ui.allocate_ui_with_layout(
                    vec2(detail_width, 0.0),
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
                ui.label(RichText::new("Playlists").size(18.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(self.playlists.playlists.len().to_string())
                            .size(11.5)
                            .color(MUTED_2),
                    );
                });
            });
            ui.add_space(4.0);
            if button(ui, "+ New playlist", ButtonStyle::Primary, true).clicked() {
                let name = self.unique_playlist_name("New playlist");
                let playlist = Playlist::new(name, Vec::new());
                let id = playlist.id.clone();
                self.playlists.playlists.push(playlist);
                self.playlists.save();
                self.selected_playlist = Some(id);
                self.playlist_search_results.clear();
                self.playlist_delete_confirm_until = None;
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let half = ((ui.available_width() - 8.0) * 0.5).max(80.0);
                ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                    if button(ui, "Import IDs", ButtonStyle::Ghost, true).clicked() {
                        self.modal = ModalState::ImportIds {
                            target: IdImportTarget::NewPlaylist,
                            ids_text: String::new(),
                            name: String::new(),
                            error: None,
                        };
                    }
                });
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                    if button(ui, "Import YouTube", ButtonStyle::Ghost, true).clicked() {
                        self.modal = ModalState::ImportYoutube {
                            url: String::new(),
                            error: None,
                        };
                    }
                });
            });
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
            let list_height = (playlists.len() as f32 * 68.0).clamp(68.0, 560.0);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), list_height),
                Layout::top_down(Align::Min),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt("playlist-sidebar-scroll")
                        .max_height(list_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for playlist in &playlists {
                                let selected =
                                    self.selected_playlist.as_deref() == Some(playlist.id.as_str());
                                let frame = Frame::new()
                                    .fill(if selected {
                                        Color32::from_rgba_unmultiplied_const(88, 101, 242, 26)
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(if selected {
                                        Stroke::new(
                                            1.0,
                                            Color32::from_rgba_unmultiplied_const(
                                                88, 101, 242, 110,
                                            ),
                                        )
                                    } else {
                                        Stroke::new(1.0, BORDER)
                                    })
                                    .corner_radius(14)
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
                                                ui.add(
                                                    Label::new(
                                                        RichText::new(&playlist.name)
                                                            .size(13.5)
                                                            .strong()
                                                            .color(if selected {
                                                                TEXT
                                                            } else {
                                                                TEXT
                                                            }),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} song{}",
                                                        playlist.songs.len(),
                                                        if playlist.songs.len() == 1 {
                                                            ""
                                                        } else {
                                                            "s"
                                                        }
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
                },
            );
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
                    ui.label(RichText::new("Choose or create a playlist").size(17.0).strong());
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
                                    title: format!("{} IDs", playlist.name),
                                    text: chain,
                                };
                            }
                        }
                        if button(ui, "Add IDs", ButtonStyle::Ghost, true).clicked() {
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
                        if button(
                            ui,
                            if confirming {
                                "Confirm delete?"
                            } else {
                                "Delete"
                            },
                            if confirming {
                                ButtonStyle::Danger
                            } else {
                                ButtonStyle::Ghost
                            },
                            true,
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
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(state) = &state {
                    if !state.queue.items.is_empty() {
                        if button(ui, "Add entire queue", ButtonStyle::Ghost, true).clicked() {
                            let mut added = 0usize;
                            for item in &state.queue.items {
                                let Some(id) =
                                    item.song.song_id.as_deref().filter(|id| !id.is_empty())
                                else {
                                    continue;
                                };
                                if !playlist.songs.iter().any(|song| song.id == id) {
                                    playlist.songs.push(PlaylistSong::new(
                                        id,
                                        item.song.title_or_unknown(),
                                        item.song.artist_or_unknown(),
                                        item.song.cover_url(),
                                    ));
                                    added += 1;
                                }
                            }
                            if added > 0 {
                                changed = true;
                                self.add_toast(
                                    format!("Added {added} song(s) from the queue"),
                                    ToastLevel::Success,
                                );
                            } else {
                                self.add_toast(
                                    "The queue songs are already in this playlist.",
                                    ToastLevel::Info,
                                );
                            }
                        }
                    }
                    if let Some(song) = state.current_song() {
                        let can_save = song.song_id.as_deref().is_some_and(|id| !id.is_empty());
                        if button(ui, "Add now playing", ButtonStyle::Ghost, can_save).clicked() {
                            if let Some(id) = song.song_id.as_deref() {
                                if !playlist.songs.iter().any(|existing| existing.id == id) {
                                    playlist.songs.push(PlaylistSong::new(
                                        id,
                                        song.title_or_unknown(),
                                        song.artist_or_unknown(),
                                        song.cover_url(),
                                    ));
                                    changed = true;
                                    self.add_toast("Added now playing", ToastLevel::Success);
                                } else {
                                    self.add_toast("Already in this playlist.", ToastLevel::Info);
                                }
                            }
                        }
                    }
                }
            });
            ui.add_space(6.0);
            widgets::hline(ui);
            ui.add_space(6.0);

            let mut remove_index: Option<usize> = None;
            let mut move_request: Option<(usize, usize)> = None;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Songs ({})", playlist.songs.len()))
                        .size(14.0)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Cover art comes from the first song.")
                            .size(11.0)
                            .color(MUTED_2),
                    );
                });
            });
            if playlist.songs.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "This playlist is empty. Search with yt-dlp below, add IDs, import a YouTube playlist, or save songs/queue from the Queue tab.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(6.0);
            } else {
                let songs_height = (playlist.songs.len() as f32 * 60.0).clamp(60.0, 330.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), songs_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt(("playlist-songs", &playlist.id))
                            .max_height(songs_height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let len = playlist.songs.len();
                                for (index, song) in playlist.songs.iter().enumerate() {
                                    Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied_const(
                                            255, 255, 255, 5,
                                        ))
                                        .stroke(Stroke::new(1.0, BORDER))
                                        .corner_radius(12)
                                        .inner_margin(Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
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
                                                ui.vertical(|ui| {
                                                    ui.add(
                                                        Label::new(
                                                            RichText::new(song.display_title())
                                                                .size(13.0)
                                                                .strong(),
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
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(2.0);
                                }
                            });
                    },
                );
            }
            if let Some(index) = remove_index {
                if index < playlist.songs.len() {
                    playlist.songs.remove(index);
                    changed = true;
                }
            }
            if let Some((from, to)) = move_request {
                if from < playlist.songs.len() && to < playlist.songs.len() {
                    playlist.songs.swap(from, to);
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
                        .strong(),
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
                let input_width = (ui.available_width() - 110.0).max(140.0);
                let input = text_input(
                    ui,
                    Id::new("playlist-search-input"),
                    &mut self.playlist_search_query,
                    "Song or artist to search on YouTube…",
                    input_width,
                    false,
                );
                if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_search = true;
                }
                if button(
                    ui,
                    if self.playlist_search_busy {
                        "Searching…"
                    } else {
                        "Search"
                    },
                    ButtonStyle::Primary,
                    !self.playlist_search_busy && !self.playlist_search_query.trim().is_empty(),
                )
                .clicked()
                {
                    submit_search = true;
                }
            });
            if submit_search && !self.playlist_search_busy {
                let query = self.playlist_search_query.trim().to_string();
                if !query.is_empty() {
                    self.playlist_search_request += 1;
                    let request_id = self.playlist_search_request;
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
                let results_height =
                    (self.playlist_search_results.len() as f32 * 58.0).clamp(58.0, 300.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), results_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ScrollArea::vertical()
                            .id_salt("playlist-search-results")
                            .max_height(results_height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for hit in &self.playlist_search_results {
                                    Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied_const(
                                            255, 255, 255, 4,
                                        ))
                                        .stroke(Stroke::new(1.0, BORDER))
                                        .corner_radius(12)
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
                                                ui.vertical(|ui| {
                                                    ui.add(
                                                        Label::new(
                                                            RichText::new(&hit.title)
                                                                .size(12.5)
                                                                .strong(),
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
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format_time(
                                                                hit.duration,
                                                            ))
                                                            .size(11.0)
                                                            .color(MUTED_2),
                                                        );
                                                        if button(
                                                            ui,
                                                            "+ Add",
                                                            ButtonStyle::Active,
                                                            true,
                                                        )
                                                        .clicked()
                                                        {
                                                            add_song = Some(PlaylistSong::new(
                                                                hit.id.clone(),
                                                                hit.title.clone(),
                                                                hit.artist.clone(),
                                                                Some(hit.cover.clone()),
                                                            ));
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(2.0);
                                }
                            });
                    },
                );
                if let Some(song) = add_song {
                    if playlist.songs.iter().any(|existing| existing.id == song.id) {
                        self.add_toast("That song is already in this playlist.", ToastLevel::Info);
                    } else {
                        let title = song.title.clone();
                        playlist.songs.push(song);
                        changed = true;
                        self.add_toast(format!("Added “{title}”"), ToastLevel::Success);
                    }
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

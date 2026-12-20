use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Label, Layout, Margin, RichText, Sense, Stroke,
    Ui, vec2,
};

use crate::app::{App, ModalState, Tab};
use crate::config::PlaylistSong;
use crate::events::{ApiTag, ToastLevel};
use crate::models::format_time;
use crate::widgets::{
    self, ACCENT, ACCENT_LIGHT, BORDER, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button,
};
use crate::ytdlp;

#[derive(Clone, Copy)]
struct QueueDrag {
    number: i64,
}

impl App {
    pub(crate) fn draw_queue_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let width = ui.available_width();
        let fixed_height = !self.page_scroll;
        let available_height = ui.available_height();
        ui.allocate_ui_with_layout(
            vec2(width, if fixed_height { available_height } else { 0.0 }),
            Layout::top_down(Align::Min),
            |ui| {
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if fixed_height {
                        let inner_height = (available_height - 40.0).max(180.0);
                        ui.set_min_height(inner_height);
                        ui.set_max_height(inner_height);
                    }
                    let total = state.queue.total;
                    let in_call = state.in_call();
                    let has_current = state.queue.current_index < state.queue.items.len()
                        && !state.queue.items.is_empty();

                    ui.horizontal_wrapped(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                        widgets::paint_icon(ui.painter(), rect, Icon::Queue, TEXT);
                        ui.label(
                            RichText::new("Queue")
                                .size(18.0)
                                .strong()
                                .variation("wght", 700.0),
                        );
                        widgets::pill(
                            ui,
                            &total.to_string(),
                            MUTED,
                            Color32::from_rgba_unmultiplied_const(255, 255, 255, 22),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, "Add from playlist", ButtonStyle::Ghost, true).clicked() {
                                self.modal = ModalState::AddFromPlaylist;
                            }
                            if total > 0 {
                                if button(ui, "Export IDs", ButtonStyle::Ghost, true).clicked() {
                                    self.get(ctx, "/api/queue/export", ApiTag::ExportQueue);
                                }
                                if button(ui, "Save queue", ButtonStyle::Ghost, true).clicked() {
                                    let songs: Vec<PlaylistSong> = state
                                        .queue
                                        .items
                                        .iter()
                                        .filter_map(|item| {
                                            let id = item.song.song_id.as_deref()?;
                                            if id.trim().is_empty() {
                                                return None;
                                            }
                                            Some(PlaylistSong::new(
                                                id,
                                                item.song.title_or_unknown(),
                                                item.song.artist_or_unknown(),
                                                item.song.cover_url(),
                                            ))
                                        })
                                        .collect();
                                    if songs.is_empty() {
                                        self.add_toast(
                                            "The queue has no video IDs to save.",
                                            ToastLevel::Info,
                                        );
                                    } else {
                                        self.modal = ModalState::SaveQueue {
                                            songs,
                                            new_name: String::new(),
                                        };
                                    }
                                }
                            }
                            if total > 0 {
                                let confirming = self
                                    .queue_clear_confirm_until
                                    .map(|until| Instant::now() < until)
                                    .unwrap_or(false);
                                let label = if confirming {
                                    "Confirm clear?"
                                } else {
                                    "Clear"
                                };
                                let style = if confirming {
                                    ButtonStyle::Danger
                                } else {
                                    ButtonStyle::Ghost
                                };
                                if button(ui, label, style, true).clicked() {
                                    if confirming {
                                        self.queue_clear_confirm_until = None;
                                        self.queue_page = 0;
                                        self.action(ctx, "/api/queue/clear");
                                    } else {
                                        self.queue_clear_confirm_until =
                                            Some(Instant::now() + Duration::from_millis(3500));
                                    }
                                }
                            }
                            if has_current {
                                if button(
                                    ui,
                                    "Remove current",
                                    ButtonStyle::Ghost,
                                    in_call || state.status != "idle",
                                )
                                .clicked()
                                {
                                    self.post(
                                        ctx,
                                        "/api/queue/remove",
                                        Some(serde_json::json!({})),
                                        ApiTag::Silent,
                                    );
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);

                    let pending = state.downloads.pending;
                    let batches = &state.downloads.batches;
                    if pending > 0 || !batches.is_empty() {
                        ui.add_space(2.0);
                        for batch in batches {
                            Frame::new()
                                .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 8))
                                .stroke(Stroke::new(1.0, BORDER))
                                .corner_radius(14)
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        self.covers.draw(
                                            ui,
                                            &self.tx,
                                            ctx,
                                            batch.cover_url().as_deref(),
                                            42.0,
                                            10,
                                        );
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(if batch.title.is_empty() {
                                                        "Playlist"
                                                    } else {
                                                        &batch.title
                                                    })
                                                    .size(13.0)
                                                    .strong()
                                                    .variation("wght", 700.0),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{}/{}",
                                                                batch.done, batch.total
                                                            ))
                                                            .size(11.5)
                                                            .color(MUTED),
                                                        );
                                                    },
                                                );
                                            });
                                            let fraction = if batch.total > 0 {
                                                batch.done as f32 / batch.total as f32
                                            } else {
                                                0.0
                                            };
                                            widgets::progress_bar(ui, fraction, 5.0, ACCENT);
                                            let mut sub = batch
                                                .latest
                                                .as_ref()
                                                .map(|latest| {
                                                    format!(
                                                        "Downloading {}",
                                                        latest.song.title_or_unknown()
                                                    )
                                                })
                                                .unwrap_or_else(|| {
                                                    "Preparing download…".to_string()
                                                });
                                            if batch.failed > 0 {
                                                sub.push_str(&format!(
                                                    " · {} failed",
                                                    batch.failed
                                                ));
                                            }
                                            ui.label(RichText::new(sub).size(11.5).color(MUTED));
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                        if pending > 0 && batches.is_empty() {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(format!(
                                        "{pending} song{} downloading…",
                                        if pending == 1 { "" } else { "s" }
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                            });
                        }
                        ui.add_space(4.0);
                    }

                    if total == 0 {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(82.0, 82.0), Sense::hover());
                            ui.painter().circle_filled(
                                rect.center(),
                                41.0,
                                Color32::from_rgba_unmultiplied_const(88, 101, 242, 20),
                            );
                            widgets::paint_icon(
                                ui.painter(),
                                rect.shrink(24.0),
                                Icon::Queue,
                                ACCENT_LIGHT,
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Your queue is empty")
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.label(
                            RichText::new(
                                "Find a song or paste a playlist link to start building the queue.",
                            )
                            .size(13.0)
                            .color(MUTED),
                        );
                            ui.add_space(8.0);
                            if button(ui, "Find music", ButtonStyle::Primary, true).clicked() {
                                self.tab = Tab::Search;
                            }
                        });
                        ui.add_space(18.0);
                        return;
                    }

                    ui.label(
                        RichText::new(
                            "Drag the dots or use the arrows to reorder songs in the queue.",
                        )
                        .size(11.5)
                        .color(MUTED_2),
                    );
                    ui.add_space(2.0);
                    let page_size = state.queue.page_size.max(1) as usize;
                    let total_pages =
                        ((state.queue.items.len() + page_size - 1) / page_size).max(1);
                    if self.queue_page >= total_pages {
                        self.queue_page = total_pages - 1;
                    }
                    let page = self.queue_page;
                    let start = page * page_size;
                    let page_items: Vec<_> = state
                        .queue
                        .items
                        .iter()
                        .skip(start)
                        .take(page_size)
                        .cloned()
                        .collect();
                    let first_number = state.queue.songs_played + 1;
                    let last_number = state.queue.songs_played + state.queue.items.len() as i64;
                    let mut move_request: Option<(i64, i64)> = None;
                    let mut play_request: Option<i64> = None;
                    let mut remove_request: Option<i64> = None;
                    let mut add_to_modal: Option<PlaylistSong> = None;
                    let pagination_reserve = if total_pages > 1 { 46.0 } else { 4.0 };
                    let list_height = if self.page_scroll {
                        (page_items.len() as f32 * 64.0).clamp(120.0, 340.0)
                    } else {
                        (ui.available_height() - pagination_reserve - 4.0).max(110.0)
                    };
                    widgets::scrollable(ui, Id::new("queue-list-scroll"), list_height, |ui| {
                        for item in &page_items {
                            let current = item.current;
                            let row = Frame::new()
                                .fill(if current {
                                    Color32::from_rgba_unmultiplied_const(88, 101, 242, 24)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if current {
                                    Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied_const(88, 101, 242, 90),
                                    )
                                } else {
                                    Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied_const(255, 255, 255, 6),
                                    )
                                })
                                .corner_radius(14)
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.dnd_drag_source(
                                            Id::new(("queue-drag", item.number)),
                                            QueueDrag {
                                                number: item.number,
                                            },
                                            |ui| {
                                                let (drag_rect, _) = ui.allocate_exact_size(
                                                    vec2(18.0, 40.0),
                                                    Sense::hover(),
                                                );
                                                widgets::paint_icon(
                                                    ui.painter(),
                                                    drag_rect,
                                                    Icon::Drag,
                                                    MUTED_2,
                                                );
                                            },
                                        );
                                        let cover_resp = self.covers.draw(
                                            ui,
                                            &self.tx,
                                            ctx,
                                            item.song.cover_url().as_deref(),
                                            52.0,
                                            12,
                                        );
                                        let cover_click = ui.interact(
                                            cover_resp.rect,
                                            Id::new(("queue-cover", item.number)),
                                            if in_call {
                                                Sense::click()
                                            } else {
                                                Sense::hover()
                                            },
                                        );
                                        if cover_click.hovered() && in_call {
                                            ui.painter().rect_filled(
                                                cover_resp.rect,
                                                egui::CornerRadius::same(12),
                                                Color32::from_black_alpha(120),
                                            );
                                            widgets::paint_icon(
                                                ui.painter(),
                                                cover_resp.rect.shrink(15.0),
                                                Icon::Play,
                                                Color32::WHITE,
                                            );
                                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if cover_click.clicked() && in_call {
                                            play_request = Some(item.number);
                                        }
                                        ui.label(
                                            RichText::new(item.number.to_string())
                                                .size(11.5)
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
                                                    remove_request = Some(item.number);
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Save,
                                                    30.0,
                                                    item.song.song_id.is_some(),
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    if let Some(id) = item
                                                        .song
                                                        .song_id
                                                        .as_deref()
                                                        .filter(|id| !id.is_empty())
                                                    {
                                                        add_to_modal = Some(PlaylistSong::new(
                                                            id,
                                                            item.song.title_or_unknown(),
                                                            item.song.artist_or_unknown(),
                                                            item.song.cover_url(),
                                                        ));
                                                    }
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Down,
                                                    30.0,
                                                    item.number < last_number,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    move_request =
                                                        Some((item.number, item.number + 1));
                                                }
                                                if widgets::icon_button(
                                                    ui,
                                                    Icon::Up,
                                                    30.0,
                                                    item.number > first_number,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    move_request =
                                                        Some((item.number, item.number - 1));
                                                }
                                                ui.label(
                                                    RichText::new(format_time(
                                                        item.song.song_duration,
                                                    ))
                                                    .size(11.5)
                                                    .color(MUTED_2),
                                                );
                                                ui.with_layout(
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.vertical(|ui| {
                                                            ui.set_width(ui.available_width());
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(
                                                                        item.song
                                                                            .title_or_unknown(),
                                                                    )
                                                                    .size(13.5)
                                                                    .strong()
                                                                    .variation("wght", 600.0)
                                                                    .color(if current {
                                                                        Color32::from_rgb(
                                                                            204, 210, 255,
                                                                        )
                                                                    } else {
                                                                        TEXT
                                                                    }),
                                                                )
                                                                .truncate(),
                                                            );
                                                            let mut sub = item
                                                                .song
                                                                .artist_or_unknown()
                                                                .to_string();
                                                            if let Some(requester) = item
                                                                .requester_name
                                                                .as_deref()
                                                                .filter(|r| !r.is_empty())
                                                            {
                                                                sub.push_str(&format!(
                                                                    " · {requester}"
                                                                ));
                                                            }
                                                            ui.add(
                                                                Label::new(
                                                                    RichText::new(sub)
                                                                        .size(11.5)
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
                            if row_response.dnd_hover_payload::<QueueDrag>().is_some() {
                                ui.painter().rect_stroke(
                                    row_rect.shrink(1.0),
                                    egui::CornerRadius::same(14),
                                    Stroke::new(1.5, ACCENT_LIGHT),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if let Some(payload) = row_response.dnd_release_payload::<QueueDrag>() {
                                if payload.number != item.number {
                                    move_request = Some((payload.number, item.number));
                                }
                            }
                            ui.add_space(2.0);
                        }
                    });
                    if let Some(number) = play_request {
                        self.post(
                            ctx,
                            "/api/queue/play",
                            Some(serde_json::json!({ "number": number })),
                            ApiTag::Silent,
                        );
                    }
                    if let Some((number, to_number)) = move_request {
                        self.post(
                            ctx,
                            "/api/queue/move",
                            Some(serde_json::json!({
                                "number": number,
                                "to_number": to_number
                            })),
                            ApiTag::Silent,
                        );
                    }
                    if let Some(number) = remove_request {
                        self.post(
                            ctx,
                            "/api/queue/remove",
                            Some(serde_json::json!({ "number": number })),
                            ApiTag::Silent,
                        );
                    }
                    if let Some(song) = add_to_modal {
                        self.modal = ModalState::AddToPlaylist {
                            song,
                            new_name: String::new(),
                            error: None,
                        };
                    }

                    if total_pages > 1 {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        if widgets::icon_button(
                                            ui,
                                            Icon::Prev,
                                            34.0,
                                            page > 0,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.queue_page = page.saturating_sub(1);
                                        }
                                        let window_size = 5usize;
                                        let mut window_start = page.saturating_sub(2);
                                        if window_start + window_size > total_pages {
                                            window_start = total_pages.saturating_sub(window_size);
                                        }
                                        for page_index in window_start
                                            ..(window_start + window_size).min(total_pages)
                                        {
                                            let style = if page_index == page {
                                                ButtonStyle::Active
                                            } else {
                                                ButtonStyle::Ghost
                                            };
                                            if button(
                                                ui,
                                                &(page_index + 1).to_string(),
                                                style,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                self.queue_page = page_index;
                                            }
                                        }
                                        if widgets::icon_button(
                                            ui,
                                            Icon::Next,
                                            34.0,
                                            page + 1 < total_pages,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            self.queue_page = (page + 1).min(total_pages - 1);
                                        }
                                    });
                                },
                            );
                        });
                    }
                    ui.add_space(4.0);
                });
            },
        );
    }

    pub(crate) fn draw_search_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let in_call = state.in_call();
        let width = ui.available_width();
        let fixed_height = !self.page_scroll;
        let available_height = ui.available_height();
        ui.allocate_ui_with_layout(
            vec2(width, if fixed_height { available_height } else { 0.0 }),
            Layout::top_down(Align::Min),
            |ui| {
                if !in_call {
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied_const(251, 191, 36, 18))
                        .stroke(Stroke::new(
                            1.0,
                            Color32::from_rgba_unmultiplied_const(251, 191, 36, 80),
                        ))
                        .corner_radius(16)
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                                widgets::paint_icon(
                                    ui.painter(),
                                    rect,
                                    Icon::Headphones,
                                    Color32::from_rgb(251, 191, 36),
                                );
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("Not in a call").size(14.0).strong().variation("wght", 700.0));
                                    ui.add(
                                        Label::new(
                                            RichText::new(
                                                "You can't queue songs while the bot isn't connected to a voice channel. Join one from Discord with /join first.",
                                            )
                                            .size(12.5)
                                            .color(MUTED),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        });
                    ui.add_space(12.0);
                }

                let bottom_reserved = if state.voice.is_some() { 88.0 } else { 0.0 };
                let notice_reserved = if !in_call { 100.0 } else { 0.0 };
                let card_height = if fixed_height {
                    (available_height - bottom_reserved - notice_reserved - 12.0).max(200.0)
                } else {
                    0.0
                };
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), if fixed_height { card_height } else { 0.0 }),
                    Layout::top_down(Align::Min),
                    |ui| {
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if fixed_height {
                        let inner_height = (card_height - 40.0).max(160.0);
                        ui.set_min_height(inner_height);
                        ui.set_max_height(inner_height);
                    }
                    widgets::section_title(ui, Icon::Search, "Add to queue", None);
                    ui.add_space(8.0);
                    let avail = ui.available_width();
                    let mut submit = false;
                    ui.horizontal(|ui| {
                        let input_width = (avail - 120.0).max(140.0);
                        let input_frame = Frame::new()
                            .fill(crate::widgets::INPUT_BG)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(16)
                            .inner_margin(Margin::symmetric(12, 10));
                        let mut edit_response: Option<egui::Response> = None;
                        let before = self.search_query.clone();
                        input_frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui
                                    .allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                                widgets::paint_icon(
                                    ui.painter(),
                                    rect,
                                    Icon::Search,
                                    MUTED,
                                );
                                edit_response = Some(ui.add_sized(
                                    [input_width - 30.0, 22.0],
                                    egui::TextEdit::singleline(&mut self.search_query)
                                        .id(Id::new("search-query"))
                                        .frame(Frame::NONE)
                                        .hint_text("Song, artist, video URL or playlist link…")
                                        .desired_width(input_width - 30.0),
                                ));
                            });
                        });
                        let response = edit_response;
                        if self.search_query != before {
                            self.search_results.clear();
                            self.search_request = 0;
                            self.search_busy = false;
                        }
                        if response.is_some_and(|response| {
                            response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        }) {
                            submit = true;
                        }
                        let busy = self.search_busy || self.queue_add_busy;
                        let label = if self.search_busy {
                            "Searching…"
                        } else if self.queue_add_busy {
                            "Adding…"
                        } else {
                            "Search"
                        };
                        if button(
                            ui,
                            label,
                            ButtonStyle::Primary,
                            in_call && !busy && !self.search_query.trim().is_empty(),
                        )
                        .clicked()
                        {
                            submit = true;
                        }
                    });
                    if submit && in_call && !self.search_busy && !self.queue_add_busy {
                        let query = self.search_query.trim().to_string();
                        if !query.is_empty() {
                            let direct = query.contains("youtube.com")
                                || query.contains("youtu.be")
                                || !crate::views::parse_id_chain(&query).is_empty();
                            if direct {
                                self.queue_add_busy = true;
                                self.post(
                                    ctx,
                                    "/api/play",
                                    Some(serde_json::json!({ "query": query })),
                                    ApiTag::Play,
                                );
                            } else {
                                let request_id = self.next_search_id();
                                self.search_request = request_id;
                                self.search_busy = true;
                                self.search_results.clear();
                                ytdlp::spawn_search(
                                    self.tx.clone(),
                                    ctx.clone(),
                                    request_id,
                                    query,
                                );
                            }
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Search YouTube locally with yt-dlp to pick a result, then queue that video for the bot to download. You can also paste a song/playlist URL or comma-separated video IDs.",
                        )
                        .size(12.0)
                        .color(MUTED),
                    );
                    if self.search_busy {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Searching with yt-dlp…")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                    }
                    if !self.search_results.is_empty() {
                        ui.add_space(6.0);
                        let mut queue_hit: Option<crate::events::SearchHit> = None;
                        let results_height = if fixed_height {
                            (ui.available_height() - 6.0).max(100.0)
                        } else {
                            (self.search_results.len() as f32 * 58.0).clamp(58.0, 320.0)
                        };
                        widgets::scrollable(
                            ui,
                            Id::new("queue-search-results"),
                            results_height,
                            |ui| {
                                for hit in &self.search_results {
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
                                                    Some(&hit.cover),
                                                    40.0,
                                                    9,
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if button(
                                                            ui,
                                                            "+ Add to queue",
                                                            ButtonStyle::Active,
                                                            in_call && !self.queue_add_busy,
                                                        )
                                                        .clicked()
                                                        {
                                                            queue_hit = Some(hit.clone());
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
                                                                    ui.set_width(
                                                                        ui.available_width(),
                                                                    );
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
                        if let Some(hit) = queue_hit {
                            self.queue_add_busy = true;
                            self.post(
                                ctx,
                                "/api/play",
                                Some(serde_json::json!({
                                    "query": format!("https://www.youtube.com/watch?v={}", hit.id)
                                })),
                                ApiTag::Play,
                            );
                        }
                    }
                });
                    },
                );
                if let Some(voice) = &state.voice {
                    ui.add_space(14.0);
                    widgets::card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("Connected").size(14.0).strong().variation("wght", 700.0));
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!(
                                "Playback controls target {}.",
                                voice.label()
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    });
                }
                ui.add_space(4.0);
            },
        );
    }

    pub(crate) fn draw_mini_player(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let Some(song) = state.current_song() else {
            return;
        };
        let duration = state.duration().unwrap_or(0.0);
        let elapsed = self.elapsed();
        let fraction = if duration > 0.0 {
            (elapsed / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let width = ui.available_width();
        let (bar_rect, _) = ui.allocate_exact_size(vec2(width, 2.0), Sense::hover());
        ui.painter().rect_filled(
            bar_rect,
            egui::CornerRadius::ZERO,
            Color32::from_white_alpha(18),
        );
        if fraction > 0.0 {
            let fill_rect = egui::Rect::from_min_size(
                bar_rect.min,
                vec2(bar_rect.width() * fraction, bar_rect.height()),
            );
            ui.painter()
                .rect_filled(fill_rect, egui::CornerRadius::ZERO, ACCENT);
        }
        ui.horizontal_centered(|ui| {
            let main = ui
                .horizontal(|ui| {
                    self.covers
                        .draw(ui, &self.tx, ctx, song.cover_url().as_deref(), 40.0, 10);
                    ui.vertical(|ui| {
                        ui.add(
                            Label::new(
                                RichText::new(song.title_or_unknown())
                                    .size(12.5)
                                    .strong()
                                    .variation("wght", 700.0),
                            )
                            .truncate(),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(song.artist_or_unknown())
                                    .size(11.0)
                                    .color(MUTED),
                            )
                            .truncate(),
                        );
                    });
                })
                .response
                .interact(Sense::click());
            if main.clicked() {
                self.tab = Tab::Player;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Next, 38.0, state.in_call(), false).clicked() {
                    self.action(ctx, "/api/skip");
                }
                let icon = if state.status == "playing" {
                    Icon::Pause
                } else {
                    Icon::Play
                };
                if widgets::icon_button(ui, icon, 38.0, state.in_call(), false).clicked() {
                    self.action(ctx, "/api/toggle");
                }
            });
        });
    }
}

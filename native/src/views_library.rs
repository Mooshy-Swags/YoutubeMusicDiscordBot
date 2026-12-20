use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Label, Layout, Margin, RichText, Sense, Stroke,
    Ui, vec2,
};

use crate::app::{App, ModalState, QueueDragState, Tab};
use crate::config::PlaylistSong;
use crate::events::{ApiTag, ToastLevel};
use crate::models::{QueueItem, format_time};
use crate::widgets::{
    self, ACCENT, ACCENT_LIGHT, BORDER, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button,
};

pub(crate) fn paint_drag_ghost(
    ctx: &Context,
    covers: &mut crate::covers::CoverCache,
    tx: &std::sync::mpsc::Sender<crate::events::AppEvent>,
    title: &str,
    subtitle: &str,
    cover_url: Option<&str>,
    pointer: egui::Pos2,
    width: f32,
) {
    let height = 58.0;
    let rect = egui::Rect::from_min_size(
        pointer + vec2(14.0, -height * 0.5),
        vec2(width.max(220.0), height),
    );
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("song-drag-ghost"),
    ));
    painter.add(
        egui::Shadow {
            offset: [0, 12],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(125),
        }
        .as_shape(rect, egui::CornerRadius::same(14)),
    );
    painter.rect_filled(
        rect,
        egui::CornerRadius::same(14),
        Color32::from_rgb(35, 44, 63),
    );
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(14),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(124, 134, 255, 180)),
        egui::StrokeKind::Inside,
    );
    let cover_size = height - 12.0;
    let cover_rect = egui::Rect::from_center_size(
        egui::pos2(
            rect.left() + 8.0 + cover_size * 0.5,
            rect.center().y,
        ),
        vec2(cover_size, cover_size),
    );
    covers.paint_cover(&painter, tx, ctx, cover_url, cover_rect, 10, true);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(cover_rect.right() + 10.0, rect.top() + 4.0),
        egui::pos2(rect.right() - 12.0, rect.bottom() - 4.0),
    );
    widgets::paint_two_line(
        &painter,
        text_rect,
        title,
        subtitle,
        13.5,
        TEXT,
        11.5,
        MUTED,
    );
    ctx.set_cursor_icon(CursorIcon::Grabbing);
}

impl App {
    fn draw_queue_header_actions(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        state: &crate::models::State,
        total: i64,
    ) {
        if button(ui, "Add from playlist", ButtonStyle::Ghost, true).clicked() {
            self.modal = ModalState::AddFromPlaylist;
        }
        if total > 0 {
            if button(ui, "Export IDs", ButtonStyle::Ghost, true).clicked() {
                let ids: Vec<&str> = state
                    .queue
                    .items
                    .iter()
                    .filter_map(|item| {
                        item.song
                            .song_id
                            .as_deref()
                            .map(str::trim)
                            .filter(|id| !id.is_empty())
                    })
                    .collect();
                if ids.is_empty() {
                    self.add_toast("The queue has no video IDs to export.", ToastLevel::Info);
                } else {
                    self.modal = ModalState::ExportText {
                        title: "Export queue IDs".to_string(),
                        text: ids.join(","),
                    };
                }
            }
            if button(ui, "Save queue", ButtonStyle::Ghost, true).clicked() {
                let songs: Vec<PlaylistSong> = state
                    .queue
                    .items
                    .iter()
                    .filter_map(|item| {
                        let id = item
                            .song
                            .song_id
                            .as_deref()
                            .filter(|id| !id.trim().is_empty())?;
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
    }

    pub(crate) fn draw_queue_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let width = ui.available_width();
        let fixed_height = !self.page_scroll;
        let available_height = ui.available_height();
        let card_height = if fixed_height {
            // Account for the card's trailing layout spacing so the visual
            // top and bottom padding match.
            (available_height - 20.0).max(180.0)
        } else {
            0.0
        };
        const QUEUE_ROW_CONTENT: f32 = 52.0;
        const QUEUE_ROW_STEP: f32 = 66.0;
        let mut move_request: Option<(i64, i64)> = None;
        let mut ghost_item: Option<QueueItem> = None;
        let mut interject_downloads = false;
        ui.allocate_ui_with_layout(
            vec2(width, card_height),
            Layout::top_down(Align::Min),
            |ui| {
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if fixed_height {
                        let inner_height = (card_height - 40.0).max(170.0);
                        ui.set_min_height(inner_height);
                        ui.set_max_height(inner_height);
                    }
                    let total = state.queue.total;
                    let in_call = state.in_call();

                    let header_width = ui.available_width();
                    let compact_header = header_width < 680.0;
                    let draw_title = |ui: &mut Ui| {
                        ui.horizontal(|ui| {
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
                        });
                    };
                    if compact_header {
                        draw_title(ui);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            self.draw_queue_header_actions(ui, ctx, &state, total);
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            draw_title(ui);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.draw_queue_header_actions(ui, ctx, &state, total);
                            });
                        });
                    }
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
                                .shadow(egui::Shadow {
                                    offset: [0, 2],
                                    blur: 6,
                                    spread: 0,
                                    color: Color32::from_black_alpha(38),
                                })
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
                                                .unwrap_or_else(|| "Preparing download…".to_string());
                                            if batch.failed > 0 {
                                                sub.push_str(&format!(
                                                    " · {} failed",
                                                    batch.failed
                                                ));
                                            }
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(sub).size(11.5).color(MUTED));
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if widgets::button_sized(
                                                            ui,
                                                            "Interject",
                                                            ButtonStyle::Ghost,
                                                            true,
                                                            26.0,
                                                            10.0,
                                                            78.0,
                                                        )
                                                        .on_hover_text(
                                                            "Finish the current download, then stop remaining downloads",
                                                        )
                                                        .clicked()
                                                        {
                                                            interject_downloads = true;
                                                        }
                                                    },
                                                );
                                            });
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
                                if widgets::button_sized(
                                    ui,
                                    "Interject",
                                    ButtonStyle::Ghost,
                                    true,
                                    26.0,
                                    10.0,
                                    78.0,
                                )
                                .on_hover_text(
                                    "Finish the current download, then stop remaining downloads",
                                )
                                .clicked()
                                {
                                    interject_downloads = true;
                                }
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
                        RichText::new("Drag the dots to reorder songs in the queue.")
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
                    let mut play_request: Option<i64> = None;
                    let mut remove_request: Option<i64> = None;
                    let mut add_to_modal: Option<PlaylistSong> = None;
                    let pagination_reserve = if total_pages > 1 { 56.0 } else { 4.0 };
                    let list_height = if self.page_scroll {
                        (page_items.len() as f32 * 64.0).clamp(120.0, 340.0)
                    } else {
                        (ui.available_height() - pagination_reserve - 4.0).max(110.0)
                    };
                    let mut drag_state = self.queue_drag.clone().filter(|drag| {
                        drag.page == page
                            && page_items
                                .iter()
                                .any(|item| item.number == drag.source_number)
                    });
                    let mut new_drag: Option<QueueDragState> = None;
                    let mut finish_drag: Option<(QueueDragState, bool)> = None;

                    widgets::scrollable(ui, Id::new("queue-list-scroll"), list_height, |ui| {
                        let list_top = ui.cursor().top();
                        let pointer = ctx.pointer_interact_pos();
                        let pointer_down = ui.input(|i| i.pointer.primary_down());
                        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if let Some(drag) = drag_state.as_mut() {
                            if let Some(pointer) = pointer {
                                let count = page_items.len();
                                if count > 0 {
                                    let slot =
                                        ((pointer.y - list_top) / QUEUE_ROW_STEP).floor() as i64;
                                    drag.target_index = slot.clamp(0, count as i64 - 1) as usize;
                                }
                            }
                            if !pointer_down || escaped {
                                finish_drag = Some((drag.clone(), escaped));
                            }
                        }
                        let mut display_items = page_items.clone();
                        let mut dragging_number: Option<i64> = None;
                        if let Some(drag) = &drag_state {
                            if let Some(position) = display_items
                                .iter()
                                .position(|item| item.number == drag.source_number)
                            {
                                let item = display_items.remove(position);
                                let insert_at = drag.target_index.min(display_items.len());
                                display_items.insert(insert_at, item);
                                dragging_number = Some(drag.source_number);
                            }
                        }
                        if finish_drag.is_none() {
                            let active_number = dragging_number.or_else(|| {
                                new_drag.as_ref().map(|drag| drag.source_number)
                            });
                            if let Some(number) = active_number {
                                ghost_item = page_items
                                    .iter()
                                    .find(|item| item.number == number)
                                    .cloned();
                            }
                        }
                        for (display_index, item) in display_items.iter().enumerate() {
                            let current = item.current;
                            let is_source = dragging_number == Some(item.number);
                            ui.scope(|ui| {
                                if is_source {
                                    ui.multiply_opacity(0.32);
                                }
                                Frame::new()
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
                                            vec2(width, QUEUE_ROW_CONTENT),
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
                                                vec2(18.0, QUEUE_ROW_CONTENT),
                                                Sense::hover(),
                                            );
                                            rect
                                        } else {
                                            let (rect, response) = row_ui.allocate_exact_size(
                                                vec2(18.0, QUEUE_ROW_CONTENT),
                                                Sense::drag(),
                                            );
                                            if response.hovered() {
                                                ctx.set_cursor_icon(CursorIcon::Grab);
                                            }
                                            if drag_state.is_none()
                                                && (response.dragged() || response.drag_started())
                                            {
                                                let source_index = page_items
                                                    .iter()
                                                    .position(|candidate| {
                                                        candidate.number == item.number
                                                    })
                                                    .unwrap_or(0);
                                                new_drag = Some(QueueDragState {
                                                    source_number: item.number,
                                                    source_index,
                                                    target_index: source_index,
                                                    page,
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

                                        let cover_resp = self.covers.draw(
                                            &mut row_ui,
                                            &self.tx,
                                            ctx,
                                            item.song.cover_url().as_deref(),
                                            QUEUE_ROW_CONTENT,
                                            12,
                                        );
                                        let cover_click = row_ui.interact(
                                            cover_resp.rect,
                                            Id::new(("queue-cover", item.number)),
                                            if in_call && !is_source {
                                                Sense::click()
                                            } else {
                                                Sense::hover()
                                            },
                                        );
                                        if cover_click.hovered() && in_call && !is_source {
                                            row_ui.painter().rect_filled(
                                                cover_resp.rect,
                                                egui::CornerRadius::same(12),
                                                Color32::from_black_alpha(120),
                                            );
                                            widgets::paint_icon(
                                                row_ui.painter(),
                                                cover_resp.rect.shrink(15.0),
                                                Icon::Play,
                                                Color32::WHITE,
                                            );
                                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if cover_click.clicked() && in_call && !is_source {
                                            play_request = Some(item.number);
                                        }
                                        let (num_rect, _) = row_ui.allocate_exact_size(
                                            vec2(18.0, QUEUE_ROW_CONTENT),
                                            Sense::hover(),
                                        );
                                        row_ui.painter().text(
                                            num_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            (state.queue.songs_played
                                                + start as i64
                                                + display_index as i64
                                                + 1)
                                            .to_string(),
                                            egui::FontId::proportional(11.5),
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
                                                }
                                                let (duration_rect, _) = ui.allocate_exact_size(
                                                    vec2(42.0, QUEUE_ROW_CONTENT),
                                                    Sense::hover(),
                                                );
                                                ui.painter().text(
                                                    duration_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    format_time(item.song.song_duration),
                                                    egui::FontId::proportional(11.5),
                                                    MUTED_2,
                                                );
                                                let text_width = ui.available_width();
                                                let (text_rect, _) = ui.allocate_exact_size(
                                                    vec2(text_width, QUEUE_ROW_CONTENT),
                                                    Sense::hover(),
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
                                                    sub.push_str(&format!(" · {requester}"));
                                                }
                                                widgets::paint_two_line(
                                                    ui.painter(),
                                                    text_rect,
                                                    item.song.title_or_unknown(),
                                                    &sub,
                                                    13.5,
                                                    if current {
                                                        Color32::from_rgb(204, 210, 255)
                                                    } else {
                                                        TEXT
                                                    },
                                                    11.5,
                                                    MUTED,
                                                );
                                            },
                                        );
                                    })
                            });
                            ui.add_space(2.0);
                        }
                    });
                    if let Some((finished, cancelled)) = finish_drag {
                        if !cancelled
                            && finished.source_index != finished.target_index
                        {
                            let to_number = state.queue.songs_played
                                + start as i64
                                + finished.target_index as i64
                                + 1;
                            move_request = Some((finished.source_number, to_number));
                        }
                        self.queue_drag = None;
                    } else if let Some(new_drag) = new_drag {
                        self.queue_drag = Some(new_drag);
                    } else if let Some(drag) = drag_state {
                        self.queue_drag = Some(drag);
                    }
                    if let Some(number) = play_request {
                        self.post(
                            ctx,
                            "/api/queue/play",
                            Some(serde_json::json!({ "number": number })),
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
                        ui.add_space(8.0);
                        let window_size = 5usize;
                        let mut window_start = page.saturating_sub(2);
                        if window_start + window_size > total_pages {
                            window_start = total_pages.saturating_sub(window_size);
                        }
                        let window_end = (window_start + window_size).min(total_pages);
                        let page_count = (window_end - window_start) as f32;
                        let total_width = 36.0 * (2.0 + page_count)
                            + 8.0 * 2.0
                            + if page_count > 1.0 {
                                6.0 * (page_count - 1.0)
                            } else {
                                0.0
                            };
                        ui.horizontal(|ui| {
                            ui.add_space(((ui.available_width() - total_width) * 0.5).max(0.0));
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if widgets::icon_button(ui, Icon::Prev, 36.0, page > 0, false).clicked()
                            {
                                self.queue_page = page.saturating_sub(1);
                            }
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for page_index in window_start..window_end {
                                if widgets::page_button(
                                    ui,
                                    &(page_index + 1).to_string(),
                                    page_index == page,
                                )
                                .clicked()
                                {
                                    self.queue_page = page_index;
                                }
                            }
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if widgets::icon_button(
                                ui,
                                Icon::Next,
                                36.0,
                                page + 1 < total_pages,
                                false,
                            )
                            .clicked()
                            {
                                self.queue_page = (page + 1).min(total_pages - 1);
                            }
                        });
                    }
                    ui.add_space(4.0);
                });
            },
        );
        if let Some(item) = ghost_item {
            if let Some(pointer) = ctx.pointer_interact_pos() {
                paint_drag_ghost(
                    ctx,
                    &mut self.covers,
                    &self.tx,
                    item.song.title_or_unknown(),
                    item.song.artist_or_unknown(),
                    item.song.cover_url().as_deref(),
                    pointer,
                    width.min(360.0),
                );
            }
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
        if interject_downloads {
            self.post(ctx, "/api/downloads/interject", None, ApiTag::InterjectDownloads);
        }
    }

    pub(crate) fn draw_search_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let in_call = state.in_call();
        let available_height = ui.available_height();
        {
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
                                ui.label(
                                    RichText::new("Not in a call")
                                        .size(14.0)
                                        .strong()
                                        .variation("wght", 700.0),
                                );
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

            let max_results_height = if self.page_scroll {
                320.0
            } else {
                // Leave equal top/bottom breathing room so the card never
                // touches the bottom edge of the window.
                (available_height - 220.0).clamp(120.0, 680.0)
            };
            widgets::card(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, Icon::Search, "Add to queue", None);
                ui.add_space(14.0);
                let avail = ui.available_width();
                let mut submit = false;
                let button_w = 108.0f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let input_width = (avail - button_w - 10.0 - 28.0).max(120.0);
                    let before = self.search_query.clone();
                    let response = widgets::search_input(
                        ui,
                        Id::new("search-query"),
                        &mut self.search_query,
                        "Song, artist, video URL or playlist link…",
                        input_width,
                    );
                    if self.search_query != before {
                        self.search_results.clear();
                        self.search_request = 0;
                        self.search_busy = false;
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                    if widgets::button_sized(
                        ui,
                        label,
                        ButtonStyle::Primary,
                        in_call && !busy && !self.search_query.trim().is_empty(),
                        48.0,
                        28.0,
                        button_w,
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
                            crate::ytdlp::spawn_search(
                                self.tx.clone(),
                                ctx.clone(),
                                request_id,
                                query,
                            );
                        }
                    }
                }
                ui.add_space(14.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width().min(560.0), 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "Search YouTube locally with yt-dlp to pick a result, then queue that video for the bot to download. You can also paste a song/playlist URL or comma-separated video IDs.",
                                )
                                .size(13.0)
                                .color(MUTED),
                            )
                            .wrap(),
                        );
                    },
                );
                if self.search_busy {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Searching with yt-dlp…")
                                .size(12.5)
                                .color(MUTED),
                        );
                    });
                }
                if !self.search_results.is_empty() {
                    ui.add_space(10.0);
                    let mut queue_hit: Option<crate::events::SearchHit> = None;
                    let mut playlist_hit: Option<crate::events::SearchHit> = None;
                    widgets::scrollable_fit(
                        ui,
                        Id::new("queue-search-results"),
                        max_results_height,
                        |ui| {
                            for hit in &self.search_results {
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
                                            vec2(width, 40.0),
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
                                            Some(&hit.cover),
                                            40.0,
                                            9,
                                        );
                                        row_ui.with_layout(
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
                                                if button(
                                                    ui,
                                                    "+ Add to playlist",
                                                    ButtonStyle::Ghost,
                                                    !hit.id.trim().is_empty(),
                                                )
                                                .clicked()
                                                {
                                                    playlist_hit = Some(hit.clone());
                                                }
                                                let (duration_rect, _) = ui.allocate_exact_size(
                                                    vec2(40.0, 40.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().text(
                                                    duration_rect.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    format_time(hit.duration),
                                                    egui::FontId::proportional(11.0),
                                                    MUTED_2,
                                                );
                                                let text_width = ui.available_width();
                                                let (text_rect, _) = ui.allocate_exact_size(
                                                    vec2(text_width, 40.0),
                                                    Sense::hover(),
                                                );
                                                widgets::paint_two_line(
                                                    ui.painter(),
                                                    text_rect,
                                                    &hit.title,
                                                    &format!("{} · {}", hit.artist, hit.id),
                                                    12.5,
                                                    TEXT,
                                                    11.0,
                                                    MUTED,
                                                );
                                            },
                                        );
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
                    if let Some(hit) = playlist_hit {
                        self.modal = ModalState::AddToPlaylist {
                            song: PlaylistSong::new(
                                hit.id,
                                hit.title,
                                hit.artist,
                                Some(hit.cover),
                            ),
                            new_name: String::new(),
                            error: None,
                        };
                    }
                }
            });
        }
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

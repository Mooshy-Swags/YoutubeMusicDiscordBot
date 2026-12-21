use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use egui::{
    Align, Align2, CentralPanel, Color32, Context, Frame, Id, Layout, Margin, Modal, RichText,
    ScrollArea, Sense, Stroke, Ui, vec2,
};

use crate::app::{App, IdImportTarget, ModalState};
use crate::config::Playlist;
use crate::events::{ResolveTarget, ToastLevel};
use crate::models::format_time;
use crate::widgets::{
    self, ACCENT, ACCENT_LIGHT, BG, BORDER, BORDER_STRONG, ButtonStyle, DANGER, DANGER_SOFT,
    Icon, MUTED, MUTED_2, TEXT, TOAST_BG, button, text_input,
};
use crate::ytdlp::{spawn_fetch_playlist, spawn_resolve_ids};

impl App {
    fn draw_playlist_picker_rows(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        id_salt: &str,
        max_height: f32,
    ) -> Option<String> {
        let playlists = self.playlists.playlists.clone();
        if playlists.is_empty() {
            return None;
        }
        let mut chosen: Option<String> = None;
        let list_height = (playlists.len() as f32 * 66.0).clamp(64.0, max_height);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), list_height),
            Layout::top_down(Align::Min),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(id_salt)
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for playlist in &playlists {
                            let row = Frame::new()
                                .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 6))
                                .stroke(Stroke::new(1.0, BORDER))
                                .corner_radius(14)
                                .inner_margin(Margin::symmetric(8, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let width = ui.available_width();
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        vec2(width, 44.0),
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
                                        44.0,
                                        10,
                                    );
                                    let text_width = row_ui.available_width();
                                    let (text_rect, _) = row_ui.allocate_exact_size(
                                        vec2(text_width, 44.0),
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
                                });
                            if row
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                chosen = Some(playlist.id.clone());
                            }
                            ui.add_space(3.0);
                        }
                    });
            },
        );
        chosen
    }


    pub(crate) fn draw_login(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| {
                widgets::paint_app_background(ui);
                let card_width = ((ui.available_width() - 28.0).max(280.0)).min(440.0);
                let input_width = (card_width - 84.0).max(120.0);
                let viewport_height = ui.available_height();
                let estimated_height = if self.login_show_server { 380.0 } else { 300.0 };
                let top_space = ((viewport_height - estimated_height) * 0.5).max(20.0);
                ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(top_space);
                        ui.allocate_ui_with_layout(
                            vec2(card_width, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                widgets::card(ui, |ui| {
                                    ui.set_width((card_width - 40.0).max(200.0));
                                    ui.horizontal(|ui| {
                                        widgets::logo_mark(ui, 48.0);
                                        ui.add_space(4.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new("Discord Music Remote")
                                                    .size(20.0)
                                                    .strong().variation("wght", 700.0),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "Control the bot's queue from any device on your tailnet.",
                                                )
                                                .size(12.5)
                                                .color(MUTED),
                                            );
                                        });
                                    });
                                    if let Some(notice) = &self.login_notice {
                                        ui.add_space(8.0);
                                        Frame::new()
                                            .fill(DANGER_SOFT)
                                            .corner_radius(12)
                                            .inner_margin(Margin::symmetric(12, 9))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(notice)
                                                        .size(12.5)
                                                        .color(Color32::from_rgb(254, 202, 202)),
                                                );
                                            });
                                    }
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("Password or access token")
                                            .size(12.0)
                                            .color(MUTED),
                                    );
                                    let secret_response = text_input(
                                        ui,
                                        Id::new("login-secret"),
                                        &mut self.login_secret,
                                        "Master password or personal token",
                                        input_width,
                                        true,
                                    );
                                    let mut submit = secret_response.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if ui
                                        .link(
                                            RichText::new(if self.login_show_server {
                                                "Hide server address"
                                            } else {
                                                "Server address"
                                            })
                                            .size(12.0)
                                            .color(ACCENT_LIGHT),
                                        )
                                        .clicked()
                                    {
                                        self.login_show_server = !self.login_show_server;
                                    }
                                    if self.login_show_server {
                                        ui.label(
                                            RichText::new("Server address")
                                                .size(12.0)
                                                .color(MUTED),
                                        );
                                        let server_response = text_input(
                                            ui,
                                            Id::new("login-server"),
                                            &mut self.login_server,
                                            "http://192.168.1.126:8765",
                                            input_width,
                                            false,
                                        );
                                        submit |= server_response.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    }
                                    if let Some(error) = &self.login_error {
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(error)
                                                .size(12.5)
                                                .color(DANGER),
                                        );
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let label = if self.login_busy {
                                            "Connecting…"
                                        } else {
                                            "Connect"
                                        };
                                        if button(ui, label, ButtonStyle::Primary, !self.login_busy)
                                            .clicked()
                                        {
                                            submit = true;
                                        }
                                        if self.login_is_add && self.config.is_some() {
                                            if button(ui, "Cancel", ButtonStyle::Ghost, !self.login_busy)
                                                .clicked()
                                            {
                                                self.cancel_add_connection();
                                            }
                                        }
                                    });
                                    if submit {
                                        self.submit_login(&ctx.clone());
                                    }
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(
                                            "Use the shared master password from API_MASTER_PASSWORD, or a personal token from API_TOKENS (discord_user_id:token).",
                                        )
                                        .size(11.5)
                                        .color(MUTED_2),
                                    );
                                });
                            },
                        );
                        ui.add_space(28.0);
                    });
                });
            });
    }

    pub(crate) fn draw_boot(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        CentralPanel::default()
            .frame(Frame::new().fill(BG))
            .show(ui, |ui| {
                widgets::paint_app_background(ui);
                ui.vertical_centered(|ui| {
                    ui.add_space(((ctx.content_rect().height() - 140.0) * 0.5).max(24.0));
                    widgets::logo_mark(ui, 56.0);
                    ui.add_space(14.0);
                    ui.spinner();
                    ui.add_space(8.0);
                    let text = if self.ws_status == crate::events::WsStatus::Connecting {
                        "Connecting to the bot…"
                    } else {
                        "Waiting for the bot…"
                    };
                    ui.label(RichText::new(text).size(14.0).color(MUTED));
                    ui.add_space(14.0);
                    if button(ui, "Log out", ButtonStyle::Ghost, true).clicked() {
                        self.logout(&ctx, None);
                    }
                });
            });
    }

    pub(crate) fn draw_toasts(&mut self, ctx: &Context) {
        if self.toasts.is_empty() {
            return;
        }
        let mut dismissed = Vec::new();
        let mut undo_actions: Vec<crate::app::ToastAction> = Vec::new();
        egui::Area::new(Id::new("toasts"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -16.0))
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.vertical(|ui| {
                    for toast in &self.toasts {
                        let (accent, bg) = match toast.level {
                            ToastLevel::Info => (ACCENT_LIGHT, TOAST_BG),
                            ToastLevel::Success => (Color32::from_rgb(74, 222, 128), TOAST_BG),
                            ToastLevel::Error => (DANGER, Color32::from_rgb(45, 24, 28)),
                        };
                        Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(1.0, accent))
                            .corner_radius(12)
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&toast.message).size(12.5).color(TEXT),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(action) = &toast.action {
                                        if widgets::button_sized(
                                            ui,
                                            "Undo",
                                            ButtonStyle::Active,
                                            true,
                                            26.0,
                                            10.0,
                                            54.0,
                                        )
                                        .clicked()
                                        {
                                            undo_actions.push(action.clone());
                                            dismissed.push(toast.id);
                                        }
                                    }
                                    if widgets::icon_close(ui) {
                                        dismissed.push(toast.id);
                                    }
                                });
                            });
                    }
                });
            });
        if !dismissed.is_empty() {
            self.toasts.retain(|toast| !dismissed.contains(&toast.id));
        }
        for action in undo_actions {
            match action {
                crate::app::ToastAction::UndoPlaylistRemove {
                    playlist_id,
                    index,
                    song,
                } => self.undo_playlist_remove(&playlist_id, index, song),
            }
        }
    }

    pub(crate) fn draw_prompt(&mut self, ctx: &Context) {
        let Some(prompt) = self
            .state
            .as_ref()
            .and_then(|state| state.prompts.first())
            .cloned()
        else {
            return;
        };
        let prompt_count = self
            .state
            .as_ref()
            .map(|state| state.prompts.len())
            .unwrap_or(1);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let remaining = (prompt.expires_at - now).max(0.0);
        let total = (prompt.expires_at - prompt.created_at).max(0.1);
        let percent = ((remaining / total) * 100.0).clamp(0.0, 100.0) as f32;
        let geo = prompt.kind == "geo";
        let replacement = prompt.kind == "replacement";
        let failed = geo || replacement;
        let mut answer: Option<usize> = None;
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let modal_frame = Frame::new()
            .fill(crate::widgets::CARD)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(20)
            .inner_margin(Margin::same(22))
            .shadow(egui::Shadow {
                offset: [0, 18],
                blur: 46,
                spread: 0,
                color: Color32::from_black_alpha(130),
            });
        egui::Modal::new(Id::new("prompt-dialog"))
            .frame(modal_frame)
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let mut eyebrow_text = if replacement {
                            "Video failed".to_string()
                        } else if geo {
                            "Geo-blocked video".to_string()
                        } else {
                            "Search results".to_string()
                        };
                        if prompt_count > 1 {
                            eyebrow_text.push_str(&format!(" · 1 of {prompt_count}"));
                        }
                        widgets::eyebrow(ui, &eyebrow_text);
                        ui.label(
                            RichText::new(if replacement {
                                "Pick a replacement"
                            } else if geo {
                                "Pick a different upload"
                            } else {
                                "Choose a result"
                            })
                            .size(20.0)
                            .strong()
                            .variation("wght", 700.0),
                        );
                        ui.label(
                            RichText::new(format!("“{}”", prompt.query))
                                .size(13.0)
                                .color(MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if widgets::icon_button(ui, Icon::Close, 36.0, true, false).clicked() {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(6.0);
                widgets::progress_bar(ui, percent / 100.0, 4.0, ACCENT);
                ui.label(
                    RichText::new(if prompt.auto_pick {
                        format!(
                            "Auto-selecting the first result in {}s",
                            remaining.ceil() as i64
                        )
                    } else {
                        format!("Expires in {}s", remaining.ceil() as i64)
                    })
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(4.0);
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (index, option) in prompt.options.iter().enumerate() {
                        let row = Frame::new()
                            .fill(Color32::from_rgba_unmultiplied_const(255, 255, 255, 6))
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(14)
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}", index + 1))
                                            .size(12.0)
                                            .color(MUTED_2),
                                    );
                                    self.covers.draw(
                                        ui,
                                        &self.tx,
                                        ctx,
                                        option.cover_url().as_deref(),
                                        44.0,
                                        10,
                                    );
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(if option.song_name.is_empty() {
                                                    "Unknown title"
                                                } else {
                                                    &option.song_name
                                                })
                                                .size(13.5)
                                                .strong()
                                                .variation("wght", 700.0),
                                            )
                                            .wrap(),
                                        );
                                        ui.label(
                                            RichText::new(if option.song_artist.is_empty() {
                                                "Unknown artist"
                                            } else {
                                                &option.song_artist
                                            })
                                            .size(12.0)
                                            .color(MUTED),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format_time(option.song_duration))
                                                .size(12.0)
                                                .color(MUTED_2),
                                        );
                                    });
                                });
                            });
                        if row
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            answer = Some(index);
                        }
                        ui.add_space(2.0);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let label = if failed { "Skip song" } else { "Cancel" };
                    if button(ui, label, ButtonStyle::Ghost, true).clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some(index) = answer {
            self.post(
                ctx,
                &format!("/api/prompts/{}", prompt.id),
                Some(serde_json::json!({ "index": index })),
                crate::events::ApiTag::Silent,
            );
        } else if cancel {
            self.delete(ctx, &format!("/api/prompts/{}", prompt.id));
        }
    }

    pub(crate) fn draw_settings(&mut self, ctx: &Context) {
        if !self.show_settings {
            return;
        }
        let state = self.state.clone();
        let server_url = self
            .config
            .as_ref()
            .map(|config| config.server_url.clone())
            .unwrap_or_default();
        let mut close = false;
        let mut logout = false;
        let mut switch_server: Option<String> = None;
        let mut add_connection = false;
        let connections = self.connections.connections.clone();
        let modal_frame = Frame::new()
            .fill(crate::widgets::CARD)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(20)
            .inner_margin(Margin::same(22))
            .shadow(egui::Shadow {
                offset: [0, 18],
                blur: 46,
                spread: 0,
                color: Color32::from_black_alpha(130),
            });
        egui::Modal::new(Id::new("settings-dialog"))
            .frame(modal_frame)
            .show(ctx, |ui| {
                ui.set_width(430.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Settings")
                            .size(19.0)
                            .strong()
                            .variation("wght", 700.0),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if widgets::icon_button(ui, Icon::Close, 34.0, true, false).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(8.0);
                let rows: Vec<(&str, String)> = vec![
                    (
                        "Signed in as",
                        state
                            .as_ref()
                            .and_then(|s| s.user.as_ref())
                            .and_then(|user| {
                                user.display_name
                                    .clone()
                                    .or_else(|| user.id.map(|id| format!("User {id}")))
                            })
                            .unwrap_or_else(|| "Signed in".to_string()),
                    ),
                    ("Server", server_url.clone()),
                    (
                        "Voice",
                        state
                            .as_ref()
                            .and_then(|s| s.voice.as_ref())
                            .map(|voice| voice.label())
                            .unwrap_or_else(|| "Not in a call".to_string()),
                    ),
                    ("Connection", self.ws_status.label().to_string()),
                ];
                for (label, value) in rows {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(110.0, 20.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.label(RichText::new(label).size(12.0).color(MUTED));
                            },
                        );
                        ui.add(
                            egui::Label::new(RichText::new(value).size(13.0).color(TEXT)).wrap(),
                        );
                    });
                    ui.add_space(2.0);
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Connection").size(12.0).color(MUTED));
                egui::ComboBox::from_id_salt("settings-server-dropdown")
                    .width(370.0)
                    .selected_text(
                        RichText::new(crate::app::display_server_label(&server_url))
                            .size(12.5)
                            .color(TEXT),
                    )
                    .show_ui(ui, |ui| {
                        for connection in &connections {
                            if ui
                                .selectable_label(
                                    connection.server_url == server_url,
                                    crate::app::display_server_label(&connection.server_url),
                                )
                                .clicked()
                            {
                                switch_server = Some(connection.server_url.clone());
                            }
                        }
                        if !connections.is_empty() {
                            ui.separator();
                        }
                        if ui.selectable_label(false, "Add new connection…").clicked() {
                            add_connection = true;
                        }
                    });
                ui.add_space(8.0);
                ui.label(RichText::new("Lyrics").size(12.0).color(MUTED));
                let mut show_lyrics = self.pref_lyrics_enabled;
                if ui
                    .checkbox(
                        &mut show_lyrics,
                        RichText::new("Show lyrics").size(13.0).color(TEXT),
                    )
                    .changed()
                {
                    self.toggle_lyrics(ctx, show_lyrics);
                }
                ui.label(RichText::new("Lyrics highlighting").size(12.0).color(MUTED));
                let mut per_char_cjk = self.lyrics_per_char_cjk;
                if ui
                    .checkbox(
                        &mut per_char_cjk,
                        RichText::new("Per-character CJK lyrics").size(13.0).color(TEXT),
                    )
                    .changed()
                {
                    self.lyrics_per_char_cjk = per_char_cjk;
                    self.connections.lyrics_per_char_cjk = per_char_cjk;
                    self.connections.save();
                    ctx.request_repaint();
                }
                let mut letter_by_letter = self.lyrics_letter_by_letter;
                if ui
                    .checkbox(
                        &mut letter_by_letter,
                        RichText::new("Letter-by-letter for all languages")
                            .size(13.0)
                            .color(TEXT),
                    )
                    .changed()
                {
                    self.lyrics_letter_by_letter = letter_by_letter;
                    self.connections.lyrics_letter_by_letter = letter_by_letter;
                    self.connections.save();
                    ctx.request_repaint();
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(110.0, 20.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.label(
                                RichText::new("Undo notification")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        },
                    );
                    let mut seconds = self.undo_toast_seconds;
                    let response = ui.add(
                        egui::Slider::new(
                            &mut seconds,
                            crate::config::UNDO_TOAST_MIN..=crate::config::UNDO_TOAST_MAX,
                        )
                        .fixed_decimals(0)
                        .suffix(" s")
                        .show_value(true),
                    );
                    if response.changed() {
                        self.undo_toast_seconds = seconds.clamp(
                            crate::config::UNDO_TOAST_MIN,
                            crate::config::UNDO_TOAST_MAX,
                        );
                        self.connections.undo_toast_seconds = self.undo_toast_seconds;
                        self.connections.save();
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if button(ui, "Close", ButtonStyle::Ghost, true).clicked() {
                        close = true;
                    }
                    if button(ui, "Log out", ButtonStyle::Danger, true).clicked() {
                        logout = true;
                    }
                });
            });
        if let Some(server_url) = switch_server {
            self.switch_connection(ctx, &server_url);
        } else if add_connection {
            self.open_add_connection();
        } else if logout {
            self.logout(ctx, None);
        } else if close {
            self.show_settings = false;
        }
    }

    pub(crate) fn draw_modals(&mut self, ctx: &Context) {
        self.draw_settings(ctx);
        if self.show_settings {
            return;
        }
        let modal = std::mem::replace(&mut self.modal, ModalState::None);
        match modal {
            ModalState::None => {}
            ModalState::NewPlaylist {
                mut name,
                mut error,
            } => {
                let mut keep = true;
                let mut close = false;
                let mut action: Option<u8> = None;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                Modal::new(Id::new("new-playlist-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("New playlist")
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Name the playlist, then choose how to start it.")
                                .size(12.0)
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("Playlist name").size(12.0).color(MUTED));
                        text_input(
                            ui,
                            Id::new("new-playlist-name"),
                            &mut name,
                            "New playlist",
                            390.0,
                            false,
                        );
                        if let Some(err) = &error {
                            ui.label(RichText::new(err).size(12.0).color(DANGER));
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("Start with").size(12.0).color(MUTED));
                        if widgets::full_width_button(ui, "Start fresh", ButtonStyle::Primary, true)
                            .clicked()
                        {
                            action = Some(0);
                        }
                        if widgets::full_width_button(ui, "Import queue", ButtonStyle::Ghost, true)
                            .clicked()
                        {
                            action = Some(1);
                        }
                        if widgets::full_width_button(ui, "Import IDs", ButtonStyle::Ghost, true)
                            .clicked()
                        {
                            action = Some(2);
                        }
                        if widgets::full_width_button(
                            ui,
                            "Import from YouTube playlist",
                            ButtonStyle::Ghost,
                            true,
                        )
                        .clicked()
                        {
                            action = Some(3);
                        }
                        ui.add_space(2.0);
                        if widgets::full_width_button(ui, "Cancel", ButtonStyle::Ghost, true)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                if close {
                    keep = false;
                }
                if let Some(action) = action {
                    let requested = name.trim().to_string();
                    let playlist_name = if requested.is_empty() {
                        self.unique_playlist_name("New playlist")
                    } else {
                        requested.clone()
                    };
                    match action {
                        0 => {
                            let playlist = Playlist::new(playlist_name.clone(), Vec::new());
                            let id = playlist.id.clone();
                            self.playlists.playlists.push(playlist);
                            self.playlists.save();
                            self.selected_playlist = Some(id);
                            self.add_toast(
                                format!("Created “{playlist_name}”"),
                                ToastLevel::Success,
                            );
                            keep = false;
                        }
                        1 => {
                            let state = self.state.clone();
                            let songs: Vec<crate::config::PlaylistSong> = state
                                .as_ref()
                                .map(|state| {
                                    state
                                        .queue
                                        .items
                                        .iter()
                                        .filter_map(|item| {
                                            let id = item
                                                .song
                                                .song_id
                                                .as_deref()
                                                .filter(|id| !id.trim().is_empty())?;
                                            Some(crate::config::PlaylistSong::new(
                                                id,
                                                item.song.title_or_unknown(),
                                                item.song.artist_or_unknown(),
                                                item.song.cover_url(),
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            if songs.is_empty() {
                                error = Some(
                                    "The queue is empty — start fresh or choose another import."
                                        .to_string(),
                                );
                            } else {
                                let count = songs.len();
                                let playlist = Playlist::new(playlist_name.clone(), songs);
                                let id = playlist.id.clone();
                                self.playlists.playlists.push(playlist);
                                self.playlists.save();
                                self.selected_playlist = Some(id);
                                self.add_toast(
                                    format!("Created “{playlist_name}” ({count} songs)"),
                                    ToastLevel::Success,
                                );
                                keep = false;
                            }
                        }
                        2 => {
                            self.modal = ModalState::ImportIds {
                                target: IdImportTarget::NewPlaylist,
                                ids_text: String::new(),
                                name: requested,
                                error: None,
                            };
                            keep = false;
                        }
                        3 => {
                            self.modal = ModalState::ImportYoutube {
                                url: String::new(),
                                name: requested,
                                error: None,
                            };
                            keep = false;
                        }
                        _ => {}
                    }
                }
                if keep {
                    self.modal = ModalState::NewPlaylist { name, error };
                }
            }
            ModalState::AddFromPlaylist => {
                let mut close = false;
                let mut load_id: Option<String> = None;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                let playlists = self.playlists.playlists.clone();
                Modal::new(Id::new("add-from-playlist-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Add from playlist")
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Choose a playlist to add to the end of the queue.")
                                .size(12.0)
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        if playlists.is_empty() {
                            ui.label(
                                RichText::new(
                                    "No playlists yet. Create one in the Playlists tab first.",
                                )
                                .size(12.5)
                                .color(MUTED),
                            );
                        } else {
                            let list_height = (playlists.len() as f32 * 66.0).clamp(64.0, 330.0);
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), list_height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("queue-add-playlist-list")
                                        .max_height(list_height)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            for playlist in &playlists {
                                                let row = Frame::new()
                                                    .fill(Color32::from_rgba_unmultiplied_const(
                                                        255, 255, 255, 6,
                                                    ))
                                                    .stroke(Stroke::new(1.0, BORDER))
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
                                                                44.0,
                                                                10,
                                                            );
                                                            ui.vertical(|ui| {
                                                                ui.label(
                                                                    RichText::new(&playlist.name)
                                                                        .size(13.5)
                                                                        .strong()
                                                                        .variation("wght", 700.0),
                                                                );
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "{} song{}",
                                                                        playlist.songs.len(),
                                                                        if playlist.songs.len() == 1
                                                                        {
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
                                                if row
                                                    .response
                                                    .interact(Sense::click())
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    load_id = Some(playlist.id.clone());
                                                }
                                                ui.add_space(3.0);
                                            }
                                        });
                                },
                            );
                        }
                        ui.add_space(4.0);
                        if button(ui, "Close", ButtonStyle::Ghost, true).clicked() {
                            close = true;
                        }
                    });
                let selected_playlist = load_id.is_some();
                if let Some(playlist_id) = load_id {
                    if let Some(playlist) = self.playlists.find(&playlist_id).cloned() {
                        let chain = playlist.id_chain();
                        if chain.is_empty() {
                            self.add_toast("This playlist has no video IDs.", ToastLevel::Info);
                        } else {
                            self.import_queue(
                                ctx,
                                chain,
                                "append",
                                playlist.name.clone(),
                            );
                            self.add_toast(
                                format!("Adding “{}” to the queue…", playlist.name),
                                ToastLevel::Info,
                            );
                        }
                    }
                    close = true;
                }
                if !close && !selected_playlist {
                    self.modal = ModalState::AddFromPlaylist;
                }
            }
            ModalState::AddToPlaylist {
                song,
                mut new_name,
                mut error,
            } => {
                let mut keep = true;
                let mut close = false;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                let mut add_to: Option<String> = None;
                let mut create_new = false;
                Modal::new(Id::new("add-to-playlist"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Add to playlist")
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            self.covers.draw(
                                ui,
                                &self.tx,
                                ctx,
                                song.cover_url().as_deref(),
                                46.0,
                                10,
                            );
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(song.display_title())
                                            .size(13.5)
                                            .strong()
                                            .variation("wght", 700.0),
                                    )
                                    .wrap(),
                                );
                                ui.label(
                                    RichText::new(song.display_artist()).size(12.0).color(MUTED),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        if !self.playlists.playlists.is_empty() {
                            ui.label(RichText::new("Existing playlists").size(12.0).color(MUTED));
                            if let Some(id) =
                                self.draw_playlist_picker_rows(ui, ctx, "add-to-playlist-rows", 190.0)
                            {
                                add_to = Some(id);
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("New playlist").size(12.0).color(MUTED));
                        text_input(
                            ui,
                            Id::new("add-to-playlist-name"),
                            &mut new_name,
                            "Playlist name",
                            380.0,
                            false,
                        );
                        if let Some(err) = &error {
                            ui.label(RichText::new(err).size(12.0).color(DANGER));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, "Create & add", ButtonStyle::Primary, true).clicked() {
                                create_new = true;
                            }
                            if button(ui, "Cancel", ButtonStyle::Ghost, true).clicked() {
                                close = true;
                            }
                        });
                    });
                if let Some(playlist_id) = add_to {
                    let playlist_name = self
                        .playlists
                        .find(&playlist_id)
                        .map(|playlist| playlist.name.clone())
                        .unwrap_or_else(|| "playlist".to_string());
                    if let Some(playlist) = self.playlists.find_mut(&playlist_id) {
                        playlist.songs.push(song.clone());
                    }
                    self.playlists.save();
                    self.add_toast(format!("Added to “{playlist_name}”"), ToastLevel::Success);
                    keep = false;
                } else if create_new {
                    let name = new_name.trim();
                    if name.is_empty() {
                        error = Some("Enter a playlist name.".to_string());
                    } else {
                        let playlist = Playlist::new(name, vec![song.clone()]);
                        let id = playlist.id.clone();
                        let playlist_name = playlist.name.clone();
                        self.playlists.playlists.push(playlist);
                        self.playlists.save();
                        self.selected_playlist = Some(id);
                        self.add_toast(format!("Created “{playlist_name}”"), ToastLevel::Success);
                        keep = false;
                    }
                }
                if close {
                    keep = false;
                }
                if keep {
                    self.modal = ModalState::AddToPlaylist {
                        song,
                        new_name,
                        error,
                    };
                }
            }
            ModalState::SaveQueue {
                songs,
                mut new_name,
            } => {
                let mut keep = true;
                let mut close = false;
                let mut add_to: Option<String> = None;
                let mut create_new = false;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                Modal::new(Id::new("save-queue-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(440.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Save queue ({} songs)", songs.len()))
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        if !self.playlists.playlists.is_empty() {
                            ui.label(RichText::new("Add to existing").size(12.0).color(MUTED));
                            if let Some(id) =
                                self.draw_playlist_picker_rows(ui, ctx, "save-queue-rows", 190.0)
                            {
                                add_to = Some(id);
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("New playlist").size(12.0).color(MUTED));
                        text_input(
                            ui,
                            Id::new("save-queue-name"),
                            &mut new_name,
                            "Playlist name",
                            380.0,
                            false,
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, "Create playlist", ButtonStyle::Primary, true).clicked() {
                                create_new = true;
                            }
                            if button(ui, "Cancel", ButtonStyle::Ghost, true).clicked() {
                                close = true;
                            }
                        });
                    });
                if let Some(playlist_id) = add_to {
                    let name = self
                        .playlists
                        .find(&playlist_id)
                        .map(|playlist| playlist.name.clone())
                        .unwrap_or_else(|| "playlist".to_string());
                    let added = songs.len();
                    if let Some(playlist) = self.playlists.find_mut(&playlist_id) {
                        playlist.songs.extend(songs.iter().cloned());
                    }
                    self.playlists.save();
                    self.add_toast(
                        format!("Added {added} song(s) to “{name}”"),
                        ToastLevel::Success,
                    );
                    keep = false;
                } else if create_new {
                    let name = new_name.trim();
                    let name = if name.is_empty() { "Queue" } else { name };
                    let playlist = Playlist::new(name, songs.clone());
                    let id = playlist.id.clone();
                    let playlist_name = playlist.name.clone();
                    let count = playlist.songs.len();
                    self.playlists.playlists.push(playlist);
                    self.playlists.save();
                    self.selected_playlist = Some(id);
                    self.add_toast(
                        format!("Created “{playlist_name}” ({count} songs)"),
                        ToastLevel::Success,
                    );
                    keep = false;
                }
                if close {
                    keep = false;
                }
                if keep {
                    if let ModalState::SaveQueue {
                        new_name: current, ..
                    } = &mut self.modal
                    {
                        let _ = current;
                    }
                    self.modal = ModalState::SaveQueue { songs, new_name };
                }
            }
            ModalState::ExportText { title, text } => {
                let mut close = false;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                Modal::new(Id::new("export-text-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(520.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(title.clone())
                                    .size(19.0)
                                    .strong()
                                    .variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Comma-separated YouTube IDs (same format as /play).")
                                .size(12.0)
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        widgets::multiline_read_only(
                            ui,
                            Id::new("export-ids-text"),
                            &text,
                            460.0,
                            5,
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, "Copy", ButtonStyle::Primary, true).clicked() {
                                ctx.copy_text(text.clone());
                                self.add_toast("Copied ID chain", ToastLevel::Success);
                            }
                            if button(ui, "Done", ButtonStyle::Ghost, true).clicked() {
                                close = true;
                            }
                        });
                    });
                if !close {
                    self.modal = ModalState::ExportText { title, text };
                }
            }
            ModalState::ImportIds {
                target,
                mut ids_text,
                mut name,
                mut error,
            } => {
                let mut keep = true;
                let mut close = false;
                let mut submit = false;
                let append = matches!(target, IdImportTarget::AppendToPlaylist(_));
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                Modal::new(Id::new("import-ids-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(500.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if append {
                                    "Import IDs into playlist"
                                } else {
                                    "Import playlist IDs"
                                })
                                .size(19.0)
                                .strong().variation("wght", 700.0),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new(
                                "Paste comma-separated YouTube IDs or links (for example from /exportqueue or the app's Export IDs).",
                            )
                            .size(12.0)
                            .color(MUTED),
                        );
                        ui.add_space(4.0);
                        if !append {
                            ui.label(RichText::new("Playlist name").size(12.0).color(MUTED));
                            text_input(
                                ui,
                                Id::new("import-ids-name"),
                                &mut name,
                                "Imported playlist",
                                440.0,
                                false,
                            );
                        }
                        ui.label(RichText::new("YouTube IDs").size(12.0).color(MUTED));
                        widgets::multiline_input(
                            ui,
                            Id::new("import-ids-text"),
                            &mut ids_text,
                            "dQw4w9WgXcQ,oHg5SJYRHA0,…",
                            440.0,
                            4,
                        );
                        if let Some(err) = &error {
                            ui.label(RichText::new(err).size(12.0).color(DANGER));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, "Import", ButtonStyle::Primary, true).clicked() {
                                submit = true;
                            }
                            if button(ui, "Cancel", ButtonStyle::Ghost, true).clicked() {
                                close = true;
                            }
                        });
                    });
                if submit {
                    let ids = parse_id_chain(&ids_text);
                    if ids.is_empty() {
                        error = Some("No valid YouTube video IDs found.".to_string());
                    } else {
                        let resolve_target = match &target {
                            IdImportTarget::NewPlaylist => ResolveTarget::NewPlaylist {
                                name: if name.trim().is_empty() {
                                    "Imported playlist".to_string()
                                } else {
                                    name.trim().to_string()
                                },
                            },
                            IdImportTarget::AppendToPlaylist(id) => {
                                ResolveTarget::AppendToPlaylist { id: id.clone() }
                            }
                        };
                        self.import_ids_busy = true;
                        self.add_toast(
                            format!("Resolving {} video ID(s)…", ids.len()),
                            ToastLevel::Info,
                        );
                        spawn_resolve_ids(self.tx.clone(), ctx.clone(), resolve_target, ids);
                        keep = false;
                    }
                }
                if close {
                    keep = false;
                }
                if keep {
                    self.modal = ModalState::ImportIds {
                        target,
                        ids_text,
                        name,
                        error,
                    };
                }
            }
            ModalState::ImportYoutube {
                mut url,
                mut name,
                mut error,
            } => {
                let mut keep = true;
                let mut close = false;
                let mut submit = false;
                let modal_frame = Frame::new()
                    .fill(crate::widgets::CARD)
                    .stroke(Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(20)
                    .inner_margin(Margin::same(22))
                    .shadow(egui::Shadow {
                        offset: [0, 18],
                        blur: 46,
                        spread: 0,
                        color: Color32::from_black_alpha(130),
                    });
                Modal::new(Id::new("import-youtube-dialog"))
                    .frame(modal_frame)
                    .show(ctx, |ui| {
                        ui.set_width(500.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Import YouTube playlist").size(19.0).strong().variation("wght", 700.0));
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                if widgets::icon_close(ui) {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new(
                                "Fetches the playlist's metadata with yt-dlp (no audio is downloaded).",
                            )
                            .size(12.0)
                            .color(MUTED),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("Playlist name (optional)").size(12.0).color(MUTED));
                        text_input(
                            ui,
                            Id::new("import-youtube-name"),
                            &mut name,
                            "Defaults to the YouTube playlist title",
                            440.0,
                            false,
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("YouTube playlist URL").size(12.0).color(MUTED));
                        text_input(
                            ui,
                            Id::new("import-youtube-url"),
                            &mut url,
                            "https://www.youtube.com/playlist?list=…",
                            440.0,
                            false,
                        );
                        if let Some(err) = &error {
                            ui.label(RichText::new(err).size(12.0).color(DANGER));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, "Import", ButtonStyle::Primary, true).clicked() {
                                submit = true;
                            }
                            if button(ui, "Cancel", ButtonStyle::Ghost, true).clicked() {
                                close = true;
                            }
                        });
                    });
                if submit {
                    if url.trim().is_empty() {
                        error = Some("Paste a YouTube playlist link.".to_string());
                    } else {
                        self.playlist_fetch_busy = true;
                        self.add_toast("Fetching YouTube playlist…", ToastLevel::Info);
                        spawn_fetch_playlist(
                            self.tx.clone(),
                            ctx.clone(),
                            url.clone(),
                            name.clone(),
                        );
                        keep = false;
                    }
                }
                if close {
                    keep = false;
                }
                if keep {
                    self.modal = ModalState::ImportYoutube { url, name, error };
                }
            }
        }
    }
}

pub fn parse_id_chain(text: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for part in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        if is_video_id(part) {
            ids.push(part.to_string());
            continue;
        }
        if part.contains("youtu") {
            let url = if part.contains("://") {
                part.to_string()
            } else {
                format!("https://{part}")
            };
            if let Ok(parsed) = url::Url::parse(&url) {
                let found = parsed
                    .query_pairs()
                    .find(|(key, _)| key == "v")
                    .map(|(_, value)| value.into_owned());
                let found = found.or_else(|| {
                    if parsed.host_str().unwrap_or("").ends_with("youtu.be") {
                        parsed
                            .path_segments()
                            .and_then(|mut segments| segments.next())
                            .filter(|segment| !segment.is_empty())
                            .map(str::to_string)
                    } else {
                        None
                    }
                });
                if let Some(id) = found.filter(|id| is_video_id(id)) {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

fn is_video_id(value: &str) -> bool {
    value.len() == 11
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::parse_id_chain;

    #[test]
    fn parses_id_chains_and_links() {
        assert_eq!(
            parse_id_chain("dQw4w9WgXcQ,oHg5SJYRHA0"),
            vec!["dQw4w9WgXcQ", "oHg5SJYRHA0"]
        );
        assert_eq!(
            parse_id_chain("dQw4w9WgXcQ\noHg5SJYRHA0"),
            vec!["dQw4w9WgXcQ", "oHg5SJYRHA0"]
        );
        assert_eq!(
            parse_id_chain("https://youtu.be/oHg5SJYRHA0"),
            vec!["oHg5SJYRHA0"]
        );
        assert_eq!(
            parse_id_chain("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1"),
            vec!["dQw4w9WgXcQ"]
        );
        assert!(parse_id_chain("not-an-id,short").is_empty());
        assert_eq!(
            parse_id_chain("dQw4w9WgXcQ,oHg5SJYRHA0,dQw4w9WgXcQ"),
            vec!["dQw4w9WgXcQ", "oHg5SJYRHA0", "dQw4w9WgXcQ"]
        );
    }
}

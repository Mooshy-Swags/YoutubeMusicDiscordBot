use std::time::{Duration, Instant};

use eframe::egui;
use egui::epaint::text::VariationCoords;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, Context, CursorIcon, FontId, Frame, Id, Label, Layout, Margin, Response,
    RichText, Sense, Stroke, Ui, vec2,
};

use crate::app::{App, ModalState, Tab};
use crate::config::PlaylistSong;
use crate::events::ApiTag;
use crate::models::{LyricsLine, State, format_time, loop_label};
use crate::widgets::{self, ACCENT, ACCENT_LIGHT, ButtonStyle, Icon, MUTED, MUTED_2, TEXT, button};

impl App {
    pub(crate) fn draw_player_tab(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let elapsed = self.elapsed();
        let width = ui.available_width();
        let fixed_height = !self.page_scroll;
        if width >= 980.0 {
            let gap = 18.0;
            let left_width = ((width - gap) * 0.58).max(380.0);
            let right_width = (width - gap - left_width).max(320.0);
            let lyrics_height = if fixed_height {
                (ui.available_height() - 16.0).max(360.0)
            } else {
                560.0
            };
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(left_width, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_player_card(ui, ctx, &state, elapsed);
                    },
                );
                ui.add_space(gap);
                ui.allocate_ui_with_layout(
                    vec2(right_width, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        self.draw_lyrics_card(ui, ctx, &state, elapsed, lyrics_height);
                    },
                );
            });
        } else {
            self.draw_player_card(ui, ctx, &state, elapsed);
            ui.add_space(14.0);
            let lyrics_height = if fixed_height {
                (ui.available_height() - 16.0).max(240.0)
            } else {
                430.0
            };
            self.draw_lyrics_card(ui, ctx, &state, elapsed, lyrics_height);
        }
    }

    fn draw_player_card(&mut self, ui: &mut Ui, ctx: &Context, state: &State, elapsed: f64) {
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let in_call = state.in_call();
            if !in_call {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied_const(251, 191, 36, 18))
                    .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied_const(251, 191, 36, 80)))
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
                                            "The bot isn't connected to a voice channel, so playback is unavailable. Join a voice channel from Discord with /join, then come back.",
                                        )
                                        .size(12.5)
                                        .color(MUTED),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    });
                ui.add_space(10.0);
            }

            if in_call {
                if let Some(voice) = &state.voice {
                    ui.horizontal(|ui| {
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied_const(88, 101, 242, 41))
                            .stroke(Stroke::new(
                                1.0,
                                Color32::from_rgba_unmultiplied_const(88, 101, 242, 78),
                            ))
                            .corner_radius(14)
                            .shadow(egui::Shadow {
                                offset: [0, 2],
                                blur: 6,
                                spread: 0,
                                color: Color32::from_black_alpha(38),
                            })
                            .inner_margin(Margin::symmetric(12, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let (dot_rect, _) =
                                        ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        3.5,
                                        Color32::from_rgb(88, 101, 242),
                                    );
                                    ui.label(
                                        RichText::new(voice.label())
                                            .size(12.5)
                                            .variation("wght", 600.0)
                                            .color(Color32::from_rgb(199, 205, 255)),
                                    );
                                });
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (label, color) = match state.status.as_str() {
                                "playing" => ("Playing", ACCENT_LIGHT),
                                "paused" => ("Paused", Color32::from_rgb(251, 191, 36)),
                                _ => ("Idle", MUTED),
                            };
                            widgets::pill(
                                ui,
                                label,
                                color,
                                Color32::from_rgba_unmultiplied_const(
                                    color.r(),
                                    color.g(),
                                    color.b(),
                                    28,
                                ),
                            );
                        });
                    });
                    ui.add_space(8.0);
                }
            }

            let Some(song) = state.current_song() else {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(86.0, 86.0), Sense::hover());
                    ui.painter().circle_filled(
                        rect.center(),
                        43.0,
                        Color32::from_rgba_unmultiplied_const(88, 101, 242, 24),
                    );
                    widgets::paint_icon(ui.painter(), rect.shrink(25.0), Icon::Music, ACCENT_LIGHT);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Nothing playing")
                            .size(20.0)
                            .strong()
                            .variation("wght", 700.0),
                    );
                    let message = if state.queue.total > 0 {
                        "Press play or pick a song from the queue to start listening."
                    } else {
                        "Search for a song, artist or playlist to fill the queue."
                    };
                    ui.label(RichText::new(message).size(13.0).color(MUTED));
                    ui.add_space(8.0);
                    if button(ui, "Find music", ButtonStyle::Primary, true).clicked() {
                        self.tab = Tab::Search;
                    }
                });
                ui.add_space(16.0);
                return;
            };

            let duration = state.duration().unwrap_or(0.0);
            let _can_control = in_call;
            let wide = ui.available_width() >= 540.0;

            if wide {
                ui.horizontal_top(|ui| {
                    let cover =
                        self.covers
                            .draw(ui, &self.tx, ctx, song.cover_url().as_deref(), 222.0, 22);
                    let _ = cover;
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width()).max(200.0));
                        draw_song_meta(ui, ctx, state, song, &mut self.modal);
                        draw_progress(
                            ui,
                            ctx,
                            self,
                            elapsed,
                            duration,
                            in_call && state.status != "idle",
                        );
                        draw_transport(ui, ctx, self, state, in_call);
                        draw_secondary_controls(ui, ctx, self, state, in_call);
                    });
                });
            } else {
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    self.covers
                        .draw(ui, &self.tx, ctx, song.cover_url().as_deref(), 240.0, 22);
                });
                ui.add_space(8.0);
                draw_song_meta(ui, ctx, state, song, &mut self.modal);
                draw_progress(
                    ui,
                    ctx,
                    self,
                    elapsed,
                    duration,
                    in_call && state.status != "idle",
                );
                draw_transport(ui, ctx, self, state, in_call);
                draw_secondary_controls(ui, ctx, self, state, in_call);
            }
            ui.add_space(4.0);
        });
    }

    fn draw_lyrics_card(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        state: &State,
        elapsed: f64,
        height: f32,
    ) {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
            widgets::card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(height - 40.0);
                ui.set_max_height(height - 40.0);
                let lyrics = &state.lyrics;
                let has_song = state.current.song.is_some();
                let has_translations = lyrics.has_translations();
                let translation_mode = self.pref_lyrics_translation && has_translations;

                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                    widgets::paint_icon(ui.painter(), rect, Icon::Lyrics, TEXT);
                    ui.label(
                        RichText::new("Lyrics")
                            .size(16.0)
                            .strong()
                            .variation("wght", 700.0),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if lyrics.status == "ready" && has_song {
                            let follow_response = widgets::icon_pill_button(
                                ui,
                                Icon::Eye,
                                36.0,
                                self.lyrics_follow,
                                true,
                            )
                            .on_hover_text(if self.lyrics_follow {
                                "Following current lyric line"
                            } else {
                                "Follow current lyric line"
                            });
                            if follow_response.clicked() {
                                self.lyrics_follow = !self.lyrics_follow;
                                if self.lyrics_follow {
                                    self.lyrics_auto_scroll = true;
                                    self.lyrics_resume_at = None;
                                    self.lyrics_last_active = -2;
                                    self.lyrics_scroll_pending = true;
                                }
                                ctx.request_repaint();
                            }
                            if widgets::labeled_icon_button(
                                ui,
                                Icon::Translate,
                                "Translation",
                                translation_mode,
                                has_translations,
                            )
                            .clicked()
                            {
                                self.toggle_translation(ctx);
                            }
                        }
                        if lyrics.status == "ready" {
                            let count = lyrics.lines.len();
                            ui.label(
                                RichText::new(format!(
                                    "{count} line{}",
                                    if count == 1 { "" } else { "s" }
                                ))
                                .size(11.5)
                                .color(MUTED_2),
                            );
                        }
                    });
                });
                ui.add_space(4.0);

                let body_height = (height - 84.0).max(120.0);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), body_height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        if !has_song {
                            lyrics_status_message(
                                ui,
                                "Lyrics will appear here while a song is playing.",
                                None,
                            );
                            return;
                        }
                        match lyrics.status.as_str() {
                            "off" => {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(body_height * 0.28);
                                    ui.label(
                                        RichText::new("Lyrics are turned off for this session.")
                                            .size(13.0)
                                            .color(MUTED),
                                    );
                                    ui.add_space(6.0);
                                    if button(ui, "Turn on lyrics", ButtonStyle::Primary, true)
                                        .clicked()
                                    {
                                        self.toggle_lyrics(ctx, true);
                                    }
                                });
                            }
                            "loading" => {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(body_height * 0.3);
                                    ui.spinner();
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Loading lyrics…").size(13.0).color(MUTED),
                                    );
                                });
                            }
                            "instrumental" => {
                                lyrics_status_message(ui, "Instrumental", Some(true));
                            }
                            "unavailable" => {
                                lyrics_status_message(
                                    ui,
                                    "No synced lyrics available for this track.",
                                    None,
                                );
                            }
                            "error" => {
                                lyrics_status_message(ui, "Couldn't fetch lyrics right now.", None);
                            }
                            "ready" => {
                                self.draw_lyrics_lines(
                                    ui,
                                    ctx,
                                    state,
                                    elapsed,
                                    translation_mode,
                                    body_height,
                                );
                            }
                            _ => {
                                lyrics_status_message(ui, "Lyrics are unavailable.", None);
                            }
                        }
                    },
                );
            });
        });
    }

    fn draw_lyrics_lines(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        state: &State,
        elapsed: f64,
        translation_mode: bool,
        body_height: f32,
    ) {
        let lyrics = &state.lyrics;
        let offset = lyrics.offset.unwrap_or(0.0);
        let position = elapsed + offset;
        let lines = &lyrics.lines;
        let mut active_index: i64 = {
            let mut lo = 0usize;
            let mut hi = lines.len() as i64 - 1;
            let mut result: i64 = -1;
            while lo as i64 <= hi {
                let mid = ((lo as i64 + hi) / 2) as usize;
                if lines[mid].time <= position + 1e-6 {
                    result = mid as i64;
                    lo = mid + 1;
                } else {
                    hi = mid as i64 - 1;
                }
            }
            result
        };
        // Never advance while the previous line still has an unfinished
        // (blue/current) karaoke word; briefly show its fully white state.
        while active_index > 0 {
            let previous = &lines[(active_index - 1) as usize];
            let last_end = previous
                .words
                .iter()
                .map(|word| word.end)
                .fold(f64::NEG_INFINITY, f64::max);
            if last_end.is_finite() && position < last_end + 0.30 {
                active_index -= 1;
            } else {
                break;
            }
        }
        let mut scroll_target: Option<usize> = None;
        let manual_jump = self.lyrics_scroll_pending;
        let jump_to_first = self.lyrics_scroll_to_first;
        if manual_jump {
            self.lyrics_scroll_pending = false;
            self.lyrics_last_active = active_index;
            scroll_target = Some(if active_index >= 0 {
                active_index as usize
            } else {
                0
            });
        } else if jump_to_first && !lines.is_empty() {
            self.lyrics_scroll_to_first = false;
            self.lyrics_last_active = active_index;
            scroll_target = Some(0);
        } else if self.lyrics_follow
            && self.lyrics_auto_scroll
            && active_index >= 0
            && active_index != self.lyrics_last_active
        {
            self.lyrics_last_active = active_index;
            scroll_target = Some(active_index as usize);
        }
        let can_seek = state.voice.is_some() && state.status != "idle";
        let mut seek_to: Option<f64> = None;
        let now = Instant::now();

        let scroll_height = (body_height - 49.0).max(100.0);
        let song_key = state
            .current
            .song
            .as_ref()
            .and_then(|current| current.song.song_id.clone())
            .unwrap_or_default();
        let mut active_row_rect: Option<egui::Rect> = None;
        let _ = widgets::scrollable_show(ui, Id::new("lyrics-scroll"), scroll_height, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let hovered = ui.rect_contains_pointer(ui.max_rect());
            let scrolled = ui.input(|input| input.smooth_scroll_delta.y != 0.0);
            if hovered && scrolled {
                self.lyrics_auto_scroll = false;
                self.lyrics_resume_at = Some(now + Duration::from_millis(3500));
                self.lyrics_last_active = -2;
            }
            for (index, line) in lines.iter().enumerate() {
                let active = index as i64 == active_index;
                let past = (index as i64) < active_index;
                let active_anim = ctx.animate_bool_with_time(
                    Id::new(("lyric-active", song_key.as_str(), index)),
                    active,
                    0.22,
                );
                let past_anim = ctx.animate_bool_with_time(
                    Id::new(("lyric-past", song_key.as_str(), index)),
                    past,
                    0.22,
                );
                let secondary = if translation_mode {
                    line.translation
                        .as_deref()
                        .filter(|text| !text.trim().is_empty())
                        .or_else(|| {
                            line.romaji
                                .as_deref()
                                .filter(|text| !text.trim().is_empty())
                        })
                } else {
                    line.romaji
                        .as_deref()
                        .filter(|text| !text.trim().is_empty())
                };
                let past_color = Color32::from_rgba_unmultiplied(111, 122, 143, 185);
                let rest_color = mix_color(MUTED_2, past_color, past_anim);
                let line_color = mix_color(rest_color, Color32::WHITE, active_anim);
                let row = Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(
                        88,
                        101,
                        242,
                        (28.0 * active_anim).round().clamp(0.0, 255.0) as u8,
                    ))
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            if let Some(secondary) = secondary {
                                let base_secondary = line_color.gamma_multiply(0.78);
                                let active_secondary = Color32::from_rgb(205, 211, 255);
                                let secondary_color =
                                    mix_color(base_secondary, active_secondary, active_anim);
                                ui.add(
                                    Label::new(
                                        RichText::new(secondary)
                                            .size(12.0 + 0.6 * active_anim)
                                            .variation("wght", 500.0 + 60.0 * active_anim)
                                            .color(secondary_color),
                                    )
                                    .wrap(),
                                );
                            }
                            let size = 15.0 + (17.5 - 15.0) * active_anim;
                            let local_tokens = if active_anim > 0.001 {
                                local_lyric_tokens(
                                    line,
                                    lines,
                                    index,
                                    self.lyrics_per_char_cjk,
                                    self.lyrics_letter_by_letter,
                                )
                            } else {
                                Vec::new()
                            };
                            if !local_tokens.is_empty() {
                                let mut job = LayoutJob::default();
                                job.wrap.max_width = ui.available_width().max(40.0);
                                let upcoming = Color32::from_rgba_unmultiplied(255, 255, 255, 122);
                                let fade = 0.10;
                                let mut char_cursor = 0usize;
                                let mut current_range: Option<(usize, usize)> = None;
                                for word in &local_tokens {
                                    let chars = word.text.chars().count();
                                    if position >= word.start && position < word.end {
                                        current_range = Some((char_cursor, char_cursor + chars));
                                    }
                                    char_cursor += chars;
                                    let word_color = if position >= word.end {
                                        let t = (((position - word.end) / fade).clamp(0.0, 1.0))
                                            as f32;
                                        mix_color(ACCENT, Color32::WHITE, t)
                                    } else if position >= word.start {
                                        let t = (((position - word.start) / fade)
                                            .clamp(0.0, 1.0))
                                            as f32;
                                        mix_color(upcoming, ACCENT, t)
                                    } else {
                                        upcoming
                                    };
                                    let color =
                                        mix_color(word_color, line_color, 1.0 - active_anim);
                                    job.append(
                                        &word.text,
                                        0.0,
                                        TextFormat {
                                            font_id: FontId::proportional(size),
                                            color,
                                            coords: VariationCoords::new([(
                                                b"wght",
                                                600.0 + 80.0 * active_anim,
                                            )]),
                                            ..Default::default()
                                        },
                                    );
                                }
                                let galley = ui.painter().layout_job(job);
                                let (galley_rect, _) = ui.allocate_exact_size(
                                    galley.size().max(vec2(1.0, 1.0)),
                                    Sense::hover(),
                                );
                                if let Some((start_char, end_char)) = current_range {
                                    if let Some(local_rect) =
                                        glyph_range_rect(&galley, start_char, end_char)
                                    {
                                        let alpha =
                                            (58.0 * active_anim).round().clamp(0.0, 255.0) as u8;
                                        if alpha > 0 {
                                            let blur =
                                                (size * 0.75).round().clamp(8.0, 16.0) as u8;
                                            let glow_rect = local_rect
                                                .translate(galley_rect.min.to_vec2())
                                                .expand2(vec2(1.5, 1.0));
                                            ui.painter().add(
                                                egui::Shadow {
                                                    offset: [0, 0],
                                                    blur,
                                                    spread: 0,
                                                    color: Color32::from_rgba_unmultiplied(
                                                        88, 101, 242, alpha,
                                                    ),
                                                }
                                                .as_shape(
                                                    glow_rect,
                                                    egui::CornerRadius::same(6),
                                                ),
                                            );
                                        }
                                    }
                                }
                                ui.painter().galley(galley_rect.min, galley, line_color);
                            } else {
                                ui.add(
                                    Label::new(
                                        RichText::new(&line.text)
                                            .size(size)
                                            .color(line_color)
                                            .strong()
                                            .variation("wght", 600.0 + 80.0 * active_anim),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });
                let row_rect = row.response.rect;
                if active {
                    active_row_rect = Some(row_rect);
                }
                let row_response = row.response.interact(Sense::click());
                if row_response.hovered() && can_seek {
                    ui.painter().rect_filled(
                        row_rect,
                        egui::CornerRadius::same(12),
                        Color32::from_white_alpha(10),
                    );
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if can_seek && row_response.clicked() {
                    seek_to = Some((line.time - offset).max(0.0));
                }
                if scroll_target == Some(index) {
                    ui.scroll_to_rect(row_rect, Some(Align::Center));
                }
            }
        });

        if let Some(target) = seek_to {
            self.seek_local(ctx, target);
        }
        ui.vertical_centered(|ui| {
            if button(ui, "Jump to current line", ButtonStyle::Active, true).clicked() {
                self.lyrics_auto_scroll = true;
                self.lyrics_resume_at = None;
                self.lyrics_last_active = -2;
                self.lyrics_scroll_pending = true;
                ctx.request_repaint();
            }
        });
    }
}

struct LocalLyricToken {
    text: String,
    start: f64,
    end: f64,
}

fn has_cjk_text(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3040..=0x309F
                | 0x30A0..=0x30FF
                | 0x31F0..=0x31FF
                | 0xFF66..=0xFF9D
                | 0x1100..=0x11FF
                | 0x3130..=0x318F
                | 0xAC00..=0xD7A3
                | 0xA960..=0xA97F
                | 0xD7B0..=0xD7FF
                | 0x3400..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xF900..=0xFAFF
        )
    })
}

fn split_lyric_char_tokens(text: &str) -> Vec<String> {
    text.chars().map(|ch| ch.to_string()).collect()
}

fn split_lyric_word_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut saw_non_space = false;
    let mut pending_break = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            current.push(ch);
            if saw_non_space {
                pending_break = true;
            }
        } else {
            if pending_break && !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
                pending_break = false;
            }
            current.push(ch);
            saw_non_space = true;
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn local_lyric_tokens(
    line: &LyricsLine,
    lines: &[LyricsLine],
    index: usize,
    per_char_cjk: bool,
    all_chars: bool,
) -> Vec<LocalLyricToken> {
    let Some(line_end) = line.words.iter().map(|word| word.end).fold(None, |acc: Option<f64>, end| {
        Some(acc.map_or(end, |value| value.max(end)))
    }) else {
        // Fall through to timestamp-based timing below.
        return fallback_lyric_tokens(line, lines, index, per_char_cjk, all_chars);
    };
    if line_end <= line.time + 0.01 {
        return fallback_lyric_tokens(line, lines, index, per_char_cjk, all_chars);
    }
    let duration = (line_end - line.time).max(0.25);
    build_local_tokens(line, duration, per_char_cjk, all_chars)
}

fn fallback_lyric_tokens(
    line: &LyricsLine,
    lines: &[LyricsLine],
    index: usize,
    per_char_cjk: bool,
    all_chars: bool,
) -> Vec<LocalLyricToken> {
    let start = line.time;
    let visible = (line.text.trim().chars().count() as f64).max(1.0);
    let next_time = lines
        .iter()
        .skip(index + 1)
        .find(|later| later.time > start + 0.05)
        .map(|later| later.time);
    let duration = if let Some(next_time) = next_time {
        let gap = (next_time - start).max(0.1);
        if gap / visible <= 0.45 {
            gap
        } else {
            (visible * 0.22).min(gap).max(1.0)
        }
    } else {
        (visible * 0.22).max(1.0)
    }
    .max(0.25);
    build_local_tokens(line, duration, per_char_cjk, all_chars)
}

fn build_local_tokens(
    line: &LyricsLine,
    duration: f64,
    per_char_cjk: bool,
    all_chars: bool,
) -> Vec<LocalLyricToken> {
    if line.text.is_empty() {
        return Vec::new();
    }
    let per_char = all_chars || (per_char_cjk && has_cjk_text(&line.text));
    let texts = if per_char {
        split_lyric_char_tokens(&line.text)
    } else {
        split_lyric_word_tokens(&line.text)
    };
    let weights: Vec<f64> = texts
        .iter()
        .map(|text| {
            (text.chars().filter(|ch| !ch.is_whitespace()).count() as f64).max(1.0)
        })
        .collect();
    let total: f64 = weights.iter().sum::<f64>().max(1.0);
    let mut cursor = line.time;
    let mut tokens = Vec::with_capacity(texts.len());
    for (text, weight) in texts.into_iter().zip(weights) {
        let span = duration * (weight / total);
        let end = cursor + span;
        tokens.push(LocalLyricToken {
            text,
            start: cursor,
            end,
        });
        cursor = end;
    }
    tokens
}

fn glyph_range_rect(galley: &egui::Galley, start_char: usize, end_char: usize) -> Option<egui::Rect> {
    let mut index = 0usize;
    let mut bounds = egui::Rect::NOTHING;
    for placed in &galley.rows {
        for glyph in &placed.glyphs {
            if index >= start_char && index < end_char {
                let rect = glyph.logical_rect().translate(placed.pos.to_vec2());
                bounds = if bounds == egui::Rect::NOTHING {
                    rect
                } else {
                    bounds.union(rect)
                };
            }
            index += 1;
        }
    }
    if bounds == egui::Rect::NOTHING {
        None
    } else {
        Some(bounds)
    }
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn lyrics_status_message(ui: &mut Ui, message: &str, big: Option<bool>) {
    ui.vertical_centered(|ui| {
        ui.add_space(70.0);
        if big == Some(true) {
            ui.label(
                RichText::new(message)
                    .size(20.0)
                    .strong()
                    .variation("wght", 700.0)
                    .color(TEXT),
            );
        } else {
            ui.label(RichText::new(message).size(13.5).color(MUTED));
        }
    });
}

fn draw_song_meta(
    ui: &mut Ui,
    ctx: &Context,
    state: &State,
    song: &crate::models::Song,
    modal: &mut ModalState,
) {
    let eyebrow = match state.status.as_str() {
        "playing" => "Now playing",
        "paused" => "Paused",
        _ => "Up next",
    };
    widgets::eyebrow(ui, eyebrow);
    ui.add(
        Label::new(
            RichText::new(song.title_or_unknown())
                .size(23.0)
                .strong()
                .variation("wght", 700.0)
                .color(TEXT),
        )
        .wrap(),
    );
    ui.label(
        RichText::new(song.artist_or_unknown())
            .size(15.0)
            .color(MUTED),
    );
    let mut sub_parts = Vec::new();
    if let Some(album) = song
        .song_album
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        sub_parts.push(album.to_string());
    }
    if let Some(requester) = song
        .requester_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        sub_parts.push(format!("Added by {requester}"));
    }
    if !sub_parts.is_empty() {
        ui.label(
            RichText::new(sub_parts.join(" · "))
                .size(12.5)
                .color(MUTED_2),
        );
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if let Some(song_id) = song.song_id.as_deref().filter(|id| !id.is_empty()) {
            if widgets::labeled_icon_button(ui, Icon::Youtube, "Open on YouTube", false, true)
                .clicked()
            {
                ctx.open_url(egui::OpenUrl::new_tab(format!(
                    "https://www.youtube.com/watch?v={song_id}"
                )));
            }
            if widgets::labeled_icon_button(ui, Icon::Save, "Save to playlist", false, true)
                .clicked()
            {
                *modal = ModalState::AddToPlaylist {
                    song: PlaylistSong::new(
                        song_id,
                        song.title_or_unknown(),
                        song.artist_or_unknown(),
                        song.cover_url(),
                    ),
                    new_name: String::new(),
                    error: None,
                };
            }
        }
    });
    let _ = ACCENT;
}

fn draw_progress(
    ui: &mut Ui,
    ctx: &Context,
    app: &mut App,
    elapsed: f64,
    duration: f64,
    enabled: bool,
) {
    let display = app.scrub_position.unwrap_or(elapsed);
    let usable = enabled && duration > 0.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 20.0),
        if usable {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut commit: Option<f64> = None;
    if usable {
        if let Some(pointer) = response.interact_pointer_pos() {
            if response.dragged() || response.clicked() {
                let fraction = ((pointer.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
                app.scrub_position = Some(fraction as f64 * duration);
            }
        }
        if response.drag_stopped() || response.clicked() {
            if let Some(value) = app.scrub_position.take() {
                commit = Some(value);
            }
        }
        if response.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
    }
    let display = app.scrub_position.unwrap_or(display);
    let fraction = if duration > 0.0 {
        (display / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let painter = ui.painter();
    let track_center = egui::pos2(rect.center().x, rect.center().y + 5.0);
    let track = egui::Rect::from_center_size(track_center, vec2(rect.width(), 5.0));
    painter.rect_filled(
        track,
        egui::CornerRadius::same(3),
        Color32::from_white_alpha(22),
    );
    if fraction > 0.0 {
        let fill =
            egui::Rect::from_min_size(track.min, vec2(track.width() * fraction, track.height()));
        painter.rect_filled(fill, egui::CornerRadius::same(3), ACCENT);
    }
    let knob_x = rect.left() + rect.width() * fraction;
    painter.circle_filled(
        egui::pos2(knob_x, track_center.y),
        if response.hovered() || app.scrub_position.is_some() {
            7.0
        } else {
            5.5
        },
        Color32::WHITE,
    );
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{}",
                format_time(if duration > 0.0 {
                    Some(display.min(duration))
                } else {
                    Some(display)
                })
            ))
            .size(11.5)
            .color(MUTED_2),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let right = if duration > 0.0 {
                format!("-{}", format_time(Some((duration - display).max(0.0))))
            } else {
                "Live".to_string()
            };
            ui.label(RichText::new(right).size(11.5).color(MUTED_2));
        });
    });
    if let Some(position) = commit {
        app.seek_local(ctx, position);
    }
}

fn draw_transport(ui: &mut Ui, ctx: &Context, app: &mut App, state: &State, in_call: bool) {
    let can_control = in_call && state.current.song.is_some();
    let playing = state.status == "playing";
    let can_toggle = in_call && (state.current.song.is_some() || state.queue.total > 0);
    let play_size = 58.0f32;
    let row_height = play_size;
    let total_w = 48.0 * 4.0 + play_size + 6.0 * 4.0;
    let (row_rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), row_height),
        Sense::hover(),
    );
    // Nudge the transport controls a few pixels up.
    let shifted = row_rect.translate(vec2(0.0, -12.0));
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(shifted)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row_ui.spacing_mut().item_spacing.x = 6.0;
    row_ui.add_space(((row_ui.available_width() - total_w) * 0.5).max(0.0));
    let centered_icon = |ui: &mut Ui, icon: Icon, enabled: bool| -> Response {
        ui.allocate_ui_with_layout(
            vec2(48.0, row_height),
            Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| widgets::icon_button(ui, icon, 48.0, enabled, false),
        )
        .inner
    };
    if centered_icon(&mut row_ui, Icon::Prev, in_call).clicked() {
        app.action(ctx, "/api/previous");
    }
    if centered_icon(&mut row_ui, Icon::Rewind15, can_control).clicked() {
        app.seek_local_relative(ctx, -15.0);
    }
    let (rect, response) = row_ui.allocate_exact_size(
        vec2(play_size, row_height),
        if can_toggle {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = can_toggle && response.hovered();
    let painter = row_ui.painter();
    let radius = play_size * 0.5;
    if can_toggle {
        painter.add(
            egui::Shadow {
                offset: [0, 6],
                blur: 16,
                spread: 0,
                color: Color32::from_rgba_unmultiplied_const(
                    88,
                    101,
                    242,
                    if hovered { 78 } else { 58 },
                ),
            }
            .as_shape(rect, egui::CornerRadius::same(radius.round() as u8)),
        );
        painter.circle_filled(
            rect.center(),
            radius,
            if hovered {
                Color32::from_rgb(103, 115, 255)
            } else {
                ACCENT
            },
        );
    } else {
        painter.circle_filled(
            rect.center(),
            radius,
            Color32::from_rgba_unmultiplied_const(88, 101, 242, 70),
        );
    }
    let icon = if playing { Icon::Pause } else { Icon::Play };
    widgets::paint_icon(
        painter,
        rect.shrink(16.5),
        icon,
        if can_toggle {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(120)
        },
    );
    let response = if can_toggle {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    if response.clicked() {
        app.action(ctx, "/api/toggle");
    }
    if centered_icon(&mut row_ui, Icon::Forward15, can_control).clicked() {
        app.seek_local_relative(ctx, 15.0);
    }
    if centered_icon(&mut row_ui, Icon::Next, in_call).clicked() {
        app.action(ctx, "/api/skip");
    }
}

fn draw_secondary_controls(
    ui: &mut Ui,
    ctx: &Context,
    app: &mut App,
    state: &State,
    in_call: bool,
) {
    let can_jump = in_call && state.queue.total > 0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if widgets::labeled_icon_button(ui, Icon::Top, "Top", false, can_jump).clicked() {
            app.action(ctx, "/api/top");
        }
        if widgets::labeled_icon_button(ui, Icon::Bottom, "Bottom", false, can_jump).clicked() {
            app.action(ctx, "/api/bottom");
        }
        let loop_active = state.loop_mode != 0;
        let loop_icon = if state.loop_mode == 2 {
            Icon::LoopOne
        } else {
            Icon::Loop
        };
        let loop_text = match state.loop_mode {
            1 => "Playlist",
            2 => "Song",
            _ => "Loop",
        };
        let loop_response =
            widgets::labeled_icon_button(ui, loop_icon, loop_text, loop_active, in_call);
        let loop_response = loop_response.on_hover_text(loop_label(state.loop_mode));
        if loop_response.clicked() {
            app.post(
                ctx,
                "/api/loop",
                Some(serde_json::json!({ "mode": (state.loop_mode + 1) % 3 })),
                ApiTag::Silent,
            );
        }
        let lyrics_active = state.lyrics.enabled;
        if widgets::labeled_icon_button(
            ui,
            Icon::Lyrics,
            "Lyrics",
            lyrics_active,
            state.current.song.is_some(),
        )
        .clicked()
        {
            app.toggle_lyrics(ctx, !lyrics_active);
        }
    });
}

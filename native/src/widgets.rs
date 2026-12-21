use std::f32::consts::PI;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Galley, Margin,
    Painter, Pos2, Rect, Response, RichText, Sense, Shadow, Shape, Stroke, StrokeKind, TextEdit,
    TextStyle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use egui::epaint::text::VariationCoords;
use egui::epaint::{Brush, RectShape};
use egui::text::{LayoutJob, TextFormat};

pub const BG: Color32 = Color32::from_rgb(9, 11, 16);
pub const BG_SOFT: Color32 = Color32::from_rgb(15, 18, 25);
pub const CARD: Color32 = Color32::from_rgb(22, 28, 40);
pub const CARD_2: Color32 = Color32::from_rgb(29, 37, 53);
pub const BORDER: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 22);
pub const BORDER_STRONG: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 42);
pub const TEXT: Color32 = Color32::from_rgb(243, 246, 251);
pub const MUTED: Color32 = Color32::from_rgb(154, 165, 184);
pub const MUTED_2: Color32 = Color32::from_rgb(111, 122, 143);
pub const ACCENT: Color32 = Color32::from_rgb(88, 101, 242);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(71, 82, 196);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(124, 134, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_unmultiplied_const(88, 101, 242, 48);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const DANGER_SOFT: Color32 = Color32::from_rgba_unmultiplied_const(248, 113, 113, 42);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
pub const INPUT_BG: Color32 = Color32::from_rgba_unmultiplied_const(0, 0, 0, 66);
pub const TOAST_BG: Color32 = Color32::from_rgb(22, 29, 42);

pub fn weighted_galley(
    painter: &Painter,
    text: &str,
    font_id: FontId,
    color: Color32,
    weight: f32,
) -> Arc<Galley> {
    let format = TextFormat {
        font_id,
        color,
        coords: VariationCoords::new([(b"wght", weight)]),
        ..Default::default()
    };
    let mut job = LayoutJob::single_section(text.to_string(), format);
    job.wrap.max_width = f32::INFINITY;
    painter.layout_job(job)
}

pub fn layout_truncated(
    painter: &Painter,
    text: &str,
    font_id: FontId,
    color: Color32,
    weight: f32,
    max_width: f32,
) -> Arc<Galley> {
    let format = TextFormat {
        font_id,
        color,
        coords: VariationCoords::new([(b"wght", weight)]),
        ..Default::default()
    };
    let mut job = LayoutJob::single_section(text.to_string(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

/// Paint a two-line title/subtitle block vertically centered in `rect`.
pub fn paint_two_line(
    painter: &Painter,
    rect: Rect,
    title: &str,
    subtitle: &str,
    title_size: f32,
    title_color: Color32,
    subtitle_size: f32,
    subtitle_color: Color32,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let title_galley = layout_truncated(
        painter,
        title,
        FontId::new(title_size, FontFamily::Proportional),
        title_color,
        600.0,
        rect.width(),
    );
    let subtitle_galley = layout_truncated(
        painter,
        subtitle,
        FontId::new(subtitle_size, FontFamily::Proportional),
        subtitle_color,
        450.0,
        rect.width(),
    );
    let gap = 2.0;
    let total = title_galley.size().y + gap + subtitle_galley.size().y;
    let top = rect.center().y - total * 0.5;
    painter.galley(pos2(rect.left(), top), title_galley.clone(), title_color);
    painter.galley(
        pos2(rect.left(), top + title_galley.size().y + gap),
        subtitle_galley,
        subtitle_color,
    );
}

fn make_gradient_texture(
    ctx: &egui::Context,
    name: &str,
    top_left: Color32,
    bottom_right: Color32,
    vertical_only: bool,
) -> egui::TextureHandle {
    let size = 32usize;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let ty = y as f32 / (size - 1) as f32;
            let tx = x as f32 / (size - 1) as f32;
            let t = if vertical_only { ty } else { (tx + ty) * 0.5 };
            let lerp = |a: u8, b: u8| -> u8 {
                (a as f32 + (b as f32 - a as f32) * t)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            rgba.extend_from_slice(&[
                lerp(top_left.r(), bottom_right.r()),
                lerp(top_left.g(), bottom_right.g()),
                lerp(top_left.b(), bottom_right.b()),
                255,
            ]);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &rgba);
    ctx.load_texture(name, image, TextureOptions::LINEAR)
}

fn cached_gradient_texture(
    ctx: &egui::Context,
    key: &'static str,
    top_left: Color32,
    bottom_right: Color32,
    vertical_only: bool,
) -> egui::TextureHandle {
    let id = egui::Id::new(key);
    if let Some(texture) = ctx.data_mut(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let texture = make_gradient_texture(ctx, key, top_left, bottom_right, vertical_only);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

fn card_gradient_texture(ctx: &egui::Context) -> egui::TextureHandle {
    cached_gradient_texture(
        ctx,
        "card-gradient-texture",
        Color32::from_rgb(27, 34, 50),
        Color32::from_rgb(19, 24, 35),
        true,
    )
}

fn primary_gradient_texture(ctx: &egui::Context, hovered: bool) -> egui::TextureHandle {
    if hovered {
        cached_gradient_texture(
            ctx,
            "primary-gradient-hover",
            Color32::from_rgb(106, 118, 255),
            Color32::from_rgb(79, 91, 213),
            false,
        )
    } else {
        cached_gradient_texture(
            ctx,
            "primary-gradient",
            Color32::from_rgb(95, 108, 243),
            Color32::from_rgb(71, 82, 196),
            false,
        )
    }
}

pub(crate) fn paint_gradient_rect(
    painter: &Painter,
    rect: Rect,
    corner_radius: impl Into<CornerRadius>,
    texture: &egui::TextureHandle,
    stroke: Stroke,
) {
    let corner_radius = corner_radius.into();
    // epaint cannot stroke a `RectShape` that has a fill brush assigned, so
    // paint the textured fill first and draw the border as a separate shape.
    let shape = RectShape {
        rect,
        corner_radius,
        fill: Color32::WHITE,
        stroke: Stroke::NONE,
        stroke_kind: StrokeKind::Inside,
        round_to_pixels: None,
        blur_width: 0.0,
        brush: Some(Arc::new(Brush {
            fill_texture_id: texture.id(),
            uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        })),
        angle: 0.0,
    };
    painter.add(shape);
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, corner_radius, stroke, StrokeKind::Inside);
    }
}

fn paint_vertical_fade(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// Vertical ScrollArea with a subtle top/bottom fade when scrolled.
pub fn scrollable<R>(
    ui: &mut Ui,
    id_salt: egui::Id,
    max_height: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    scrollable_show(ui, id_salt, max_height, add_contents).inner
}

/// Like [`scrollable`], but shrinks to fit its contents when no scrolling is
/// needed (so no scrollbar or fade appears for short lists).
pub fn scrollable_fit<R>(
    ui: &mut Ui,
    id_salt: egui::Id,
    max_height: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let output = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .max_height(max_height.max(24.0))
        .auto_shrink([false, true])
        .show(ui, add_contents);
    paint_scroll_fades(ui, &output);
    output.inner
}

pub fn scrollable_show<R>(
    ui: &mut Ui,
    id_salt: egui::Id,
    max_height: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let output = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .max_height(max_height.max(24.0))
        .auto_shrink([false, false])
        .show(ui, add_contents);
    paint_scroll_fades(ui, &output);
    output
}

fn paint_scroll_fades<R>(ui: &Ui, output: &egui::scroll_area::ScrollAreaOutput<R>) {
    let rect = output.inner_rect;
    let offset = output.state.offset().y;
    let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
    let painter = ui.painter();
    if offset > 0.75 {
        let height = 16.0f32.min(rect.height() * 0.3);
        let top_rect = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        paint_vertical_fade(
            painter,
            top_rect,
            Color32::from_rgba_unmultiplied_const(22, 28, 40, 210),
            Color32::from_rgba_unmultiplied_const(22, 28, 40, 0),
        );
    }
    if max_offset - offset > 0.75 {
        let height = 12.0f32.min(rect.height() * 0.25);
        let bottom_rect = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() - height),
            vec2(rect.width(), height),
        );
        paint_vertical_fade(
            painter,
            bottom_rect,
            Color32::from_rgba_unmultiplied_const(22, 28, 40, 0),
            Color32::from_rgba_unmultiplied_const(22, 28, 40, 175),
        );
    }
}

pub fn setup_style(ctx: &egui::Context) {
    install_system_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);
    // Keep rounded borders anti-aliased instead of snapping them to the
    // physical pixel grid, which made fractional UI scales look jagged.
    ctx.tessellation_options_mut(|options| {
        options.feathering = true;
        options.feathering_size_in_pixels = 1.0;
        options.round_rects_to_pixels = false;
    });
    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = CARD;
        visuals.extreme_bg_color = BG_SOFT;
        visuals.faint_bg_color = Color32::from_white_alpha(4);
        visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
        visuals.window_corner_radius = CornerRadius::same(20);
        visuals.menu_corner_radius = CornerRadius::same(12);
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, TEXT);
        visuals.hyperlink_color = ACCENT_LIGHT;
        visuals.override_text_color = Some(TEXT);
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.inactive.bg_fill = CARD_2;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(35, 44, 63);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.active.bg_fill = ACCENT_SOFT;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals = visuals;
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 9.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(28.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );
    });
}

fn install_system_fonts(ctx: &egui::Context) {
    use std::sync::Arc;

    let mut fonts = egui::FontDefinitions::default();

    // Bundle Inter with the app so the typography matches the web/Electron client.
    fonts.font_data.insert(
        "inter".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".to_string());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("inter".to_string());

    let cjk_candidates = [
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Medium.ttc",
    ];
    for path in cjk_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_string(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("cjk".to_string());
            }
            break;
        }
    }

    ctx.set_fonts(fonts);
}

/// Paint the same dark radial-gradient backdrop as the web client's body CSS.
pub fn paint_app_background(ui: &Ui) {
    paint_app_background_rect(ui.painter(), ui.max_rect());
}

/// Paint the backdrop using a window-wide rect so topbar and page panels line up.
pub fn paint_app_background_window(ui: &Ui, rect: Rect) {
    paint_app_background_rect(ui.painter(), rect);
}

pub fn paint_app_background_rect(painter: &Painter, rect: Rect) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let cols = 48usize;
    let rows = 30usize;
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices((cols + 1) * (rows + 1));
    mesh.reserve_triangles(cols * rows * 2);
    let bg = [9.0f32, 11.0, 16.0];

    let blends = [
        (
            rect.left() + rect.width() * 0.12,
            rect.top() - rect.height() * 0.10,
            1100.0f32,
            650.0f32,
            0.12f32,
            0.60f32,
            [88.0f32, 101.0, 242.0],
        ),
        (
            rect.left() + rect.width() * 0.95,
            rect.top(),
            900.0f32,
            600.0f32,
            0.10f32,
            0.55f32,
            [124.0f32, 134.0, 255.0],
        ),
    ];

    for row in 0..=rows {
        let ty = row as f32 / rows as f32;
        let y = rect.top() + rect.height() * ty;
        for col in 0..=cols {
            let tx = col as f32 / cols as f32;
            let x = rect.left() + rect.width() * tx;
            let mut color = bg;
            for (cx, cy, rx, ry, alpha, stop, glow) in blends {
                let dx = (x - cx) / rx;
                let dy = (y - cy) / ry;
                let dist = (dx * dx + dy * dy).sqrt();
                let strength = (1.0 - dist / stop).clamp(0.0, 1.0) * alpha;
                if strength > 0.0 {
                    for channel in 0..3 {
                        color[channel] =
                            color[channel] * (1.0 - strength) + glow[channel] * strength;
                    }
                }
            }
            mesh.colored_vertex(
                pos2(x, y),
                Color32::from_rgb(
                    color[0].round().clamp(0.0, 255.0) as u8,
                    color[1].round().clamp(0.0, 255.0) as u8,
                    color[2].round().clamp(0.0, 255.0) as u8,
                ),
            );
        }
    }
    let stride = (cols + 1) as u32;
    for row in 0..rows as u32 {
        for col in 0..cols as u32 {
            let a = row * stride + col;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    painter.add(Shape::mesh(mesh));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Rewind15,
    Forward15,
    Top,
    Bottom,
    Loop,
    LoopOne,
    Lyrics,
    Translate,
    Queue,
    Playlist,
    Search,
    Music,
    Headphones,
    Trash,
    Up,
    Down,
    Plus,
    Close,
    Youtube,
    Save,
    Download,
    External,
    Drag,
    User,
    Check,
    Eye,
}

fn pt(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x,
        rect.top() + rect.height() * y,
    )
}

fn line(painter: &Painter, rect: Rect, x1: f32, y1: f32, x2: f32, y2: f32, stroke: Stroke) {
    painter.line_segment([pt(rect, x1, y1), pt(rect, x2, y2)], stroke);
}

fn triangle(painter: &Painter, rect: Rect, points: [(f32, f32); 3], color: Color32) {
    let points = points.iter().map(|(x, y)| pt(rect, *x, *y)).collect();
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let stroke = Stroke::new((rect.width() * 0.085).clamp(1.4, 2.4), color);
    match icon {
        Icon::Play => {
            triangle(
                painter,
                rect,
                [(0.34, 0.22), (0.34, 0.78), (0.79, 0.5)],
                color,
            );
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.28, 0.2), pt(rect, 0.44, 0.8)),
                CornerRadius::same(2),
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.56, 0.2), pt(rect, 0.72, 0.8)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Prev => {
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.18, 0.22), pt(rect, 0.28, 0.78)),
                CornerRadius::same(1),
                color,
            );
            triangle(
                painter,
                rect,
                [(0.78, 0.22), (0.78, 0.78), (0.34, 0.5)],
                color,
            );
        }
        Icon::Next => {
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.72, 0.22), pt(rect, 0.82, 0.78)),
                CornerRadius::same(1),
                color,
            );
            triangle(
                painter,
                rect,
                [(0.22, 0.22), (0.22, 0.78), (0.66, 0.5)],
                color,
            );
        }
        Icon::Rewind15 | Icon::Forward15 => {
            let map_x = |x: f32| -> f32 { if icon == Icon::Rewind15 { x } else { 24.0 - x } };
            let p = |x: f32, y: f32| -> Pos2 {
                pos2(
                    rect.left() + (map_x(x) / 24.0) * rect.width(),
                    rect.top() + (y / 24.0) * rect.height(),
                )
            };
            let icon_stroke = Stroke::new((rect.width() * 0.075).clamp(1.4, 2.6), color);
            let round_cap = |point: Pos2| {
                painter.circle_filled(point, icon_stroke.width * 0.5, color);
            };
            // Same geometry as the web client's Rewind15Icon / Forward15Icon SVG.
            // Exact circle for the SVG arc M4.7 8.1 A8 8 0 1 1 4 12.
            let center_x = 11.978_896f32;
            let center_y = 11.419_289f32;
            let radius = 8.0f32;
            let start_angle = -2.713_747_5f32;
            let end_angle = 3.068_939_9f32;
            let steps = 64usize;
            let mut points = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let angle = start_angle + (end_angle - start_angle) * t;
                points.push(p(
                    center_x + radius * angle.cos(),
                    center_y + radius * angle.sin(),
                ));
            }
            painter.add(Shape::line(points.clone(), icon_stroke));
            round_cap(points[0]);
            round_cap(*points.last().unwrap());
            let stem_a = p(4.5, 8.5);
            let stem_b = p(4.5, 4.8);
            painter.line_segment([stem_a, stem_b], icon_stroke);
            round_cap(stem_a);
            round_cap(stem_b);
            let label_galley = weighted_galley(
                painter,
                "15",
                FontId::new((7.2 / 24.0) * rect.width(), FontFamily::Proportional),
                color,
                700.0,
            );
            painter.galley(
                p(12.0, 11.8) - label_galley.size() * 0.5,
                label_galley,
                color,
            );
        }
        Icon::Top => {
            line(painter, rect, 0.24, 0.22, 0.76, 0.22, stroke);
            triangle(
                painter,
                rect,
                [(0.5, 0.38), (0.28, 0.7), (0.72, 0.7)],
                color,
            );
        }
        Icon::Bottom => {
            line(painter, rect, 0.24, 0.78, 0.76, 0.78, stroke);
            triangle(
                painter,
                rect,
                [(0.5, 0.62), (0.28, 0.3), (0.72, 0.3)],
                color,
            );
        }
        Icon::Loop | Icon::LoopOne => {
            let icon_stroke = Stroke::new((rect.width() * 0.075).clamp(1.4, 2.6), color);
            let glyph_scale = 0.95f32;
            let p = |x: f32, y: f32| -> Pos2 {
                pos2(
                    rect.left()
                        + ((12.0 + (x - 12.0) * glyph_scale) / 24.0) * rect.width(),
                    rect.top()
                        + ((12.0 + (y - 12.0) * glyph_scale) / 24.0) * rect.height(),
                )
            };
            let round_cap = |point: Pos2| {
                painter.circle_filled(point, icon_stroke.width * 0.5, color);
            };
            let round_segment = |a: Pos2, b: Pos2| {
                painter.line_segment([a, b], icon_stroke);
                round_cap(a);
                round_cap(b);
            };
            // RepeatIcon / RepeatOneIcon from the web client's Icons.tsx.
            // Draw each arrowhead leg separately with round caps so no miter
            // join pokes out at the tip.
            let top_tip = p(20.5, 6.0);
            round_segment(p(17.0, 2.5), top_tip);
            round_segment(top_tip, p(17.0, 9.5));
            let bottom_tip = p(3.5, 18.0);
            round_segment(p(7.0, 21.5), bottom_tip);
            round_segment(bottom_tip, p(7.0, 14.5));

            let top_center = p(7.0, 9.5);
            let radius = (3.5 * glyph_scale / 24.0) * rect.width();
            let mut top_path = vec![p(3.5, 11.0), p(3.5, 9.5)];
            for i in 1..=32 {
                let t = i as f32 / 32.0;
                let angle = PI + t * (PI * 0.5);
                top_path.push(pos2(
                    top_center.x + radius * angle.cos(),
                    top_center.y + radius * angle.sin(),
                ));
            }
            top_path.push(p(20.0, 6.0));
            painter.add(Shape::line(top_path.clone(), icon_stroke));
            round_cap(top_path[0]);
            round_cap(*top_path.last().unwrap());

            let bottom_center = p(17.0, 14.5);
            let mut bottom_path = vec![p(20.5, 13.0), p(20.5, 14.5)];
            for i in 1..=32 {
                let t = i as f32 / 32.0;
                let angle = t * (PI * 0.5);
                bottom_path.push(pos2(
                    bottom_center.x + radius * angle.cos(),
                    bottom_center.y + radius * angle.sin(),
                ));
            }
            bottom_path.push(p(4.0, 18.0));
            painter.add(Shape::line(bottom_path.clone(), icon_stroke));
            round_cap(bottom_path[0]);
            round_cap(*bottom_path.last().unwrap());

            if icon == Icon::LoopOne {
                let label = weighted_galley(
                    painter,
                    "1",
                    FontId::new(
                        (8.0 * glyph_scale / 24.0) * rect.width(),
                        FontFamily::Proportional,
                    ),
                    color,
                    700.0,
                );
                painter.galley(
                    p(12.0, 12.4) - label.size() * 0.5,
                    label,
                    color,
                );
            }
        }
        Icon::Lyrics => {
            let icon_stroke = Stroke::new((rect.width() * 0.075).clamp(1.4, 2.6), color);
            let p = |x: f32, y: f32| -> Pos2 {
                pos2(
                    rect.left() + (x / 24.0) * rect.width(),
                    rect.top() + (y / 24.0) * rect.height(),
                )
            };
            for (x1, x2, y) in [
                (4.0, 20.0, 6.0),
                (4.0, 15.0, 10.5),
                (4.0, 18.0, 15.0),
                (4.0, 12.0, 19.5),
            ] {
                let a = p(x1, y);
                let b = p(x2, y);
                painter.line_segment([a, b], icon_stroke);
                painter.circle_filled(a, icon_stroke.width * 0.5, color);
                painter.circle_filled(b, icon_stroke.width * 0.5, color);
            }
        }
        Icon::Translate => {
            let center = rect.center();
            painter.circle_stroke(center, rect.width() * 0.34, stroke);
            line(painter, rect, 0.18, 0.5, 0.82, 0.5, stroke);
            line(painter, rect, 0.5, 0.16, 0.5, 0.84, stroke);
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let angle = t * std::f32::consts::TAU;
                    pos2(
                        center.x + (rect.width() * 0.16) * angle.cos(),
                        center.y + (rect.height() * 0.34) * angle.sin(),
                    )
                })
                .collect();
            painter.add(Shape::line(pts, Stroke::new(stroke.width * 0.8, color)));
        }
        Icon::Queue => {
            // Matches QueueIcon in the web client: bars at y=6/12/18 with
            // the middle and top bars longer than the bottom bar.
            line(painter, rect, 4.0 / 24.0, 6.0 / 24.0, 15.0 / 24.0, 6.0 / 24.0, stroke);
            line(painter, rect, 4.0 / 24.0, 12.0 / 24.0, 15.0 / 24.0, 12.0 / 24.0, stroke);
            line(painter, rect, 4.0 / 24.0, 18.0 / 24.0, 11.0 / 24.0, 18.0 / 24.0, stroke);
            let center = pt(rect, 0.68, 0.7);
            painter.circle_filled(center, rect.width() * 0.075, color);
            line(painter, rect, 0.745, 0.7, 0.745, 0.42, stroke);
            line(painter, rect, 0.745, 0.42, 0.87, 0.36, stroke);
        }
        Icon::Playlist => {
            for (y, x_end) in [(6.0 / 24.0, 15.0 / 24.0), (12.0 / 24.0, 15.0 / 24.0), (18.0 / 24.0, 11.0 / 24.0)] {
                line(painter, rect, 4.0 / 24.0, y, x_end, y, stroke);
            }
            triangle(
                painter,
                rect,
                [(0.67, 0.43), (0.67, 0.81), (0.85, 0.62)],
                color,
            );
        }
        Icon::Search => {
            let center = pt(rect, 0.44, 0.44);
            let radius = rect.width() * 0.25;
            painter.circle_stroke(center, radius, stroke);
            line(painter, rect, 0.63, 0.63, 0.84, 0.84, stroke);
        }
        Icon::Music => {
            let center = pt(rect, 0.34, 0.74);
            painter.circle_filled(center, rect.width() * 0.12, color);
            line(painter, rect, 0.43, 0.74, 0.43, 0.22, stroke);
            line(painter, rect, 0.43, 0.22, 0.76, 0.15, stroke);
            line(painter, rect, 0.76, 0.15, 0.76, 0.6, stroke);
            painter.circle_filled(pt(rect, 0.67, 0.62), rect.width() * 0.1, color);
        }
        Icon::Headphones => {
            let center = pt(rect, 0.5, 0.54);
            let radius = rect.width() * 0.32;
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0;
                    let angle = PI + t * PI;
                    pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    )
                })
                .collect();
            painter.add(Shape::line(pts, stroke));
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.16, 0.5), pt(rect, 0.3, 0.8)),
                CornerRadius::same(3),
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(pt(rect, 0.7, 0.5), pt(rect, 0.84, 0.8)),
                CornerRadius::same(3),
                color,
            );
        }
        Icon::Trash => {
            line(painter, rect, 0.2, 0.28, 0.8, 0.28, stroke);
            line(painter, rect, 0.4, 0.28, 0.4, 0.18, stroke);
            line(painter, rect, 0.4, 0.18, 0.6, 0.18, stroke);
            line(painter, rect, 0.6, 0.18, 0.6, 0.28, stroke);
            line(painter, rect, 0.29, 0.28, 0.35, 0.84, stroke);
            line(painter, rect, 0.35, 0.84, 0.65, 0.84, stroke);
            line(painter, rect, 0.65, 0.84, 0.71, 0.28, stroke);
            line(painter, rect, 0.43, 0.4, 0.43, 0.7, stroke);
            line(painter, rect, 0.57, 0.4, 0.57, 0.7, stroke);
        }
        Icon::Up => {
            line(painter, rect, 0.28, 0.6, 0.5, 0.36, stroke);
            line(painter, rect, 0.5, 0.36, 0.72, 0.6, stroke);
        }
        Icon::Down => {
            line(painter, rect, 0.28, 0.4, 0.5, 0.64, stroke);
            line(painter, rect, 0.5, 0.64, 0.72, 0.4, stroke);
        }
        Icon::Plus => {
            line(painter, rect, 0.5, 0.22, 0.5, 0.78, stroke);
            line(painter, rect, 0.22, 0.5, 0.78, 0.5, stroke);
        }
        Icon::Eye => {
            let icon_stroke = Stroke::new((rect.width() * 0.075).clamp(1.3, 2.4), color);
            let center = rect.center();
            let rx = rect.width() * 0.36;
            let ry = rect.height() * 0.23;
            let mut points = Vec::with_capacity(33);
            for i in 0..=32 {
                let angle = std::f32::consts::TAU * (i as f32 / 32.0);
                points.push(pos2(
                    center.x + rx * angle.cos(),
                    center.y + ry * angle.sin(),
                ));
            }
            painter.add(Shape::line(points, icon_stroke));
            painter.circle_filled(center, rect.width() * 0.105, color);
        }
        Icon::Close => {
            line(painter, rect, 0.26, 0.26, 0.74, 0.74, stroke);
            line(painter, rect, 0.74, 0.26, 0.26, 0.74, stroke);
        }
        Icon::Youtube => {
            painter.rect_stroke(
                Rect::from_min_max(pt(rect, 0.1, 0.24), pt(rect, 0.9, 0.76)),
                CornerRadius::same(5),
                stroke,
                StrokeKind::Inside,
            );
            triangle(
                painter,
                rect,
                [(0.43, 0.37), (0.43, 0.63), (0.66, 0.5)],
                color,
            );
        }
        Icon::Save => {
            line(painter, rect, 0.27, 0.16, 0.73, 0.16, stroke);
            line(painter, rect, 0.73, 0.16, 0.73, 0.84, stroke);
            line(painter, rect, 0.73, 0.84, 0.5, 0.68, stroke);
            line(painter, rect, 0.5, 0.68, 0.27, 0.84, stroke);
            line(painter, rect, 0.27, 0.84, 0.27, 0.16, stroke);
        }
        Icon::Download => {
            line(painter, rect, 0.5, 0.16, 0.5, 0.62, stroke);
            line(painter, rect, 0.32, 0.46, 0.5, 0.64, stroke);
            line(painter, rect, 0.68, 0.46, 0.5, 0.64, stroke);
            line(painter, rect, 0.2, 0.76, 0.2, 0.84, stroke);
            line(painter, rect, 0.2, 0.84, 0.8, 0.84, stroke);
            line(painter, rect, 0.8, 0.84, 0.8, 0.76, stroke);
        }
        Icon::External => {
            line(painter, rect, 0.22, 0.8, 0.22, 0.38, stroke);
            line(painter, rect, 0.22, 0.38, 0.5, 0.38, stroke);
            line(painter, rect, 0.42, 0.22, 0.8, 0.22, stroke);
            line(painter, rect, 0.8, 0.22, 0.8, 0.6, stroke);
            line(painter, rect, 0.82, 0.18, 0.52, 0.48, stroke);
        }
        Icon::Drag => {
            for x in [0.34, 0.66] {
                for y in [0.28, 0.5, 0.72] {
                    painter.circle_filled(pt(rect, x, y), rect.width() * 0.055, color);
                }
            }
        }
        Icon::User => {
            painter.circle_stroke(pt(rect, 0.5, 0.34), rect.width() * 0.17, stroke);
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let angle = PI + t * PI;
                    pos2(
                        rect.center().x + (rect.width() * 0.33) * angle.cos(),
                        rect.top() + (rect.height() * 0.86),
                    )
                })
                .collect();
            painter.add(Shape::line(pts, stroke));
        }
        Icon::Check => {
            line(painter, rect, 0.2, 0.52, 0.42, 0.74, stroke);
            line(painter, rect, 0.42, 0.74, 0.82, 0.28, stroke);
        }
    }
}

pub fn logo_mark(ui: &mut Ui, size: f32) {
    let ctx = ui.ctx().clone();
    let id = egui::Id::new("discord-music-remote-logo-texture");
    let existing = ctx.data_mut(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = if let Some(texture) = existing {
        texture
    } else {
        let bytes = include_bytes!("../../client/public/icons/icon-512.png");
        let decoded = image::load_from_memory(bytes)
            .map(|image| image.to_rgba8())
            .ok();
        let texture = if let Some(rgba) = decoded {
            let (width, height) = rgba.dimensions();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                rgba.as_raw(),
            );
            ctx.load_texture("discord-music-remote-logo", image, TextureOptions::LINEAR)
        } else {
            let image = egui::ColorImage::filled([64, 64], ACCENT);
            ctx.load_texture(
                "discord-music-remote-logo-fallback",
                image,
                TextureOptions::LINEAR,
            )
        };
        ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let image = egui::Image::new(egui::load::SizedTexture::new(texture.id(), rect.size()))
        .fit_to_exact_size(rect.size());
    ui.put(rect, image);
}

pub(crate) fn paint_rounded_gradient_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    let radius = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let slices = ((rect.height() * 0.6).ceil() as usize).clamp(8, 32);
    let mut mesh = egui::Mesh::default();
    let inset_at = |y: f32| -> f32 {
        if radius <= 0.0 {
            return 0.0;
        }
        let top_center = rect.top() + radius;
        let bottom_center = rect.bottom() - radius;
        let dy = if y < top_center {
            top_center - y
        } else if y > bottom_center {
            y - bottom_center
        } else {
            0.0
        };
        if dy <= 0.0 {
            0.0
        } else if dy >= radius {
            radius
        } else {
            radius - (radius * radius - dy * dy).sqrt()
        }
    };
    let mix = |t: f32, a: Color32, b: Color32| -> Color32 {
        let lerp = |x: u8, y: u8| -> u8 {
            (x as f32 + (y as f32 - x as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
    };
    for index in 0..=slices {
        let t = index as f32 / slices as f32;
        let y = rect.top() + rect.height() * t;
        let inset = inset_at(y);
        let color = mix(t, top, bottom);
        mesh.colored_vertex(pos2(rect.left() + inset, y), color);
        mesh.colored_vertex(pos2(rect.right() - inset, y), color);
    }
    for index in 0..slices as u32 {
        let a = index * 2;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        mesh.add_triangle(a, c, b);
        mesh.add_triangle(b, c, d);
    }
    painter.add(Shape::mesh(mesh));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Ghost,
    Danger,
    Active,
}

pub fn button(ui: &mut Ui, label: &str, style: ButtonStyle, enabled: bool) -> Response {
    button_sized(ui, label, style, enabled, 38.0, 17.0, 38.0)
}

pub fn button_sized(
    ui: &mut Ui,
    label: &str,
    style: ButtonStyle,
    enabled: bool,
    height: f32,
    padding_x: f32,
    min_width: f32,
) -> Response {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let color = if !enabled {
        MUTED_2
    } else {
        match style {
            ButtonStyle::Primary => Color32::WHITE,
            ButtonStyle::Danger => Color32::from_rgb(254, 202, 202),
            ButtonStyle::Active => ACCENT_LIGHT,
            ButtonStyle::Ghost => TEXT,
        }
    };
    let weight = match style {
        ButtonStyle::Primary => 700.0,
        _ => 600.0,
    };
    let galley = weighted_galley(ui.painter(), label, font, color, weight);
    let radius = (height * 0.5).round().clamp(8.0, 24.0) as u8;
    let width = (galley.size().x + padding_x * 2.0).max(min_width);
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let fill = match style {
        ButtonStyle::Primary => {
            if enabled {
                if hovered {
                    Color32::from_rgb(107, 119, 255)
                } else {
                    ACCENT
                }
            } else {
                Color32::from_rgba_unmultiplied_const(88, 101, 242, 60)
            }
        }
        ButtonStyle::Ghost => {
            if hovered {
                Color32::from_rgba_unmultiplied_const(255, 255, 255, 24)
            } else {
                Color32::from_rgba_unmultiplied_const(255, 255, 255, 9)
            }
        }
        ButtonStyle::Danger => {
            if hovered {
                Color32::from_rgba_unmultiplied_const(248, 113, 113, 70)
            } else {
                DANGER_SOFT
            }
        }
        ButtonStyle::Active => ACCENT_SOFT,
    };
    let stroke = match style {
        ButtonStyle::Primary => Stroke::NONE,
        ButtonStyle::Active => Stroke::new(1.0, ACCENT),
        ButtonStyle::Danger => Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied_const(248, 113, 113, 140),
        ),
        ButtonStyle::Ghost => Stroke::new(1.0, BORDER_STRONG),
    };
    let painter = ui.painter();
    let corner = CornerRadius::same(radius);
    let shadow_color = if style == ButtonStyle::Primary && enabled {
        Color32::from_rgba_unmultiplied_const(88, 101, 242, if hovered { 78 } else { 60 })
    } else {
        Color32::from_black_alpha(55)
    };
    painter.add(
        Shadow {
            offset: [0, if style == ButtonStyle::Primary { 5 } else { 3 }],
            blur: if style == ButtonStyle::Primary { 14 } else { 8 },
            spread: 0,
            color: shadow_color,
        }
        .as_shape(rect, corner),
    );
    if style == ButtonStyle::Primary && enabled {
        let texture = primary_gradient_texture(ui.ctx(), hovered);
        paint_gradient_rect(painter, rect, corner, &texture, stroke);
    } else {
        painter.rect_filled(rect, corner, fill);
        if stroke != Stroke::NONE {
            painter.rect_stroke(rect, corner, stroke, StrokeKind::Inside);
        }
    }
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    diameter: f32,
    enabled: bool,
    active: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(diameter),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if active || hovered {
        let fill = if active {
            ACCENT_SOFT
        } else {
            Color32::from_rgba_unmultiplied_const(255, 255, 255, 22)
        };
        painter.circle_filled(rect.center(), diameter * 0.5, fill);
    }
    let color = if !enabled {
        Color32::from_rgba_unmultiplied_const(154, 165, 184, 110)
    } else if active {
        ACCENT_LIGHT
    } else {
        TEXT
    };
    paint_icon(painter, rect.shrink(diameter * 0.2), icon, color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn icon_pill_button(
    ui: &mut Ui,
    icon: Icon,
    diameter: f32,
    active: bool,
    enabled: bool,
) -> Response {
    let color = if !enabled {
        MUTED_2
    } else if active {
        ACCENT_LIGHT
    } else {
        MUTED
    };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(diameter),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let fill = if active {
        ACCENT_SOFT
    } else if hovered {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 22)
    } else {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 8)
    };
    let border = if active {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    let painter = ui.painter();
    let radius = CornerRadius::same((diameter * 0.5).round() as u8);
    painter.add(
        Shadow {
            offset: [0, 3],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(50),
        }
        .as_shape(rect, radius),
    );
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(rect, radius, border, StrokeKind::Inside);
    paint_icon(
        painter,
        Rect::from_center_size(rect.center(), Vec2::splat(diameter * 0.5)),
        icon,
        if enabled { color } else { MUTED_2 },
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn labeled_icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    enabled: bool,
) -> Response {
    let font = FontId::new(12.5, FontFamily::Proportional);
    let color = if !enabled {
        MUTED_2
    } else if active {
        ACCENT_LIGHT
    } else {
        MUTED
    };
    let galley = weighted_galley(ui.painter(), label, font, color, 600.0);
    let width = 14.0 + 18.0 + 7.0 + galley.size().x + 13.0;
    let height = 36.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let fill = if active {
        ACCENT_SOFT
    } else if hovered {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 22)
    } else {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 8)
    };
    let border = if active {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER)
    };
    let painter = ui.painter();
    painter.add(
        Shadow {
            offset: [0, 3],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(50),
        }
        .as_shape(rect, CornerRadius::same(18)),
    );
    painter.rect_filled(rect, CornerRadius::same(18), fill);
    painter.rect_stroke(rect, CornerRadius::same(18), border, StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + 14.0 + 9.0, rect.center().y),
        Vec2::splat(18.0),
    );
    paint_icon(
        painter,
        icon_rect,
        icon,
        if enabled { color } else { MUTED_2 },
    );
    let text_pos = pos2(
        rect.left() + 14.0 + 18.0 + 7.0,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn nav_button_width(ui: &Ui, label: &str, badge: Option<i64>) -> f32 {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
    let badge_extra = if badge.is_some() { 24.0 } else { 0.0 };
    16.0 + 20.0 + 7.0 + galley.size().x + 16.0 + badge_extra
}

pub fn nav_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<i64>,
) -> Response {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let color = if active { TEXT } else { MUTED };
    let galley = weighted_galley(ui.painter(), label, font, color, 600.0);
    let badge_extra = if badge.is_some() { 24.0 } else { 0.0 };
    let width = 16.0 + 20.0 + 7.0 + galley.size().x + 16.0 + badge_extra;
    let height = 36.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    let fill = if active {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 24)
    } else if hovered {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 12)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(18), fill);
    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + 16.0 + 10.0, rect.center().y),
        Vec2::splat(20.0),
    );
    paint_icon(painter, icon_rect, icon, color);
    let text_pos = pos2(
        rect.left() + 16.0 + 20.0 + 7.0,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, color);
    if let Some(count) = badge {
        let text = count.to_string();
        let badge_font = FontId::new(10.5, FontFamily::Proportional);
        let badge_galley = painter.layout_no_wrap(text, badge_font, Color32::WHITE);
        let badge_w = (badge_galley.size().x + 10.0).max(19.0);
        let badge_rect = Rect::from_min_size(
            pos2(rect.right() - badge_w - 10.0, rect.center().y - 9.5),
            vec2(badge_w, 19.0),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(10), ACCENT);
        painter.galley(
            badge_rect.center() - badge_galley.size() * 0.5,
            badge_galley,
            Color32::WHITE,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn bottom_nav_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<i64>,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
    let painter = ui.painter();
    let fill = if active {
        Color32::from_rgba_unmultiplied_const(88, 101, 242, 20)
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    let color = if active { ACCENT_LIGHT } else { MUTED_2 };
    let icon_rect = Rect::from_center_size(
        pos2(rect.center().x, rect.center().y - 8.0),
        Vec2::splat(21.0),
    );
    paint_icon(painter, icon_rect, icon, color);
    let label_galley = weighted_galley(
        painter,
        label,
        FontId::new(10.5, FontFamily::Proportional),
        color,
        600.0,
    );
    painter.galley(
        pos2(rect.center().x, rect.bottom() - 11.0) - label_galley.size() * 0.5,
        label_galley,
        color,
    );
    if let Some(count) = badge {
        let badge_rect = Rect::from_center_size(
            pos2(rect.center().x + 14.0, rect.center().y - 13.0),
            vec2(18.0, 16.0),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(8), ACCENT);
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            count.min(999).to_string(),
            FontId::new(9.5, FontFamily::Proportional),
            Color32::WHITE,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    let ctx = ui.ctx().clone();
    let painter = ui.painter().clone();
    let where_to_put_background = painter.add(Shape::Noop);
    let inner = Frame::new()
        .inner_margin(Margin::same(20))
        .show(ui, add_contents);
    let rect = inner.response.rect;
    if ui.is_rect_visible(rect) {
        let texture = card_gradient_texture(&ctx);
        let radius = CornerRadius::same(22);
        let shadow = Shadow {
            offset: [0, 12],
            blur: 38,
            spread: 0,
            color: Color32::from_black_alpha(105),
        }
        .as_shape(rect, radius);
        let mut bg = RectShape::new(
            rect,
            radius,
            Color32::WHITE,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        bg.brush = Some(Arc::new(Brush {
            fill_texture_id: texture.id(),
            uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        }));
        let border = Shape::rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, BORDER),
            StrokeKind::Inside,
        );
        painter.set(
            where_to_put_background,
            Shape::Vec(vec![Shape::from(shadow), Shape::from(bg), border]),
        );
    }
    inner
}

pub fn full_width_button(ui: &mut Ui, label: &str, style: ButtonStyle, enabled: bool) -> Response {
    let height = 38.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let text_color = if !enabled {
        MUTED_2
    } else {
        match style {
            ButtonStyle::Primary => Color32::WHITE,
            ButtonStyle::Ghost => TEXT,
            ButtonStyle::Danger => Color32::from_rgb(254, 202, 202),
            ButtonStyle::Active => ACCENT_LIGHT,
        }
    };
    let fill = match style {
        ButtonStyle::Primary => {
            if !enabled {
                Color32::from_rgba_unmultiplied_const(88, 101, 242, 70)
            } else if hovered {
                Color32::from_rgb(107, 119, 255)
            } else {
                ACCENT
            }
        }
        ButtonStyle::Ghost => {
            if hovered {
                Color32::from_rgba_unmultiplied_const(255, 255, 255, 24)
            } else {
                Color32::from_rgba_unmultiplied_const(255, 255, 255, 9)
            }
        }
        ButtonStyle::Danger => {
            if hovered {
                Color32::from_rgba_unmultiplied_const(248, 113, 113, 70)
            } else {
                DANGER_SOFT
            }
        }
        ButtonStyle::Active => ACCENT_SOFT,
    };
    let stroke = match style {
        ButtonStyle::Primary => Stroke::NONE,
        ButtonStyle::Active => Stroke::new(1.0, ACCENT),
        ButtonStyle::Danger => Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied_const(248, 113, 113, 140),
        ),
        ButtonStyle::Ghost => Stroke::new(1.0, BORDER_STRONG),
    };
    let painter = ui.painter();
    let corner = CornerRadius::same(19);
    painter.add(
        Shadow {
            offset: [0, if style == ButtonStyle::Primary { 5 } else { 3 }],
            blur: if style == ButtonStyle::Primary { 14 } else { 8 },
            spread: 0,
            color: if style == ButtonStyle::Primary && enabled {
                Color32::from_rgba_unmultiplied_const(88, 101, 242, if hovered { 78 } else { 60 })
            } else {
                Color32::from_black_alpha(55)
            },
        }
        .as_shape(rect, corner),
    );
    if style == ButtonStyle::Primary && enabled {
        let texture = primary_gradient_texture(ui.ctx(), hovered);
        paint_gradient_rect(painter, rect, corner, &texture, stroke);
    } else {
        painter.rect_filled(rect, corner, fill);
        if stroke != Stroke::NONE {
            painter.rect_stroke(rect, corner, stroke, StrokeKind::Inside);
        }
    }
    let weight = if style == ButtonStyle::Primary {
        700.0
    } else {
        600.0
    };
    let galley = weighted_galley(
        painter,
        label,
        FontId::new(13.5, FontFamily::Proportional),
        text_color,
        weight,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn page_button(ui: &mut Ui, label: &str, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let hovered = response.hovered();
    let fill = if active {
        ACCENT
    } else if hovered {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 20)
    } else {
        Color32::from_rgba_unmultiplied_const(255, 255, 255, 8)
    };
    let stroke = if active {
        Stroke::new(1.0, ACCENT)
    } else if hovered {
        Stroke::new(1.0, BORDER_STRONG)
    } else {
        Stroke::new(1.0, BORDER)
    };
    let color = if active { Color32::WHITE } else { MUTED };
    let painter = ui.painter();
    painter.add(
        egui::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: if active {
                Color32::from_rgba_unmultiplied_const(88, 101, 242, 62)
            } else {
                Color32::from_black_alpha(45)
            },
        }
        .as_shape(rect, CornerRadius::same(10)),
    );
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    painter.rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);
    let galley = weighted_galley(
        painter,
        label,
        FontId::new(12.5, FontFamily::Proportional),
        color,
        700.0,
    );
    painter.galley(rect.center() - galley.size() * 0.5, galley, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Pill-shaped search input matching the web client's search field.
pub fn search_input(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let focused = ui.memory(|memory| memory.has_focus(id));
    let frame = Frame::new()
        .fill(Color32::from_rgba_unmultiplied_const(0, 0, 0, 66))
        .stroke(Stroke::new(
            1.0,
            if focused { ACCENT } else { BORDER_STRONG },
        ))
        .corner_radius(24)
        .inner_margin(Margin::symmetric(14, 0));
    frame
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(width, 48.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    paint_icon(ui.painter(), rect, Icon::Search, MUTED);
                    ui.add_sized(
                        [(width - 56.0).max(60.0), 24.0],
                        TextEdit::singleline(value)
                            .id(id)
                            .frame(Frame::NONE)
                            .align(Align2::LEFT_CENTER)
                            .hint_text(hint)
                            .desired_width((width - 56.0).max(60.0)),
                    )
                },
            )
            .inner
        })
        .inner
}

pub fn text_input(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
) -> Response {
    let focused = ui.memory(|memory| memory.has_focus(id));
    let frame = Frame::new()
        .fill(INPUT_BG)
        .stroke(Stroke::new(
            1.0,
            if focused { ACCENT } else { BORDER_STRONG },
        ))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(12, 10));
    frame
        .show(ui, |ui| {
            ui.add_sized(
                [width, 22.0],
                TextEdit::singleline(value)
                    .id(id)
                    .frame(Frame::NONE)
                    .align(Align2::LEFT_CENTER)
                    .password(password)
                    .hint_text(hint)
                    .desired_width(width),
            )
        })
        .inner
}

pub fn multiline_input(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
) -> Response {
    let focused = ui.memory(|memory| memory.has_focus(id));
    let frame = Frame::new()
        .fill(INPUT_BG)
        .stroke(Stroke::new(
            1.0,
            if focused { ACCENT } else { BORDER_STRONG },
        ))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(12, 10));
    frame
        .show(ui, |ui| {
            ui.add_sized(
                [width, (rows as f32) * 20.0],
                TextEdit::multiline(value)
                    .id(id)
                    .frame(Frame::NONE)
                    .hint_text(hint)
                    .desired_width(width),
            )
        })
        .inner
}

pub fn multiline_read_only(
    ui: &mut Ui,
    id: egui::Id,
    text: &str,
    width: f32,
    rows: usize,
) -> Response {
    let frame = Frame::new()
        .fill(INPUT_BG)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(12, 10));
    let mut value = text.to_string();
    frame
        .show(ui, |ui| {
            ui.add_sized(
                [width, (rows as f32) * 20.0],
                TextEdit::multiline(&mut value)
                    .id(id)
                    .frame(Frame::NONE)
                    .interactive(false)
                    .desired_width(width),
            )
        })
        .inner
}

pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let font = FontId::new(11.5, FontFamily::Proportional);
    let galley = weighted_galley(ui.painter(), text, font, fg, 600.0);
    let size = vec2(galley.size().x + 18.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
}

pub fn eyebrow(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .strong()
            .variation("wght", 700.0)
            .color(ACCENT_LIGHT),
    );
}

pub fn section_title(ui: &mut Ui, icon: Icon, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        paint_icon(ui.painter(), rect, icon, TEXT);
        ui.label(
            RichText::new(title)
                .size(16.0)
                .strong()
                .variation("wght", 700.0)
                .color(TEXT),
        );
        if let Some(subtitle) = subtitle {
            ui.label(RichText::new(subtitle).size(12.0).color(MUTED_2));
        }
    });
}

pub fn hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, BORDER);
}

pub fn progress_bar(ui: &mut Ui, fraction: f32, height: f32, color: Color32) {
    let fraction = fraction.clamp(0.0, 1.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same((height * 0.5) as u8),
        Color32::from_white_alpha(18),
    );
    if fraction > 0.0 {
        let fill_rect = Rect::from_min_size(rect.min, vec2(rect.width() * fraction, rect.height()));
        painter.rect_filled(fill_rect, CornerRadius::same((height * 0.5) as u8), color);
    }
}

pub fn toast(ui: &mut Ui, message: &str, level: crate::events::ToastLevel, on_close: &mut bool) {
    let (accent, bg) = match level {
        crate::events::ToastLevel::Info => (ACCENT_LIGHT, TOAST_BG),
        crate::events::ToastLevel::Success => (Color32::from_rgb(74, 222, 128), TOAST_BG),
        crate::events::ToastLevel::Error => (DANGER, Color32::from_rgb(45, 24, 28)),
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, accent))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(message).size(13.0).color(TEXT));
                if ui
                    .add(egui::Button::new(RichText::new("✕").size(12.0).color(MUTED)).frame(false))
                    .clicked()
                {
                    *on_close = true;
                }
            });
        });
}

pub fn icon_close(ui: &mut Ui) -> bool {
    icon_button(ui, Icon::Close, 34.0, true, false).clicked()
}

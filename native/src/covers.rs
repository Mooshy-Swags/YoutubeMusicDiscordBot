use std::collections::HashMap;
use std::sync::mpsc::Sender;

use egui::epaint::{Brush, RectShape};
use egui::{
    Color32, ColorImage, Context, CornerRadius, Painter, Rect, Sense, Shadow, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2, pos2,
};

use crate::api::spawn_cover_fetch;
use crate::events::AppEvent;

#[derive(Clone)]
struct CoverVisual {
    texture: TextureHandle,
    glow: Color32,
}

#[derive(Clone)]
enum CoverEntry {
    Loading,
    Ready(CoverVisual),
    Failed,
}

#[derive(Default)]
pub struct CoverCache {
    entries: HashMap<String, CoverEntry>,
}

impl CoverCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle_bytes(&mut self, ctx: &Context, url: String, bytes: Vec<u8>) {
        let decoded = image::load_from_memory(&bytes)
            .map(|img| img.to_rgba8())
            .ok();
        match decoded {
            Some(rgba) => {
                let glow = border_glow_color(&rgba);
                let (width, height) = rgba.dimensions();
                let image = ColorImage::from_rgba_unmultiplied(
                    [width as usize, height as usize],
                    rgba.as_raw(),
                );
                let texture =
                    ctx.load_texture(format!("cover:{url}"), image, TextureOptions::LINEAR);
                self.entries.insert(
                    url,
                    CoverEntry::Ready(CoverVisual { texture, glow }),
                );
            }
            None => {
                self.entries.insert(url, CoverEntry::Failed);
            }
        }
    }

    pub fn mark_failed(&mut self, url: &str) {
        self.entries.insert(url.to_string(), CoverEntry::Failed);
    }

    fn ensure_loaded(&mut self, tx: &Sender<AppEvent>, ctx: &Context, url: Option<&str>) {
        if let Some(url) = url.filter(|value| !value.trim().is_empty()) {
            if !self.entries.contains_key(url) {
                self.entries.insert(url.to_string(), CoverEntry::Loading);
                spawn_cover_fetch(tx.clone(), ctx.clone(), url.to_string());
            }
        }
    }

    /// Paint a cover (or placeholder) into an arbitrary rect on any painter.
    /// Returns true when actual artwork was painted.
    pub fn paint_cover(
        &mut self,
        painter: &Painter,
        tx: &Sender<AppEvent>,
        ctx: &Context,
        url: Option<&str>,
        rect: Rect,
        radius: u8,
        with_glow: bool,
    ) -> bool {
        self.ensure_loaded(tx, ctx, url);
        let ready = url
            .and_then(|url| self.entries.get(url))
            .and_then(|entry| match entry {
                CoverEntry::Ready(visual) => Some(visual.clone()),
                _ => None,
            });
        if let Some(visual) = ready {
            let size = rect.width().min(rect.height());
            if with_glow {
                let blur = (size * 0.24).clamp(10.0, 32.0) as u8;
                let spread = (size * 0.025).clamp(1.0, 4.0) as u8;
                painter.add(
                    Shadow {
                        offset: [0, 0],
                        blur,
                        spread,
                        color: Color32::from_rgba_unmultiplied(
                            visual.glow.r(),
                            visual.glow.g(),
                            visual.glow.b(),
                            110,
                        ),
                    }
                    // Use a square base shape and let the blur round it so the
                    // halo stays even around the cover's rounded corners.
                    .as_shape(rect, CornerRadius::same(0)),
                );
            }
            let tex_size = visual.texture.size_vec2();
            let tex_w = tex_size.x.max(1.0);
            let tex_h = tex_size.y.max(1.0);
            // object-fit: cover — crop the longer dimension around the center.
            let (uv_w, uv_h) = if tex_w / tex_h > 1.0 {
                (tex_h / tex_w, 1.0)
            } else {
                (1.0, tex_w / tex_h)
            };
            let x0 = (1.0 - uv_w) * 0.5;
            let y0 = (1.0 - uv_h) * 0.5;
            let uv = Rect::from_min_max(pos2(x0, y0), pos2(x0 + uv_w, y0 + uv_h));
            let shape = RectShape {
                rect,
                corner_radius: CornerRadius::same(radius),
                fill: Color32::WHITE,
                stroke: Stroke::NONE,
                stroke_kind: StrokeKind::Inside,
                round_to_pixels: None,
                blur_width: 0.0,
                brush: Some(std::sync::Arc::new(Brush {
                    fill_texture_id: visual.texture.id(),
                    uv,
                })),
                angle: 0.0,
            };
            painter.add(shape);
            true
        } else {
            let bg = Color32::from_rgb(26, 33, 48);
            painter.rect_filled(rect, CornerRadius::same(radius), bg);
            let color = Color32::from_rgb(111, 122, 143);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "♪",
                egui::FontId::proportional((rect.width().min(rect.height()) * 0.34).clamp(12.0, 44.0)),
                color,
            );
            false
        }
    }

    /// Draw a cover image at `size × size` with rounded corners and a music-note
    /// placeholder when the image is missing or still loading.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        tx: &Sender<AppEvent>,
        ctx: &Context,
        url: Option<&str>,
        size: f32,
        radius: u8,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let painter = ui.painter().clone();
        self.paint_cover(&painter, tx, ctx, url, rect, radius, true);
        response
    }
}

fn border_glow_color(rgba: &image::RgbaImage) -> Color32 {
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return Color32::from_rgb(88, 101, 242);
    }
    let border = (w.min(h) / 10).max(1);
    let mut sum = [0.0f32; 3];
    let mut weight = 0.0f32;
    for y in 0..h {
        for x in 0..w {
            if x >= border && x + border < w && y >= border && y + border < h {
                continue;
            }
            let px = rgba.get_pixel(x, y);
            if px[3] < 96 {
                continue;
            }
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let maxc = r.max(g).max(b);
            let minc = r.min(g).min(b);
            let sat = if maxc > 0.001 { (maxc - minc) / maxc } else { 0.0 };
            // Favor vivid edge pixels so the glow reflects the artwork color.
            let wgt = 0.25 + maxc * 0.8 + sat * 1.6;
            sum[0] += r * wgt;
            sum[1] += g * wgt;
            sum[2] += b * wgt;
            weight += wgt;
        }
    }
    if weight <= 0.0 {
        return Color32::from_rgb(88, 101, 242);
    }
    let mut rgb = [sum[0] / weight, sum[1] / weight, sum[2] / weight];
    let luma = rgb[0] * 0.299 + rgb[1] * 0.587 + rgb[2] * 0.114;
    for channel in &mut rgb {
        *channel = (luma + (*channel - luma) * 1.45).clamp(0.0, 1.0);
    }
    let maxc = rgb[0].max(rgb[1]).max(rgb[2]);
    if maxc < 0.08 {
        return Color32::from_rgb(88, 101, 242);
    }
    if maxc < 0.68 {
        let scale = 0.68 / maxc;
        for channel in &mut rgb {
            *channel = (*channel * scale).clamp(0.0, 1.0);
        }
    }
    Color32::from_rgb(
        (rgb[0] * 255.0).round() as u8,
        (rgb[1] * 255.0).round() as u8,
        (rgb[2] * 255.0).round() as u8,
    )
}

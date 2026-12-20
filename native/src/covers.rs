use std::collections::HashMap;
use std::sync::mpsc::Sender;

use egui::{
    Color32, ColorImage, Context, CornerRadius, Rect, Sense, TextureHandle, TextureOptions, Ui,
    Vec2, pos2,
};

use crate::api::spawn_cover_fetch;
use crate::events::AppEvent;

#[derive(Clone)]
enum CoverEntry {
    Loading,
    Ready(TextureHandle),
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
                let (width, height) = rgba.dimensions();
                let image = ColorImage::from_rgba_unmultiplied(
                    [width as usize, height as usize],
                    rgba.as_raw(),
                );
                let texture =
                    ctx.load_texture(format!("cover:{url}"), image, TextureOptions::LINEAR);
                self.entries.insert(url, CoverEntry::Ready(texture));
            }
            None => {
                self.entries.insert(url, CoverEntry::Failed);
            }
        }
    }

    pub fn mark_failed(&mut self, url: &str) {
        self.entries.insert(url.to_string(), CoverEntry::Failed);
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
        let painter = ui.painter();
        let bg = Color32::from_rgb(26, 33, 48);
        painter.rect_filled(rect, CornerRadius::same(radius), bg);

        if let Some(url) = url.filter(|value| !value.trim().is_empty()) {
            if !self.entries.contains_key(url) {
                self.entries.insert(url.to_string(), CoverEntry::Loading);
                spawn_cover_fetch(tx.clone(), ctx.clone(), url.to_string());
            }
            if let Some(CoverEntry::Ready(texture)) = self.entries.get(url).cloned() {
                let tex_size = texture.size_vec2();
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
                let image =
                    egui::Image::new(egui::load::SizedTexture::new(texture.id(), rect.size()))
                        .uv(uv)
                        .corner_radius(CornerRadius::same(radius))
                        .fit_to_exact_size(rect.size());
                ui.put(rect, image);
                return response;
            }
        }

        let color = Color32::from_rgb(111, 122, 143);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "♪",
            egui::FontId::proportional((size * 0.34).clamp(12.0, 44.0)),
            color,
        );
        response
    }
}

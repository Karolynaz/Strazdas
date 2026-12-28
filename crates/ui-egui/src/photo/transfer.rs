#[cfg(test)]
use super::target;
use super::{Editor, FigApp, Stack, Tokens, Tool, tr};
use crate::i18n::trf;
use base64::Engine as _;
use egui::{Key, Rect, Ui, pos2, vec2};
use figcraft_engine::cmd::image::layers;
use image::RgbaImage;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Copy,
    Paste,
    Place,
    Export,
}

impl Stack {
    pub(super) fn bounds(&self) -> Rect {
        let (w, h) = self.image().dimensions();
        let full = Rect::from_min_size(egui::Pos2::ZERO, vec2(w as f32, h as f32));
        let Some(m) = &self.mask else { return full };
        let mut r = Rect::NOTHING;
        for (y, row) in m.chunks_exact(w as usize).enumerate() {
            if let Some(x) = row.iter().position(|&a| a != 0) {
                r.extend_with(pos2(x as f32, y as f32));
                r.extend_with(pos2((row.iter().rposition(|&a| a != 0).unwrap_or(x) + 1) as f32, (y + 1) as f32));
            }
        }
        if r.is_positive() { r } else { full }
    }
    fn extract(&self) -> RgbaImage {
        let mut img = self.composite();
        if let Some(mask) = &self.mask {
            for (pixel, &a) in img.pixels_mut().zip(mask.iter()) {
                pixel[3] = ((u16::from(pixel[3]) * u16::from(a) + 127) / 255) as u8;
                if pixel[3] == 0 {
                    pixel.0 = [0; 4];
                }
            }
            let b = self.bounds();
            return image::imageops::crop_imm(&img, b.left() as u32, b.top() as u32, b.width() as u32, b.height() as u32).to_image();
        }
        img
    }
}

fn read(path: &std::path::Path) -> Option<Vec<u8>> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > 100_000_000 {
        return None;
    }
    std::fs::read(path).ok()
}
/// A still image to import, upright and in the colours the design shows it in.
fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    if !layers::valid_image(figcraft_format::image_size(bytes)?) || figcraft_format::video::size(bytes).is_some() {
        return None;
    }
    let img = super::decode(bytes)?;
    let turn = u8::try_from(figcraft_format::orientation(bytes)).ok().and_then(image::metadata::Orientation::from_exif)?;
    let mut img = image::DynamicImage::ImageRgba8(img);
    img.apply_orientation(turn);
    Some(img.into_rgba8())
}
/// `img` scaled down to fit `w` × `h`, keeping its proportions.
fn fit(img: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let scale = (f64::from(w) / f64::from(img.width())).min(f64::from(h) / f64::from(img.height()));
    if scale >= 1. {
        return img;
    }
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    image::imageops::thumbnail(&img, side(img.width()), side(img.height()))
}

/// Design units per image pixel where `node` shows image fill `index`: the layer may show only part
/// of its image.
fn shown_scale(app: &FigApp, node: figcraft_doc::NodeId, index: usize) -> Option<f64> {
    use figcraft_color::{ImagePaint, PaintKind};
    let doc = app.session.doc().ok()?;
    let n = doc.node(node)?;
    let PaintKind::Image(img) = &n.fills.get(index)?.kind else { return None };
    let data = doc.images.get(&img.image)?;
    let (iw, ih) = (f64::from(data.width), f64::from(data.height));
    let crop = img.placement_crop(iw, ih, n.width, n.height);
    let shown = img.rotated_size(iw, ih).0;
    let scale = if ImagePaint::is_upright(crop) {
        let (x0, _, x1, _) = ImagePaint::crop_rect(crop);
        (x1 - x0) * n.width / shown
    } else {
        n.width / shown
    };
    (scale.is_finite() && scale > 0.).then_some(scale)
}

impl Editor {
    pub(super) fn context_bar(&mut self, ui: &Ui, rect: Rect, area: Rect, scale: f32, t: Tokens) {
        if area.width() < 275. || self.confirming {
            return;
        }
        let Some(mask) = self.stack.mask.as_ref() else { return };
        if !self.view.selection_bounds.as_ref().is_some_and(|(m, _)| m.ptr_eq(&Arc::downgrade(mask))) {
            self.view.selection_bounds = Some((Arc::downgrade(mask), self.stack.bounds()));
        }
        let Some((_, b)) = &self.view.selection_bounds else { return };
        let bottom = rect.min + b.center_bottom().to_vec2() * scale;
        let top = rect.min + b.center_top().to_vec2() * scale;
        let y = if bottom.y + 52. < area.bottom() { bottom.y + 10. } else { (top.y - 46.).max(area.top() + 4.) };
        let at = pos2(bottom.x.clamp(area.left() + 136., area.right() - 136.), y.min(area.bottom() - 40.));
        egui::Area::new(egui::Id::unique("photo-context")).pivot(egui::Align2::CENTER_TOP).fixed_pos(at).movable(false).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).fill(t.panel).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Copy")).clicked() {
                        self.transfer = Some(Action::Copy);
                    }
                    if ui.button(tr("Transform")).clicked() {
                        self.start_transform();
                    }
                    if ui.button(tr("To design")).clicked() {
                        self.transfer = Some(Action::Place);
                    }
                    if ui.button(tr("Deselect")).clicked() {
                        self.deselect();
                    }
                });
            });
        });
    }
    fn insert(&mut self, img: RgbaImage) {
        let (w, h) = self.stack.image().dimensions();
        if !figcraft_engine::cmd::image::layers::valid_stack((w, h), self.stack.layers.len() + 1, self.stack.active) {
            self.message = tr("Layer memory limit reached").into();
            return;
        }
        let img = fit(img, w, h);
        self.add(false);
        let layer = &mut self.stack.layers[self.stack.active];
        image::imageops::replace(Arc::make_mut(&mut layer.pixels), &img, ((w - img.width()) / 2).into(), ((h - img.height()) / 2).into());
        layer.name = tr("Imported image").into();
        self.choose(Tool::Move);
    }
    pub(super) fn transfers(&mut self, app: &mut FigApp, ui: &Ui) {
        if ui.ctx().current_pass_index() != 0 || !self.path.is_empty() {
            return;
        }
        if !ui.ctx().text_edit_focused() {
            ui.input(|i| {
                if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) || i.modifiers.command && i.key_pressed(Key::C) {
                    self.transfer = Some(Action::Copy);
                }
                if i.events.iter().any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)))
                    || i.modifiers.command && i.key_pressed(Key::V)
                {
                    self.transfer = Some(Action::Paste);
                }
            });
        }
        for f in ui.input(|i| i.raw.dropped_files.clone()) {
            if !self.apply_crop() {
                return;
            }
            if f.path().metadata().is_ok_and(|m| m.len() > 100_000_000) {
                self.message = tr("Image file exceeds 100 MB.").into();
                continue;
            }
            if let Some(img) = f.bytes().ok().as_deref().and_then(decode) {
                self.insert(img);
            } else {
                self.message = trf("Cannot import this image. Use a still PNG, JPEG, HEIC or AVIF up to {mp} MP.", &[("mp", &super::MEGAPIXELS)]);
            }
        }
        let Some(action) = self.transfer.take() else { return };
        if !self.apply_crop() {
            return;
        }
        if action == Action::Paste {
            let img = app
                .services
                .clipboard_get_png()
                .as_deref()
                .and_then(decode)
                .or_else(|| {
                    let (w, h, bytes) = app.services.clipboard_get_image()?;
                    if !layers::valid_image((w, h)) {
                        return None;
                    }
                    RgbaImage::from_raw(w, h, bytes)
                })
                .or_else(|| decode(&read(&app.services.clipboard_image_file()?)?));
            if let Some(img) = img {
                self.insert(img);
            } else {
                self.message = tr("No supported image on the clipboard.").into();
            }
            return;
        }
        let img = self.stack.extract();
        if action == Action::Copy {
            app.clipboard_set_png(img.width(), img.height(), img.as_raw());
            return;
        }
        let mut png = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut png, image::ImageFormat::Png).is_err() {
            self.message = tr("Could not encode PNG").into();
            return;
        }
        if action == Action::Export {
            app.pick_save(tr("Export PNG"), "Image.png", &["png"], move |app, path| {
                let result = figcraft_format::write_file_atomic(&path, png.get_ref());
                if let Some(e) = &mut app.photo {
                    e.message = if result.is_err() { tr("Could not save PNG") } else { tr("PNG saved") }.into();
                }
            });
        } else if self.stack.mask.is_none() {
            self.message = tr("Select an area first.").into();
        } else if self.reach_target(app)
            && let Some(b) = app.session.doc().ok().and_then(|d| d.world_bounds(self.target.node))
            && let Some(scale) = shown_scale(app, self.target.node, self.target.index)
        {
            let data = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
            if app.run("image.place", json!({"data":data,"x":b.x1+24.,"y":b.y0,"width":img.width() as f64*scale,"name":tr("Selection")})).is_some() {
                app.session.set_selection(vec![self.target.node]);
                self.message = tr("Added beside the original. Cancel keeps the new design object.").into();
            } else {
                self.message = tr("Could not place selection").into();
            }
        } else {
            self.message = tr("The original image was changed or removed. Export a PNG to keep your edits.").into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crop_image_tests::setup, photo::open};
    struct Save(std::path::PathBuf);
    impl crate::Services for Save {
        fn pick_save(&mut self, _: &str, _: &str, _: &[&str]) -> crate::DialogFuture {
            Box::pin(std::future::ready(Some(self.0.clone())))
        }
    }
    #[test]
    fn png_export_finishes_inside_edit_without_committing_the_design() {
        let (mut u, _, _) = setup();
        let path = std::env::temp_dir().join(format!("strazdas-edit-export-{}.png", std::process::id()));
        assert!(!path.exists());
        u.app.services = Box::new(Save(path.clone()));
        let before = target(&u.app);
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.stack.adjustments.exposure = -50;
        let expected = e.stack.composite();
        e.transfer = Some(Action::Export);
        u.frame(vec![]);
        u.frame(vec![]);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), expected);
        assert!(u.app.photo.is_some());
        assert!(target(&u.app) == before);
    }
    #[test]
    fn a_large_import_keeps_its_proportions() {
        let wide = fit(RgbaImage::new(400, 100), 100, 100);
        assert_eq!(wide.width() / wide.height(), 4);
        assert!(wide.width() <= 100 && wide.height() <= 100);
        assert_eq!(fit(RgbaImage::new(40, 10), 100, 100).dimensions(), (40, 10), "a small one keeps its size");
        assert_eq!(fit(RgbaImage::new(1000, 1), 10, 10).height(), 1);
    }
    /// A photo comes in as the design shows one placed there: turned upright, its colours converted
    /// from its profile; an image too large is refused from its header.
    #[test]
    fn an_import_is_upright_and_in_the_colours_of_the_design() {
        use image::ImageEncoder;
        let color = [200, 60, 40];
        let rgb = image::RgbImage::from_pixel(32, 16, image::Rgb(color));
        let icc = std::fs::read("/System/Library/ColorSync/Profiles/Display P3.icc").unwrap();
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100);
        encoder.set_icc_profile(icc).unwrap();
        encoder.write_image(&rgb, 32, 16, image::ExtendedColorType::Rgb8).unwrap();
        let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        let len = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        let photo = [&jpeg[..2], &[0xFF, 0xE1, len[0], len[1]], &exif[..], &jpeg[2..]].concat();
        let img = decode(&photo).unwrap();
        assert_eq!(img.dimensions(), (16, 32));
        let shown = figcraft_render::images::decode(&photo).unwrap().pixels()[0].demultiply();
        assert_eq!(img.get_pixel(0, 0).0, [shown.red(), shown.green(), shown.blue(), 255]);
        assert!(img.get_pixel(0, 0)[0] > color[0] + 5, "converted: {:?}", img.get_pixel(0, 0));
        let mut huge = Vec::new();
        image::codecs::png::PngEncoder::new(&mut huge).write_image(&[0; 4], 1, 1, image::ExtendedColorType::Rgba8).unwrap();
        huge[16..24].copy_from_slice(&[0, 0, 0x30, 0, 0, 0, 0x30, 0]);
        assert!(decode(&huge).is_none());
    }
    struct Board;
    impl crate::Services for Board {
        fn clipboard_get_image(&mut self) -> Option<(u32, u32, Vec<u8>)> {
            Some((2, 2, vec![255; 16]))
        }
    }
    #[test]
    fn paste_and_drop_are_independent_undoable_layers() {
        let (mut u, _, _) = setup();
        u.app.services = Box::new(Board);
        open(&mut u.app);
        u.frame(vec![egui::Event::PasteImage(Default::default())]);
        let e = u.app.photo.as_ref().unwrap();
        assert_eq!(e.stack.layers.len(), 2);
        assert_eq!(e.stack.image().get_pixel(0, 0)[3], 0);
        assert_eq!(e.stack.image().get_pixel(20, 10)[3], 255);
        let mut png = std::io::Cursor::new(Vec::new());
        e.stack.image().write_to(&mut png, image::ImageFormat::Png).unwrap();
        let file = Arc::new(crate::devmode_tail_tests::DroppedBytes("layer.png".into(), png.into_inner()));
        u.frame_raw(egui::RawInput { dropped_files: vec![file], ..Default::default() });
        let e = u.app.photo.as_mut().unwrap();
        assert_eq!(e.stack.layers.len(), 3);
        e.history(false);
        e.history(false);
        assert_eq!(e.stack.layers.len(), 1);
    }
    #[test]
    fn design_copy_is_trimmed_preserves_alpha_and_keeps_source_editable() {
        let (mut u, id, _) = setup();
        open(&mut u.app);
        let count = u.app.session.doc().unwrap().ids().count();
        let e = u.app.photo.as_mut().unwrap();
        let mut mask = vec![0; 800];
        mask[405] = 128;
        mask[407] = 255;
        e.stack.mask = Some(Arc::new(mask));
        let img = e.stack.extract();
        assert_eq!(img.dimensions(), (3, 1));
        assert_eq!(img.get_pixel(0, 0)[3], 128);
        assert_eq!(img.get_pixel(1, 0)[3], 0);
        e.transfer = Some(Action::Place);
        u.frame(vec![]);
        assert_eq!(u.app.session.doc().unwrap().ids().count(), count + 1);
        assert_eq!(target(&u.app).unwrap().node, id);
        assert!(u.app.photo.is_some());
        u.app.session.undo().unwrap();
        assert_eq!(u.app.session.doc().unwrap().ids().count(), count);
    }
}

//! Pixel sources live in the regular document image store, separately from the rendered PNG.
use crate::{Result, bad};
use base64::{Engine as _, engine::general_purpose::STANDARD};
pub mod adjust;
use figcraft_color::{BlendMode, PixelLayer, PixelLayers};
use figcraft_doc::Document;
use image::{GrayImage, ImageFormat, ImageReader, RgbaImage};
use serde_json::Value;
use std::io::Cursor;

const CMD: &str = "image.replace";

/// The most pixels an edited image has: the files of 24 MP cameras (up to 24.5) and larger ones.
pub const MAX_PIXELS: u64 = 32_000_000;
/// The most pixels all layers of an image have together: 512 MB as RGBA. The largest image still has
/// room for four layers: itself, the copy Remove background makes and two more.
pub const MAX_STACK_PIXELS: u64 = 4 * MAX_PIXELS;
pub const MAX_SIDE: u32 = 16_384;
const MAX_LAYERS: usize = 32;

pub fn valid_stack((w, h): (u32, u32), count: usize, active: usize) -> bool {
    let area = u64::from(w) * u64::from(h);
    (1..=MAX_LAYERS).contains(&count)
        && active < count
        && w.max(h) <= MAX_SIDE
        && (1..=MAX_PIXELS).contains(&area)
        && area * count as u64 <= MAX_STACK_PIXELS
}

/// Whether an image of this size can be edited at all.
pub fn valid_image(size: (u32, u32)) -> bool {
    valid_stack(size, 1, 0)
}

pub fn decode_source(bytes: &[u8], size: (u32, u32)) -> Option<image::DynamicImage> {
    let reader = || ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    if reader().into_dimensions().ok()? != size {
        return None;
    }
    reader().decode().ok()
}

/// Composite the same straight-alpha tile in the editor and in the saved PNG.
pub fn overlay(dst: &mut RgbaImage, src: &RgbaImage, mask: Option<&GrayImage>, x: u32, y: u32, opacity: u8, blend: BlendMode) {
    if blend == BlendMode::Normal && opacity == 255 && mask.is_none() {
        image::imageops::overlay(dst, src, -i64::from(x), -i64::from(y));
        return;
    }
    use photocraft_color::BlendMode as M;
    let mode = match blend {
        BlendMode::PlusLighter => M::LinearDodge,
        BlendMode::PlusDarker => M::LinearBurn,
        BlendMode::PassThrough => M::Normal,
        _ => photocraft_color::blend::parse_blend(blend.label()).unwrap_or(M::Normal),
    };
    for (dx, dy, out) in dst.enumerate_pixels_mut() {
        let (sx, sy) = (x.saturating_add(dx), y.saturating_add(dy));
        let Some(pixel) = src.get_pixel_checked(sx, sy) else { continue };
        let coverage = mask.map_or(1., |m| m.get_pixel_checked(sx, sy).map_or(0., |p| f32::from(p[0]) / 255.));
        let rgb = photocraft_color::blend::composite_8bit(
            mode,
            out.0.map(|v| f32::from(v) / 255.),
            pixel.0.map(|v| f32::from(v) / 255.),
            coverage * f32::from(opacity) / 255.,
        );
        out.0 = rgb.map(|v| (v * 255.).round() as u8);
    }
}

fn bytes(v: &Value) -> Result<Vec<u8>> {
    // Four bytes a pixel, a third more as base64, and some for what a PNG adds.
    let encoded = v.as_str().filter(|s| s.len() as u64 <= MAX_PIXELS * 6).ok_or_else(|| bad(CMD, "expected a base64 PNG"))?;
    STANDARD.decode(encoded).map_err(|_| bad(CMD, "invalid base64 layer"))
}

/// The encoded images a stack is made of, by their key in the document.
pub type Resources = Vec<(String, Vec<u8>)>;

/// An edited image made ready away from the window's thread, for `image.replace` with `staged`
/// ([`crate::Session::staged_image`]) to put in the document without decoding or compositing.
pub struct Staged {
    pub(super) image: Vec<u8>,
    pub(super) layers: Option<(PixelLayers, Resources)>,
}

impl Staged {
    /// The stack `v`, as `pixelLayers` takes it.
    pub fn layered(v: &Value) -> Result<Self> {
        let (image, stack, resources) = prepare(v)?;
        Ok(Self { image, layers: Some((stack, resources)) })
    }
    /// One merged `png`.
    pub fn merged(png: Vec<u8>) -> Self {
        Self { image: png, layers: None }
    }
    /// Decode the image into the renderer's cache, where the command and the canvas look for it.
    pub fn warm(&self, profile: figcraft_color::ColorProfile) {
        let Ok((w, h)) = ImageReader::with_format(Cursor::new(&self.image), ImageFormat::Png).into_dimensions() else { return };
        let data = figcraft_doc::ImageData::new(std::sync::Arc::new(self.image.clone()), w, h);
        figcraft_render::images::get(&figcraft_format::image_hash(&self.image), Some(&data), &Default::default(), profile);
    }
}

// Stage all inputs before changing the document. Never accept a caller-supplied composite.
pub fn prepare(v: &Value) -> Result<(Vec<u8>, PixelLayers, Resources)> {
    let list = v["layers"].as_array().ok_or_else(|| bad(CMD, "missing pixel layers"))?;
    let active = v["active"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| bad(CMD, "invalid active layer"))?;
    let mut resources = Vec::new();
    let mut layers = Vec::new();
    let mut result = RgbaImage::new(0, 0);
    for (i, item) in list.iter().enumerate() {
        let raw = bytes(&item["data"])?;
        if i == 0 {
            let (w, h) = ImageReader::with_format(Cursor::new(&raw), ImageFormat::Png).into_dimensions().map_err(|_| bad(CMD, "invalid PNG"))?;
            if !valid_stack((w, h), list.len(), active) {
                return Err(bad(CMD, "invalid layer count, dimensions or active layer"));
            }
            result = RgbaImage::new(w, h);
        }
        let decode =
            |raw: &[u8]| decode_source(raw, result.dimensions()).ok_or_else(|| bad(CMD, "every layer and mask must be a PNG of the same size"));
        let mut src = decode(&raw)?.into_rgba8();
        let corrections = item
            .get("corrections")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| bad(CMD, "invalid layer corrections"))?
            .unwrap_or_default();
        if !adjust::valid(corrections) {
            return Err(bad(CMD, "invalid layer correction range"));
        }
        let correction_bytes = item.get("correctionMask").filter(|m| !m.is_null()).map(bytes).transpose()?;
        let correction_mask = correction_bytes.as_deref().map(decode).transpose()?.map(|m| m.into_luma8());
        let mask_bytes = item.get("mask").filter(|m| !m.is_null()).map(bytes).transpose()?;
        let mask = mask_bytes.as_deref().map(decode).transpose()?.map(|m| m.into_luma8());
        let visible = item["visible"].as_bool().ok_or_else(|| bad(CMD, "missing visibility"))?;
        let opacity = item
            .get("opacity")
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()).ok_or_else(|| bad(CMD, "invalid opacity")))
            .transpose()?
            .unwrap_or(255);
        let locked = item.get("locked").map(|v| v.as_bool().ok_or_else(|| bad(CMD, "invalid lock"))).transpose()?.unwrap_or(false);
        let blend = item
            .get("blend")
            .map(|v| serde_json::from_value::<BlendMode>(v.clone()).map_err(|_| bad(CMD, "invalid blend mode")))
            .transpose()?
            .unwrap_or_default();
        if visible {
            adjust::apply_masked(&mut src, corrections, correction_mask.as_ref(), 0, 0, result.dimensions());
            overlay(&mut result, &src, mask.as_ref(), 0, 0, opacity, blend);
        }
        let name = item["name"].as_str().filter(|s| !s.trim().is_empty() && s.len() <= 512).ok_or_else(|| bad(CMD, "invalid layer name"))?;
        let mut keep = |raw: Vec<u8>| {
            let key = figcraft_format::image_hash(&raw);
            resources.push((key.clone(), raw));
            key
        };
        layers.push(PixelLayer {
            corrections,
            correction_mask: correction_bytes.map(&mut keep),
            locked,
            opacity,
            blend,
            image: keep(raw),
            visible,
            name: name.into(),
            mask: mask_bytes.map(&mut keep),
        });
    }
    if layers.is_empty() {
        return Err(bad(CMD, "empty pixel stack"));
    }
    let mut out = Cursor::new(Vec::new());
    let adjustments =
        v.get("adjustments").cloned().map(serde_json::from_value).transpose().map_err(|_| bad(CMD, "invalid adjustments"))?.unwrap_or_default();
    if !adjust::valid(adjustments) {
        return Err(bad(CMD, "adjustments outside supported ranges"));
    }
    adjust::apply(&mut result, adjustments, 0, 0);
    result.write_to(&mut out, ImageFormat::Png).map_err(|_| bad(CMD, "cannot render layer stack"))?;
    let composite = figcraft_format::image_hash(out.get_ref());
    Ok((out.into_inner(), PixelLayers { adjustments, composite, active, layers }, resources))
}

pub(super) fn store(doc: &mut Document, resources: Resources, w: u32, h: u32) {
    for (key, raw) in resources {
        doc.images.entry(key).or_insert_with(|| figcraft_doc::ImageData::new(std::sync::Arc::new(raw), w, h));
    }
}

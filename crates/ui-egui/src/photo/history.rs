//! The steps Undo and Redo go through. The newest is kept whole, sharing the buffers it has in
//! common with the image; an earlier one keeps the tiles in which it differs from the step after it,
//! so a stroke costs what it painted over rather than a copy of its layer.
use super::Stack;
use image::{GrayImage, RgbaImage};
use std::sync::Arc;

/// The side of a tile, in pixels.
const TILE: usize = 128;
/// The most bytes the tiles of all steps take.
const BYTES: usize = 384_000_000;
/// The most steps kept, and the most of those with pixels or masks of their own.
const STEPS: usize = 150;
const PIXEL_STEPS: usize = 32;

/// A buffer of a stack: a layer's pixels, one of its masks, or the selection.
#[derive(Clone)]
enum Buffer {
    Pixels(Arc<RgbaImage>),
    Mask(Arc<GrayImage>),
    Selection(Arc<Vec<u8>>),
}
impl Buffer {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Pixels(b) => b.as_raw(),
            Self::Mask(b) => b.as_raw(),
            Self::Selection(b) => b,
        }
    }
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pixels(a), Self::Pixels(b)) => Arc::ptr_eq(a, b),
            (Self::Mask(a), Self::Mask(b)) => Arc::ptr_eq(a, b),
            (Self::Selection(a), Self::Selection(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// The places of a stack's buffers: the selection, then each layer's pixels and two masks.
fn buffers(s: &Stack) -> Vec<Option<Buffer>> {
    let layers = s.layers.iter().flat_map(|l| {
        [Some(Buffer::Pixels(l.pixels.clone())), l.opacity_mask.clone().map(Buffer::Mask), l.correction_mask.clone().map(Buffer::Mask)]
    });
    std::iter::once(s.mask.clone().map(Buffer::Selection)).chain(layers).collect()
}

/// How a buffer is had from those of the step after.
enum Patch {
    /// It is the one at this place.
    Same(usize),
    /// The one at `base` (none: an empty buffer) with these tiles, numbered row by row, put in.
    Tiles { base: Option<usize>, tiles: Vec<(usize, Vec<u8>)> },
}

/// The byte ranges of tile `at`'s rows in a buffer whose rows are `row` bytes, `channels` a pixel.
fn rows(at: usize, row: usize, channels: usize, len: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    let width = TILE * channels;
    let across = row.div_ceil(width).max(1);
    let left = at % across * width;
    let right = (left + width).min(row);
    let top = at / across * TILE;
    (top..(top + TILE).min(len / row.max(1))).map(move |y| y * row + left..y * row + right)
}

/// The tiles of `new` that differ from `base` (from nothing: that aren't empty).
fn differing(new: &[u8], base: Option<&[u8]>, row: usize, channels: usize) -> Vec<(usize, Vec<u8>)> {
    const EMPTY: [u8; TILE * 4] = [0; TILE * 4];
    let across = row.div_ceil(TILE * channels);
    let down = (new.len() / row.max(1)).div_ceil(TILE);
    (0..across * down)
        .filter(|&at| rows(at, row, channels, new.len()).any(|r| new[r.clone()] != *base.map_or(&EMPTY[..r.len()], |b| &b[r])))
        .map(|at| {
            let mut data = Vec::with_capacity(TILE * TILE * channels);
            rows(at, row, channels, new.len()).for_each(|r| data.extend_from_slice(&new[r]));
            (at, data)
        })
        .collect()
}

struct Packed {
    /// The step without its buffers.
    frame: Stack,
    size: (u32, u32),
    patches: Vec<Option<Patch>>,
    bytes: usize,
    label: &'static str,
}

impl Packed {
    fn new(mut step: Stack, label: &'static str, next: &Stack) -> Self {
        let size = step.image().dimensions();
        let after = if next.image().dimensions() == size { buffers(next) } else { vec![] };
        let mut bytes = 0;
        let patches = buffers(&step)
            .into_iter()
            .enumerate()
            .map(|(place, buffer)| {
                let buffer = buffer?;
                if let Some(same) = after.iter().position(|b| b.as_ref().is_some_and(|b| b.same(&buffer))) {
                    return Some(Patch::Same(same));
                }
                let base = after.get(place).and_then(Option::as_ref);
                let channels = if matches!(buffer, Buffer::Pixels(_)) { 4 } else { 1 };
                let tiles = differing(buffer.bytes(), base.map(Buffer::bytes), size.0 as usize * channels, channels);
                bytes += tiles.iter().map(|t| t.1.len()).sum::<usize>();
                Some(Patch::Tiles { base: base.map(|_| place), tiles })
            })
            .collect();
        let empty = Arc::new(RgbaImage::new(0, 0));
        step.mask = None;
        for l in &mut step.layers {
            l.pixels = empty.clone();
            (l.opacity_mask, l.correction_mask) = (None, None);
        }
        Self { frame: step, size, patches, bytes, label }
    }
    /// The step as it was, `next` being the one after it, unchanged.
    fn restore(self, next: &Stack) -> (Stack, &'static str) {
        let (w, h) = self.size;
        let after = buffers(next);
        let at = |place: usize| after.get(place).and_then(Option::as_ref);
        let bytes = |base: Option<usize>, tiles: Vec<(usize, Vec<u8>)>, channels: usize| {
            let row = w as usize * channels;
            let mut out = base.and_then(at).map_or_else(|| vec![0; row * h as usize], |b| b.bytes().to_vec());
            let len = out.len();
            for (tile, data) in tiles {
                let mut from = 0;
                for r in rows(tile, row, channels, len) {
                    let to = from + r.len();
                    out[r].copy_from_slice(&data[from..to]);
                    from = to;
                }
            }
            out
        };
        let mut patches = self.patches.into_iter();
        let mut stack = self.frame;
        stack.mask = match patches.next().flatten() {
            Some(Patch::Same(place)) => at(place).and_then(|b| if let Buffer::Selection(m) = b { Some(m.clone()) } else { None }),
            Some(Patch::Tiles { base, tiles }) => Some(Arc::new(bytes(base, tiles, 1))),
            None => None,
        };
        for l in &mut stack.layers {
            l.pixels = match patches.next().flatten() {
                Some(Patch::Same(place)) => at(place).and_then(|b| if let Buffer::Pixels(p) = b { Some(p.clone()) } else { None }),
                Some(Patch::Tiles { base, tiles }) => RgbaImage::from_raw(w, h, bytes(base, tiles, 4)).map(Arc::new),
                None => None,
            }
            .unwrap_or_else(|| Arc::new(RgbaImage::new(w, h)));
            for mask in [&mut l.opacity_mask, &mut l.correction_mask] {
                *mask = match patches.next().flatten() {
                    Some(Patch::Same(place)) => at(place).and_then(|b| if let Buffer::Mask(m) = b { Some(m.clone()) } else { None }),
                    Some(Patch::Tiles { base, tiles }) => GrayImage::from_raw(w, h, bytes(base, tiles, 1)).map(Arc::new),
                    None => None,
                };
            }
        }
        (stack, self.label)
    }
}

#[derive(Default)]
pub(super) struct History {
    packed: Vec<Packed>,
    top: Option<(Stack, &'static str)>,
}
impl History {
    pub fn len(&self) -> usize {
        self.packed.len() + usize::from(self.top.is_some())
    }
    pub fn is_empty(&self) -> bool {
        self.top.is_none()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// The steps' names, the oldest first.
    pub fn labels(&self) -> impl DoubleEndedIterator<Item = &'static str> {
        self.packed.iter().map(|p| p.label).chain(self.top.iter().map(|t| t.1))
    }
    pub fn push(&mut self, stack: Stack, label: &'static str) {
        if let Some((step, label)) = self.top.take() {
            self.packed.push(Packed::new(step, label, &stack));
        }
        self.top = Some((stack, label));
    }
    pub fn pop(&mut self) -> Option<(Stack, &'static str)> {
        let step = self.top.take()?;
        self.top = self.packed.pop().map(|p| p.restore(&step.0));
        Some(step)
    }
    /// Drop the oldest steps past the limits, the last two always staying; whether any went.
    pub fn trim(&mut self) -> bool {
        let (mut bytes, mut pixel_steps) = (0, 0);
        let keep = self
            .packed
            .iter()
            .rev()
            .enumerate()
            .take_while(|(i, p)| {
                bytes += p.bytes;
                pixel_steps += usize::from(p.bytes > 0);
                *i == 0 || bytes <= BYTES && pixel_steps <= PIXEL_STEPS && *i + 1 < STEPS
            })
            .count();
        let drop = self.packed.len() - keep;
        self.packed.drain(..drop);
        drop > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photo::pixels::{Ink, StrokeSettings};
    use egui::{Color32, pos2};

    fn same(a: &Stack, b: &Stack) -> bool {
        a.mask == b.mask
            && a.place() == b.place()
            && a.active == b.active
            && a.layers.len() == b.layers.len()
            && a.layers
                .iter()
                .zip(&b.layers)
                .all(|(a, b)| (&a.pixels, &a.opacity_mask, &a.correction_mask, &a.name) == (&b.pixels, &b.opacity_mask, &b.correction_mask, &b.name))
    }

    /// Every kind of change, walked back and forth: each step comes back exactly, though the image
    /// was given another selection between two undos.
    #[test]
    fn every_step_comes_back_as_it_was() {
        // Not whole tiles, so the last ones are cut off.
        let mut now = Stack::new(RgbaImage::from_fn(300, 170, |x, y| image::Rgba([x as u8, y as u8, 9, 255])));
        let mut states = vec![];
        let mut undo = History::default();
        fn paint(s: &mut Stack, x: f32) {
            s.stroke(pos2(x, 20.), pos2(x + 60., 160.), 9., Ink::Brush(Color32::RED), &mut StrokeSettings::default());
        }
        let edits: [fn(&mut Stack); 10] = [
            |s| paint(s, 10.),
            |s| s.add(false),
            |s| paint(s, 200.),
            |s| s.layers[1].opacity_mask = Some(Arc::new(GrayImage::from_fn(300, 170, |x, _| image::Luma([x as u8])))),
            |s| s.layers.swap(0, 1),
            |s| s.mask = Some(Arc::new((0..300 * 170).map(|i| (i % 251) as u8).collect())),
            |s| s.clear(),
            |s| {
                s.layers.remove(0);
                s.active = 0;
            },
            |s| s.turn(true, (300, 170)),
            |s| paint(s, 40.),
        ];
        for edit in &edits {
            states.push(now.clone());
            undo.push(now.clone(), "Edit");
            edit(&mut now);
        }
        assert_eq!(undo.len(), edits.len());
        let last = now.clone();
        let mut redo = History::default();
        for state in states.iter().rev() {
            let (step, _) = undo.pop().unwrap();
            assert!(same(&step, state));
            redo.push(std::mem::replace(&mut now, step), "Edit");
            now.mask = None;
        }
        assert!(undo.is_empty());
        for state in states.iter().skip(1).chain([&last]) {
            let (step, _) = redo.pop().unwrap();
            assert_eq!(step.layers.len(), state.layers.len());
            assert!(step.layers.iter().zip(&state.layers).all(|(a, b)| a.pixels == b.pixels && a.opacity_mask == b.opacity_mask));
        }
        assert!(redo.is_empty());
    }

    /// A photo of a 24 MP camera keeps the strokes of a while of retouching.
    #[test]
    fn a_large_photo_keeps_thirty_strokes() {
        let mut now = Stack::new(RgbaImage::new(6048, 4024));
        let mut undo = History::default();
        for i in 0..30u16 {
            undo.push(now.clone(), "Brush");
            assert!(!undo.trim());
            let y = 100. + f32::from(i) * 120.;
            now.stroke(pos2(300., y), pos2(2300., y + 300.), 40., Ink::Brush(Color32::RED), &mut StrokeSettings::default());
        }
        assert_eq!(undo.len(), 30);
        while undo.len() > 1 {
            undo.pop();
        }
        assert!(undo.pop().unwrap().0.image().iter().all(|&v| v == 0), "back to the first");
    }
}

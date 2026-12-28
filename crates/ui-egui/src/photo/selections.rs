use super::{Editor, Tool, tr};
use egui::{Color32, Key, Painter, Pos2, Rect, Slider, Stroke, Ui};
use std::sync::{Arc, Weak};

pub(super) struct Settings {
    pub points: Vec<Pos2>,
    pub add: bool,
    pub subtract: bool,
    tolerance: f32,
    contiguous: bool,
    feather: f32,
    outline: Outline,
}
impl Default for Settings {
    fn default() -> Self {
        Self { points: vec![], add: false, subtract: false, tolerance: 32., contiguous: true, feather: 2., outline: Outline::default() }
    }
}
impl Tool {
    pub(super) fn selects(self) -> bool {
        matches!(self, Self::Object | Self::Lasso | Self::Polygon | Self::Quick | Self::Wand)
    }
}
impl Editor {
    pub(super) fn make_selection(&mut self) {
        let old = self.stack.mask.take();
        let s = &self.selection;
        if matches!(self.tool, Tool::Quick | Tool::Wand) {
            self.stack.grow(&self.path, self.tool == Tool::Wand, s.tolerance, s.contiguous, self.radius);
        } else {
            self.stack.select(&self.path, self.tool == Tool::Object);
        }
        if (s.subtract || s.add)
            && let Some(old) = old
        {
            if let Some(new) = self.stack.mask.as_mut() {
                for (v, &prior) in Arc::make_mut(new).iter_mut().zip(old.iter()) {
                    *v = if s.subtract { prior.saturating_sub(*v) } else { prior.max(*v) };
                }
            } else {
                self.stack.mask = Some(old);
            }
        }
        self.stack.mask = self.stack.mask.take().filter(|m| m.iter().any(|&v| v > 0));
    }
    pub(super) fn vertex(&mut self, p: Pos2, scale: f32) {
        if !self.stack.layers[self.stack.active].visible {
            self.message = tr("Show the active layer first.").into();
            return;
        }
        self.message.clear();
        let points = &mut self.selection.points;
        if points.len() >= 3 && points[0].distance(p) * scale <= 7. {
            self.close_polygon();
        } else {
            points.push(p);
        }
    }
    fn close_polygon(&mut self) {
        if self.selection.points.len() >= 3 {
            self.path = std::mem::take(&mut self.selection.points);
            self.finish();
        }
    }
    pub(super) fn selection_keys(&mut self, ui: &Ui) -> bool {
        if !self.selection.points.is_empty() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                self.close_polygon();
                return true;
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.selection.points.clear();
                return true;
            }
            if ui.input(|i| i.key_pressed(Key::Backspace) || i.key_pressed(Key::Delete)) {
                self.selection.points.pop();
                return true;
            }
        }
        if ui.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::I)) {
            self.invert();
            return true;
        }
        false
    }
    fn invert(&mut self) {
        if let Some(m) = self.stack.mask.as_mut() {
            for v in Arc::make_mut(m) {
                *v = 255 - *v;
            }
            if m.iter().all(|&a| a == 0) {
                self.stack.mask = None;
            }
            self.dirty = true;
        }
    }
    fn soften(&mut self) {
        let (w, h) = self.stack.image().dimensions();
        if let Some(m) = &self.stack.mask {
            let input = m.iter().map(|&v| v as f32 / 255.).collect::<Vec<_>>();
            let out = photocraft_algo::selection::feather(&input, w as usize, h as usize, self.selection.feather);
            self.stack.mask = Some(Arc::new(out.into_iter().map(|a| (a * 255.).round() as u8).collect()));
            self.dirty = true;
        }
    }
    pub(super) fn selection_options(&mut self, ui: &mut Ui) {
        if self.tool == Tool::Crop {
            return;
        }
        if self.tool.selects() {
            ui.label(tr("Shift adds · Option subtracts"));
            if self.tool == Tool::Wand {
                ui.label(tr("Tolerance"));
                ui.add(Slider::new(&mut self.selection.tolerance, 0.0..=255.).integer());
                ui.checkbox(&mut self.selection.contiguous, tr("Contiguous"));
            }
            if self.tool == Tool::Quick {
                ui.label(tr("Brush radius"));
                ui.add(Slider::new(&mut self.radius, 1.0..=256.).suffix(" px"));
            }
            if self.tool == Tool::Polygon && ui.add_enabled(self.selection.points.len() >= 3, egui::Button::new(tr("Close polygon"))).clicked() {
                self.close_polygon();
            }
        }
        if self.stack.mask.is_some() {
            if ui.button(tr("Invert selection")).on_hover_text("⇧⌘I").clicked() {
                self.invert();
            }
            ui.label(tr("Feather radius"));
            ui.add(Slider::new(&mut self.selection.feather, 0.5..=20.).suffix(" px"));
            if ui.button(tr("Feather")).clicked() {
                self.soften();
            }
            ui.separator();
        }
    }
    pub(super) fn selection_overlay(&mut self, ui: &Ui, p: &Painter, rect: Rect, scale: f32, cur: Option<Pos2>) {
        let map = |a: &Pos2| rect.min + a.to_vec2() * scale;
        if self.tool == Tool::Quick && !self.path.is_empty() {
            p.add(egui::Shape::line(
                self.path.iter().map(map).collect(),
                Stroke::new(self.radius * 2. * scale, ui.visuals().selection.bg_fill.gamma_multiply(0.45)),
            ));
        }
        if let Some(first) = self.selection.points.first() {
            for (width, color) in [(3., Color32::BLACK), (1., Color32::WHITE)] {
                let stroke = Stroke::new(width, color);
                p.add(egui::Shape::line(self.selection.points.iter().map(map).chain(cur).collect(), stroke));
                p.circle_stroke(map(first), 5., stroke);
            }
        }
        if let Some(m) = &self.stack.mask {
            let animate = ui.style().animation_time > 0.;
            let phase = if animate {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(90));
                ui.input(|i| (i.time * 10. % 8.) as f32)
            } else {
                0.
            };
            outline(&mut self.selection.outline, p, rect, scale, m, self.stack.image().width() as usize, phase);
        }
    }
}

/// The selection's edge as lines in image pixels, kept while the selection, the zoom and the part in
/// view stay the same: only the dashes move from frame to frame.
#[derive(Default)]
pub(super) struct Outline {
    mask: Weak<Vec<u8>>,
    part: [usize; 5],
    lines: Vec<[Pos2; 2]>,
}

/// The edges of `mask` (`w` pixels wide) within `part` (left, top, right, bottom, step), sampled
/// every `step` pixels; edges in line with each other are one line.
fn edges(mask: &[u8], w: usize, part: [usize; 5]) -> Vec<[Pos2; 2]> {
    let [left, top, right, bottom, step] = part;
    let h = mask.len() / w;
    let on = |x: Option<usize>, y: Option<usize>| x.zip(y).is_some_and(|(x, y)| x < w && y < h && mask[y * w + x] >= 128);
    let mut lines = Vec::new();
    // Along `run` positions, the stretches where the two sides of an edge differ.
    let mut scan = |run: &[usize], differs: &dyn Fn(usize) -> bool, line: &dyn Fn(usize, usize) -> [Pos2; 2]| {
        let mut from = None;
        for &at in run {
            match (differs(at), from) {
                (true, None) => from = Some(at),
                (false, Some(start)) => {
                    lines.push(line(start, at));
                    from = None;
                }
                _ => {}
            }
        }
        if let (Some(start), Some(&last)) = (from, run.last()) {
            lines.push(line(start, last + step));
        }
    };
    let columns: Vec<usize> = (left..right).step_by(step).collect();
    let rows: Vec<usize> = (top..bottom).step_by(step).collect();
    let (wf, hf) = (w as f32, h as f32);
    for y in (top..bottom + step).step_by(step) {
        let edge = (y as f32).min(hf);
        scan(&columns, &|x| on(Some(x), Some(y)) != on(Some(x), y.checked_sub(step)), &|a, b| {
            [egui::pos2(a as f32, edge), egui::pos2((b as f32).min(wf), edge)]
        });
    }
    for x in (left..right + step).step_by(step) {
        let edge = (x as f32).min(wf);
        scan(&rows, &|y| on(Some(x), Some(y)) != on(x.checked_sub(step), Some(y)), &|a, b| {
            [egui::pos2(edge, a as f32), egui::pos2(edge, (b as f32).min(hf))]
        });
    }
    lines
}

/// Marching ants along the visible edge of `mask`: black with white dashes `phase` along. A very
/// ragged edge is drawn without its dashes rather than cut short.
fn outline(kept: &mut Outline, p: &Painter, rect: Rect, scale: f32, mask: &Arc<Vec<u8>>, w: usize, phase: f32) {
    const DASH: f32 = 4.;
    const MANY: f32 = 80_000.;
    let visible = p.clip_rect().intersect(rect);
    if !visible.is_positive() || w == 0 {
        return;
    }
    let h = mask.len() / w;
    let step = (1. / scale).floor().max(1.) as usize;
    let (start, end) = ((visible.min - rect.min) / scale, (visible.max - rect.min) / scale);
    let from = |v: f32| v.max(0.) as usize / step * step;
    let part = [from(start.x), from(start.y), w.min(end.x.ceil() as usize), h.min(end.y.ceil() as usize), step];
    if !kept.mask.ptr_eq(&Arc::downgrade(mask)) || kept.part != part {
        *kept = Outline { mask: Arc::downgrade(mask), part, lines: edges(mask, w, part) };
    }
    let length: f32 = kept.lines.iter().map(|[a, b]| a.distance(*b) * scale).sum();
    for line in &kept.lines {
        let [a, b] = line.map(|q| rect.min + q.to_vec2() * scale);
        p.line_segment([a, b], Stroke::new(1.5, Color32::BLACK));
        if length > MANY {
            continue;
        }
        // Dashes by place on screen, so they run on from one line to the next.
        let len = a.distance(b);
        let mut at = -(a.x + a.y + phase).rem_euclid(2. * DASH);
        while at < len {
            let (s, e) = (at.max(0.), (at + DASH).min(len));
            if e > s {
                p.line_segment([a.lerp(b, s / len), a.lerp(b, e / len)], Stroke::new(1.5, Color32::WHITE));
            }
            at += 2. * DASH;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crop_image_tests::setup, photo::open};
    #[test]
    fn a_selection_is_outlined_all_round_in_joined_lines() {
        let (w, h) = (20usize, 10usize);
        let mask: Vec<u8> = (0..w * h).map(|i| if (4..12).contains(&(i % w)) && (2..7).contains(&(i / w)) { 255 } else { 0 }).collect();
        let lines = edges(&mask, w, [0, 0, w, h, 1]);
        assert_eq!(lines.len(), 4, "one line a side: {lines:?}");
        let around: f32 = lines.iter().map(|[a, b]| a.distance(*b)).sum();
        assert_eq!(around, 2. * (8. + 5.));
        assert_eq!(edges(&vec![255; w * h], w, [0, 0, w, h, 1]).len(), 4, "the image's own edge closes it");
    }
    #[test]
    fn color_add_subtract_feather_and_invert_preserve_source() {
        let (mut u, _, _) = setup();
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        let original = e.stack.image().clone();
        e.choose(Tool::Wand);
        let left = pos_selector(5);
        let right = pos_selector(34);
        e.begin(left, false);
        e.finish();
        let first = e.stack.mask.clone().unwrap();
        assert!(first[405] > first[434]);
        e.selection.add = true;
        e.begin(right, false);
        e.finish();
        let both = e.stack.mask.clone().unwrap();
        assert!(both[405] > 0 && both[434] > 0);
        e.selection.subtract = true;
        e.begin(left, true);
        e.finish();
        let final_mask = e.stack.mask.clone().unwrap();
        assert_eq!(final_mask[405], 0);
        assert!(final_mask[434] > 0);
        e.soften();
        let soft = e.stack.mask.clone().unwrap();
        assert_ne!(soft, final_mask);
        e.invert();
        assert!(e.stack.mask.as_ref().unwrap().iter().zip(soft.iter()).all(|(&x, &y)| x == 255 - y));
        assert_eq!(&original, e.stack.image());
    }
    fn pos_selector(x: u32) -> Pos2 {
        egui::pos2(x as f32, 10.)
    }
    #[test]
    fn polygon_closure_and_brush_select_only_inside() {
        let (mut u, _, _) = setup();
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.choose(Tool::Polygon);
        for (x, y) in [(2., 2.), (15., 2.), (15., 18.), (2., 18.), (2., 2.)] {
            e.vertex(egui::pos2(x, y), 2.);
        }
        assert!(e.selection.points.is_empty());
        let m = e.stack.mask.clone().unwrap();
        assert!(m[405] > m[434]);
        e.choose(Tool::Quick);
        e.radius = 2.;
        e.begin(pos_selector(32), false);
        e.drag(pos_selector(34));
        e.finish();
        let m = e.stack.mask.as_ref().unwrap();
        assert!(m[434] > m[405]);
    }
}

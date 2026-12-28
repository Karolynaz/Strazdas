//! Done and Save: the edited image is composited and encoded away from the window's thread, then
//! put in the document by `image.replace`. The edit stays open until that has worked.
use super::{Editor, FigApp, Stack, pixels::Place, png_bytes, target_of, tr};
use crate::i18n::trf;
use egui::Ui;
use figcraft_engine::{
    EngineError,
    cmd::image::{frame_refusal, layers::Staged},
};
use serde_json::json;
use std::sync::mpsc;

/// What follows once the edit is in the document.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Then {
    /// Edit closes.
    Close,
    /// The document is saved, and Edit stays open.
    Save,
}
pub(super) struct Finish {
    then: Then,
    ready: mpsc::Receiver<Option<Staged>>,
}

/// `stack` as `image.replace` takes it: with its layers, or merged.
fn staged(stack: &Stack, layered: bool, profile: figcraft_color::ColorProfile) -> Option<Staged> {
    let staged = if layered {
        Staged::layered(&stack.encoded()?).ok()?
    } else {
        let (w, h) = stack.image().dimensions();
        Staged::merged(png_bytes(&stack.composite(), w, h, image::ExtendedColorType::Rgba8)?)
    };
    staged.warm(profile);
    Some(staged)
}

/// Why a command refused, without its name.
fn reason(e: EngineError) -> String {
    match e {
        EngineError::Disabled(_, why) | EngineError::BadParams { msg: why, .. } => why,
        e => e.to_string(),
    }
}

/// Save from the menu while an image is being edited: whether it was, so that Edit takes it.
pub(crate) fn save(app: &mut FigApp) -> bool {
    let Some(editor) = app.photo.as_mut() else { return false };
    if !editor.backup.offered() {
        editor.wanted = Some(Then::Save);
    }
    true
}

impl Editor {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some() || self.finish.is_some() || self.transform.as_ref().is_some_and(|t| t.applying)
    }
    /// Whether a wait has gone on for long enough to be worth showing.
    pub(super) fn slow(&mut self, ui: &Ui) -> bool {
        let now = ui.input(|i| i.time);
        now - *self.busy_since.get_or_insert(now) > 0.25
    }
    /// Say what a wait is for once it is a slow one; true when the user cancels it.
    pub(super) fn waiting(&mut self, ui: &Ui, label: &str) -> bool {
        let mut cancel = false;
        if self.slow(ui) {
            crate::theme::modal(ui.ctx(), egui::Id::unique("repair-progress"), |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(label);
                });
                cancel = ui.button(tr("Cancel")).clicked();
            });
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
        cancel || ui.input(|i| i.key_pressed(egui::Key::Escape))
    }
    /// A message the side panel shows, brought back when it is hidden.
    pub(super) fn say(&mut self, message: String) {
        self.view.hidden = false;
        self.message = message;
    }

    /// Learn from the document what the layer's box may do.
    pub(super) fn look(&mut self, app: &FigApp) {
        let doc = app.session.docs.iter().find(|d| d.uid == self.target.file).map(|d| d.doc.as_ref().clone());
        self.refused = doc.as_ref().and_then(|doc| frame_refusal(doc, self.target.node, self.target.index, None)).map(|why| cannot_reframe(&why));
        self.placed = doc;
    }
    /// Why the design can't show a canvas at `next`.
    pub(super) fn refusal(&self, next: Place) -> Option<String> {
        let frame = next.against(self.committed)?;
        frame_refusal(self.placed.as_ref()?, self.target.node, self.target.index, Some(frame)).map(|why| cannot_reframe(&why))
    }

    /// Start putting the edit in the document; true when it is there and Edit closes.
    pub(super) fn start_finish(&mut self, app: &mut FigApp, then: Then) -> bool {
        /// Up to so many pixels of all layers, an image is ready before the next frame.
        const AT_ONCE: usize = 1_000_000;
        if !self.apply_crop() {
            self.view.hidden = false;
            return false;
        }
        if !self.reach_target(app) {
            self.say(tr("The original image was changed or removed. Export a PNG to keep your edits.").into());
            return false;
        }
        if !self.changed() {
            return self.follow(app, then);
        }
        let profile = app.session.doc().map(|d| d.color_profile).unwrap_or_default();
        let (stack, layered) = (self.stack.clone(), self.keep_layers && self.has_layers());
        if stack.image().len() / 4 * stack.layers.len() <= AT_ONCE {
            return self.put(app, staged(&stack, layered, profile), then);
        }
        let (tx, ready) = mpsc::channel();
        let work = move || {
            let _ = tx.send(staged(&stack, layered, profile));
        };
        if std::thread::Builder::new().name("photo-apply".into()).spawn(work).is_err() {
            self.say(tr("Could not start image processing.").into());
            return false;
        }
        self.message.clear();
        self.finish = Some(Finish { then, ready });
        false
    }
    /// Wait for the image [`start_finish`](Self::start_finish) is making, then put it in the
    /// document; true when it is there and Edit closes.
    pub(super) fn finishing(&mut self, app: &mut FigApp, ui: &Ui) -> bool {
        let Some(finish) = &self.finish else { return false };
        let then = finish.then;
        match finish.ready.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                if self.waiting(ui, tr("Applying the edit…")) {
                    self.finish = None;
                }
                false
            }
            result => {
                self.finish = None;
                ui.ctx().request_repaint();
                self.put(app, result.ok().flatten(), then)
            }
        }
    }
    fn put(&mut self, app: &mut FigApp, ready: Option<Staged>, then: Then) -> bool {
        let Some(ready) = ready else {
            self.say(tr("Could not apply the image. Your edits are still open.").into());
            return false;
        };
        // The document may have changed while the image was being made.
        if !self.reach_target(app) {
            self.say(tr("The original image was changed or removed. Export a PNG to keep your edits.").into());
            return false;
        }
        if let Err(why) = self.place(app, ready) {
            self.say(trf("Could not apply the image: {why}. Your edits are still open.", &[("why", &why)]));
            return false;
        }
        self.confirming = false;
        self.follow(app, then)
    }
    fn place(&self, app: &mut FigApp, ready: Staged) -> Result<(), String> {
        let mut params = json!({"ids":[self.target.node.0],"index":self.target.index,"staged":true});
        if let Some(frame) = self.stack.place().against(self.committed) {
            params["cropOrigin"] = json!(frame.origin);
            if frame.turn != 0 {
                params["turn"] = json!(frame.turn);
            }
        }
        app.session.staged_image = Some(ready);
        let placed = app.try_run_user("image.replace", params).map(drop).map_err(reason);
        // Refused before the command looked at the image: it isn't kept for another.
        app.session.staged_image = None;
        placed
    }
    /// The document has the edit as it is now.
    fn follow(&mut self, app: &mut FigApp, then: Then) -> bool {
        self.backup.clear();
        if then == Then::Close {
            return true;
        }
        if self.changed()
            && let Some(target) = target_of(app, self.target.node)
        {
            self.target = target;
            self.committed = self.stack.place();
            (self.applied, self.edited) = (true, false);
            self.look(app);
            self.move_draft(app);
        }
        app.save_in_background();
        false
    }

    #[cfg(test)]
    pub(super) fn apply(&self, app: &mut FigApp) -> bool {
        let ready = staged(&self.stack, self.keep_layers && self.has_layers(), Default::default());
        ready.is_some_and(|ready| self.place(app, ready).is_ok())
    }
}

fn cannot_reframe(why: &str) -> String {
    trf("This image can't be cropped or rotated: {why}.", &[("why", &why)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crop_image_tests::setup,
        layers_drag_tests::Ui as TestUi,
        photo::{open, target},
    };
    use egui::{Event, Key, Modifiers};
    use image::RgbaImage;

    struct Save(std::path::PathBuf);
    impl crate::Services for Save {
        fn pick_save(&mut self, _: &str, _: &str, _: &[&str]) -> crate::DialogFuture {
            Box::pin(std::future::ready(Some(self.0.clone())))
        }
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }
    fn save_chord(u: &mut TestUi) {
        let cmd = Modifiers { command: true, mac_cmd: true, ..Default::default() };
        u.frame_with(vec![key(Key::S, cmd)], cmd);
        u.frame(vec![]);
    }
    /// An edit too large to be ready at once, on the image `setup` places.
    fn large_edit(u: &mut TestUi) {
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.stack = Stack::new(RgbaImage::from_pixel(1200, 900, image::Rgba([10, 200, 30, 255])));
        (e.committed.size, e.original_size) = ((1200, 900), (1200, 900));
        e.stroke_for_test();
    }
    fn settle(u: &mut TestUi) {
        for _ in 0..2000 {
            if !u.app.photo.as_ref().is_some_and(Editor::busy) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            u.frame(vec![]);
        }
        panic!("the edit never finished");
    }

    #[test]
    fn done_on_a_large_image_waits_with_the_edit_open_and_escape_keeps_it() {
        let (mut u, _, _) = setup();
        let original = target(&u.app).unwrap().hash;
        large_edit(&mut u);
        u.frame(vec![]);
        // A result that isn't there yet.
        let (late, ready) = mpsc::channel();
        u.app.photo.as_mut().unwrap().finish = Some(Finish { then: Then::Close, ready });
        u.frame(vec![]);
        let e = u.app.photo.as_ref().unwrap();
        assert!(e.busy() && e.changed());
        // Nothing gets through to the image meanwhile, and a window close is held.
        let (at, before) = (e.nav.image.unwrap().center(), e.stack.image().clone());
        assert!(matches!(crate::windows::close_decision(&mut u.app, &u.ctx), craft_ui::shell::embed::CloseDecision::Hold));
        u.app.photo.as_mut().unwrap().confirming = false;
        u.frame(vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(late.send(None).is_err(), "nobody waits for it any more");
        let e = u.app.photo.as_ref().unwrap();
        assert!(!e.busy() && e.undo.len() == 1 && *e.stack.image() == before);
        assert_eq!(target(&u.app).unwrap().hash, original);

        u.app.photo.as_mut().unwrap().wanted = Some(Then::Close);
        u.frame(vec![]);
        u.button(at, true);
        u.button(at, false);
        settle(&mut u);
        assert!(u.app.photo.is_none());
        let done = target(&u.app).unwrap().hash;
        let bytes = u.app.session.doc().unwrap().images[&done].bytes().unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), before);
        u.app.session.undo().unwrap();
        assert_eq!(target(&u.app).unwrap().hash, original);
    }

    #[test]
    fn an_image_changed_while_done_works_is_left_alone_and_the_edit_stays() {
        let (mut u, layer, _) = setup();
        large_edit(&mut u);
        u.app.photo.as_mut().unwrap().wanted = Some(Then::Close);
        u.frame(vec![]);
        assert!(u.app.photo.as_ref().unwrap().busy());
        u.app.session.execute("node.set", &json!({"ids": [layer], "props": {"locked": true}})).unwrap();
        settle(&mut u);
        let e = u.app.photo.as_ref().unwrap();
        assert!(e.changed() && !e.message.is_empty());
        assert!(u.app.session.staged_image.is_none());
    }

    #[test]
    fn command_s_applies_the_edit_saves_the_file_and_stays_in_edit() {
        let path = std::env::temp_dir().join(format!("strazdas-edit-save-{}.figcraft", std::process::id()));
        let (mut u, layer, _) = setup();
        u.app.services = Box::new(Save(path.clone()));
        let original = target(&u.app).unwrap().hash;
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.crop = Some(egui::Rect::from_min_max(egui::pos2(10., 0.), egui::pos2(40., 20.)));
        assert!(e.apply_crop());
        e.stroke_for_test();
        save_chord(&mut u);
        for _ in 0..200 {
            if path.exists() && !u.app.async_control.has_in_flight() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            u.frame(vec![]);
        }
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let saved = target(&u.app).unwrap().hash;
        assert_ne!(saved, original);
        let (doc, _) = figcraft_format::load_bytes(&bytes).unwrap();
        assert!(doc.images.contains_key(&saved), "the file has the edit");
        let e = u.app.photo.as_mut().unwrap();
        assert!(!e.changed(), "nothing is left to apply");
        // Undo reaches back past the save, and what follows goes on from the saved frame.
        let width = |app: &FigApp| app.session.doc().unwrap().world_bounds(layer).unwrap().width();
        e.history(false);
        e.history(false);
        assert!(e.changed());
        let cropped = width(&u.app);
        let mut e = u.app.photo.take().unwrap();
        assert!(e.start_finish(&mut u.app, Then::Close));
        assert!(width(&u.app) > cropped, "the crop is undone in the design too");
        assert_eq!(width(&u.app).round(), 200.);
    }

    #[test]
    fn a_refused_frame_is_said_in_edit_before_and_at_apply() {
        let (mut u, layer, _) = setup();
        let mut fills = u.app.session.doc().unwrap().node(layer).unwrap().fills.clone();
        let figcraft_color::PaintKind::Image(img) = &mut fills[0].kind else { panic!("image fill") };
        img.scale_mode = figcraft_color::ImageScaleMode::Tile;
        u.app.run("node.set", json!({"ids": [layer], "props": {"fills": fills}}));
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.choose(crate::photo::Tool::Crop);
        assert!(e.tool != crate::photo::Tool::Crop && e.message.contains("tiles"), "{}", e.message);
        e.turn(true);
        assert!(!e.busy() && !e.changed());
        // One that only turns out at the end says why too.
        e.message.clear();
        e.placed = None;
        e.crop = Some(egui::Rect::from_min_max(egui::pos2(10., 0.), egui::pos2(40., 20.)));
        e.view.hidden = true;
        e.wanted = Some(Then::Close);
        u.frame(vec![]);
        let e = u.app.photo.as_ref().unwrap();
        assert!(e.message.contains("tiles") && !e.view.hidden, "{}", e.message);
        assert!(e.changed());
    }
}

//! An editor draft is separate from document autosave. Only completed gestures are captured.
use super::{Editor, FigApp, Stack, tr};
use crate::i18n::tr_noop;
use egui::Ui;
use figcraft_engine::cmd::image::layers;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Backup {
    file: Option<PathBuf>,
    /// The document's own file when `file` was named after it.
    document: Option<String>,
    pending: bool,
    due: Option<f64>,
    worker: Option<mpsc::Receiver<bool>>,
    generation: Arc<Mutex<u64>>,
    offer: bool,
    failed: bool,
}
fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}
fn restore(path: &Path) -> Option<Stack> {
    // Four bytes a pixel, a third more as base64, and room for masks.
    if path.metadata().ok()?.len() > layers::MAX_STACK_PIXELS * 7 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let (w, h): (u32, u32) = serde_json::from_value(v["size"].clone()).ok()?;
    let origin: [i32; 2] = serde_json::from_value(v["origin"].clone()).ok()?;
    if origin.iter().any(|v| v.unsigned_abs() > 100_000_000) {
        return None;
    }
    let center = v["center"].as_array().map_or([0.; 2], |c| std::array::from_fn(|i| c.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.)));
    let turn = v["turn"].as_u64().map_or(Some(0), |t| u8::try_from(t).ok().filter(|t| *t < 4))?;
    let (_, saved, resources) = layers::prepare(&v).ok()?;
    let mut doc = figcraft_doc::Document::new("Recovery");
    for (key, bytes) in resources {
        doc.images.insert(key, figcraft_doc::ImageData::new(Arc::new(bytes), w, h));
    }
    let mut stack = Stack::restore(&doc, &saved, (w, h))?;
    (stack.turn, stack.origin, stack.center) = (turn, origin, center);
    Some(stack)
}
impl Backup {
    pub(super) fn offered(&self) -> bool {
        self.offer
    }
    pub(super) fn changed(&mut self) {
        self.pending = true;
    }
    pub(super) fn clear(&mut self) {
        self.pending = false;
        self.due = None;
        if let Some(path) = &self.file
            && let Ok(mut generation) = self.generation.lock()
        {
            *generation += 1;
            self.failed = !remove(path);
        }
    }
    fn tick(&mut self, ui: &Ui, stack: &Stack, ready: bool) {
        let Some(path) = self.file.clone() else { return };
        if let Some(worker) = &self.worker {
            match worker.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                    return;
                }
                result => {
                    self.failed = !matches!(result, Ok(true));
                    self.worker = None;
                    if self.failed {
                        self.pending = true;
                    }
                }
            }
        }
        if !self.pending {
            return;
        }
        let now = ui.input(|i| i.time);
        let until = *self.due.get_or_insert(now + 5.) - now;
        if until > 0. || !ready {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(until.max(0.25)));
            return;
        }
        let guard = self.generation.clone();
        let Ok(version) = guard.lock().map(|g| *g) else { return };
        let snapshot = stack.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = false;
        self.due = None;
        self.worker = Some(rx);
        let _ = std::thread::Builder::new().name("photo-draft".into()).spawn(move || {
            let bytes = snapshot.encoded().and_then(|v| serde_json::to_vec(&v).ok());
            let ok = bytes.is_some_and(|data| guard.lock().is_ok_and(|g| *g != version || figcraft_format::write_file_atomic(&path, &data).is_ok()));
            let _ = tx.send(ok);
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }
}
impl Editor {
    pub(super) fn attach(mut self, app: &FigApp) -> Self {
        self.look(app);
        if let Some(base) = app.services.design_image_dir() {
            let root = base.join("photo-edit");
            use std::os::unix::fs::DirBuilderExt;
            if std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&root).is_err() {
                self.backup.failed = true;
                return self;
            }
            self.advanced.load(root.join("presets.json"));
            self.name_draft(app, &root);
            self.backup.offer = self.backup.file.as_deref().is_some_and(Path::is_file);
        }
        self
    }
    /// The draft belongs to this image in this file of the document.
    fn name_draft(&mut self, app: &FigApp, root: &Path) {
        self.backup.document = self.document_path(app).map(str::to_owned);
        let key = serde_json::json!([self.backup.document, self.target.node.0, self.target.index, self.target.hash, self.target.saved]);
        self.backup.file = Some(root.join(format!("{}.draft", figcraft_format::image_hash(key.to_string().as_bytes()))));
    }
    fn document_path<'a>(&self, app: &'a FigApp) -> Option<&'a str> {
        app.session.docs.iter().find(|d| d.uid == self.target.file)?.path.as_deref()
    }
    /// Go on with the draft of the image the document has now.
    pub(super) fn move_draft(&mut self, app: &FigApp) {
        if let Some(root) = self.backup.file.as_deref().and_then(Path::parent).map(Path::to_path_buf) {
            self.backup.clear();
            self.name_draft(app, &root);
            self.backup.pending = self.changed();
        }
    }
    /// The document was saved as another file.
    pub(super) fn follow_path(&mut self, app: &FigApp) {
        if self.backup.file.is_some() && !self.backup.offer && self.backup.document.as_deref() != self.document_path(app) {
            self.move_draft(app);
        }
    }
    pub(super) fn recovery(&mut self, ui: &Ui) -> bool {
        if !self.backup.offer {
            let ready = self.path.is_empty() && self.transform.is_none() && !ui.input(|i| i.pointer.primary_down());
            self.backup.tick(ui, &self.stack, ready);
            return false;
        }
        crate::theme::modal(ui.ctx(), egui::Id::unique("photo-recover"), |ui| {
            ui.set_width(330.);
            ui.heading(tr("Recover image edits?"));
            ui.label(tr("An unfinished edit was found for this image. Restore the layers or discard the draft."));
            if self.backup.failed {
                ui.label(tr("This draft could not be read."));
            }
            ui.add_space(16.);
            ui.horizontal_wrapped(|ui| {
                if crate::theme::destructive_button(ui, tr("Discard draft")).clicked() {
                    self.backup.clear();
                    self.backup.offer = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true), |ui| {
                    if crate::widgets::dialog_button(ui, tr("Restore edits"), true, true).clicked() {
                        if let Some(stack) = self.backup.file.as_deref().and_then(restore) {
                            self.record(tr_noop("Restore edits"));
                            self.stack = stack;
                            self.backup.offer = false;
                            self.backup.failed = false;
                        } else {
                            self.backup.failed = true;
                        }
                    }
                });
            });
        });
        true
    }
    pub(super) fn backup_status(&self, ui: &mut Ui) {
        if self.backup.failed {
            ui.label(tr("Draft unavailable. Apply and save your edits."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{crop_image_tests::setup, photo::open};
    struct Profile(PathBuf);
    impl crate::Services for Profile {
        fn design_image_dir(&self) -> Option<PathBuf> {
            Some(self.0.clone())
        }
    }
    #[test]
    fn interrupted_session_restores_its_layers_and_clears_the_draft_on_discard() {
        let root = std::env::temp_dir().join(format!("photo-draft-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let (mut u, _, _) = setup();
        u.app.services = Box::new(Profile(root.clone()));
        open(&mut u.app);
        let e = u.app.photo.as_mut().unwrap();
        e.add(false);
        e.stack.layers[0].corrections.exposure = -50;
        e.stack.origin = [-3, 9];
        (e.stack.turn, e.stack.center) = (3, [4.5, -2.]);
        let place = e.stack.place();
        e.backup.due = Some(0.);
        let path = e.backup.file.clone().unwrap();
        let expected = e.stack.composite();
        u.frame(vec![]);
        let mut e = u.app.photo.take().unwrap();
        assert!(e.backup.worker.take().unwrap().recv().unwrap());
        open(&mut u.app);
        assert!(u.app.photo.as_ref().unwrap().backup.offer);
        let stack = restore(&path).unwrap();
        assert_eq!(stack.origin, [-3, 9]);
        assert!(stack.place() == place);
        assert_eq!(stack.layers.len(), 2);
        assert_eq!(stack.composite(), expected);
        let e = u.app.photo.as_mut().unwrap();
        e.backup.clear();
        assert!(!path.exists());
        std::fs::remove_dir(root.join("photo-edit")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}

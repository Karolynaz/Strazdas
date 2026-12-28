//! The question macOS windows ask when the file in front was saved somewhere else (another app, or
//! another Mac through a cloud folder) while it has unsaved changes here: reload it, keep this
//! version as a copy, or replace the other one. The engine finds the change and refuses to save
//! over it; this only asks.

use std::path::Path;

use egui::{Context, RichText};
use figcraft_engine::cloud;
use figcraft_engine::file_access::Stamp;
use serde_json::json;

use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular, semibold};
use crate::{FigApp, a11y, widgets};

/// What was asked in this window.
#[derive(Default)]
pub struct State {
    /// The tab a Save asked about: shown even when the same change was put off before.
    asked: Option<u64>,
    /// The tab and the other save the person put off deciding about.
    later: Option<(u64, Stamp)>,
    /// The tab the question shows for, once its first button has the keyboard.
    focused: Option<u64>,
}

enum Answer {
    Reload,
    Copy,
    Overwrite,
    Later,
}

/// Writing a file on another thread: until it is taken in, the file looks changed by someone else.
fn saving(app: &FigApp) -> bool {
    app.async_control.has_in_flight()
}

/// Before a Save of the file in front: ask instead when someone else saved it since.
pub(crate) fn ask_before_save(app: &mut FigApp) -> bool {
    let changed = |app: &FigApp| app.session.ds().is_ok_and(|d| d.branch_of.is_none() && d.changed_on_disk());
    if saving(app) || !changed(app) {
        return false;
    }
    // The other save as the engine sees it now (a tab without edits of its own just takes it).
    app.run("file.refresh", json!({"automatic": true}));
    if !changed(app) {
        return false;
    }
    app.ui.disk_conflict.asked = app.session.ds().ok().map(|d| d.uid);
    true
}

pub(crate) fn show(app: &mut FigApp, ctx: &Context) {
    let Some((uid, path, stamp)) = waiting(app) else {
        app.ui.disk_conflict.focused = None;
        return;
    };
    let t = Tokens::get(ctx);
    let first = app.ui.disk_conflict.focused != Some(uid);
    let name = Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let modal = crate::theme::modal(ctx, egui::Id::unique("disk_conflict"), |ui| {
        ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(0.0, 480.0));
        ui.label(RichText::new(trf("{name} was also saved somewhere else", &[("name", &name)])).font(semibold(14.0)).color(t.text));
        ui.add_space(6.0);
        for text in [
            tr("Another app or another Mac changed the file since you opened or saved it here."),
            tr("Reload shows that version and drops your unsaved changes. Overwrite replaces it with yours."),
        ] {
            ui.label(RichText::new(text).font(regular(12.0)).color(t.text_secondary));
        }
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            let copy = widgets::dialog_button(ui, tr("Keep mine as a copy"), true, true);
            if first && ui.is_visible() {
                copy.request_focus();
            }
            let reload = widgets::dialog_button(ui, tr("Reload"), false, true);
            let overwrite = crate::theme::destructive_button(ui, tr("Overwrite"));
            let later = widgets::dialog_button(ui, tr("Later"), false, true);
            for button in [&copy, &reload, &overwrite, &later] {
                a11y::ring_around(ui, button.rect, button);
            }
            [(copy, Answer::Copy), (reload, Answer::Reload), (overwrite, Answer::Overwrite), (later, Answer::Later)]
                .into_iter()
                .find_map(|(button, answer)| button.clicked().then_some(answer))
        })
        .inner
    });
    app.ui.disk_conflict.focused = Some(uid);
    let closed = modal.should_close().then_some(Answer::Later);
    let Some(answer) = modal.inner.or(closed) else { return };
    app.ui.disk_conflict.asked = None;
    // Whatever was chosen, this one save elsewhere isn't asked about again.
    app.ui.disk_conflict.later = stamp.map(|s| (uid, s));
    match answer {
        Answer::Later => {}
        Answer::Reload if cloud::online_only(&path) => crate::cloud::fetch(app, &path, crate::cloud::Then::Revert(uid)),
        Answer::Reload => {
            app.run("file.revert", json!({}));
        }
        Answer::Overwrite => {
            if let Some(r) = app.run("file.save", json!({"overwrite": true})) {
                app.toast_saved(&r);
            }
        }
        Answer::Copy => {
            let file = Path::new(&path);
            let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return };
            let copy = cloud::free_name(dir, &name.to_string_lossy());
            if app.run("file.saveAs", json!({"path": copy.to_string_lossy()})).is_some() {
                let name = copy.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                app.toast(trf("Saved as {name}", &[("name", &name)]));
            }
        }
    }
}

/// The file in front, when there is something to ask about it now: its tab, its path and the
/// save elsewhere.
fn waiting(app: &FigApp) -> Option<(u64, String, Option<Stamp>)> {
    if app.ui.home || app.ui.present.is_some() || saving(app) {
        return None;
    }
    let d = app.session.ds().ok().filter(|d| app.shows(d.uid) && d.branch_of.is_none() && d.preview.is_none())?;
    let state = &app.ui.disk_conflict;
    let stamp = d.disk_conflict().cloned();
    let asked = state.asked == Some(d.uid);
    // Not in the middle of a drag or of typing.
    let busy = d.interaction.is_some() || d.text_edit.is_some() || d.text_preview.is_some();
    let new = stamp.as_ref().is_some_and(|s| !state.later.as_ref().is_some_and(|(uid, was)| *uid == d.uid && was == s));
    (asked || (new && !busy)).then(|| Some((d.uid, d.path.clone()?, stamp)))?
}

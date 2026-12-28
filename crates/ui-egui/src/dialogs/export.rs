use super::{
    Align2, Context, CornerRadius, ExportFormat, ExportSetting, ExportSize, FigApp, NodeId, Path, RichText, Sense, Stroke, Tokens, Value,
    export_files, export_jobs, export_layers, exportable_layers, json, regular, save_one, suggested_name, tr, tr_noop, trf, trn, vec2, window,
};

/// A `.fig` Save as result is an export; only native saves report that the document was saved
/// (and when its font record may be incomplete).
pub(crate) fn file_saved(app: &mut FigApp, result: &Value) {
    if result["format"] == "fig" {
        fig_exported(app, result);
    } else if result["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
        // A native save warns only that its font record may be incomplete (#1025).
        app.toast(trf(
            "Saved {name}. Some fonts may be missing from the file's font record: text is bound to font variables in too many mode combinations.",
            &[("name", &result_file_name(result))],
        ));
    } else {
        app.toast(trf("Saved {name}", &[("name", &result_file_name(result))]));
    }
}

fn result_file_name(result: &Value) -> String {
    match result["path"].as_str() {
        Some(p) => Path::new(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
        // A download (#969).
        None => result["name"].as_str().unwrap_or_default().to_owned(),
    }
}

/// The `.fig` result stays an export: native save state is unchanged, and omissions are reported,
/// counted in a toast and listed in the export report (also for the page exports: frames to PDF,
/// prototype as HTML, the animation as GIF).
pub(crate) fn fig_exported(app: &mut FigApp, result: &Value) {
    let file = result_file_name(result);
    let left_out = result["warnings"].as_array().map_or(0, Vec::len);
    app.toast(match left_out {
        0 => trf("Exported {name}", &[("name", &file)]),
        // An animation GIF changes semi-transparent pixels.
        n if result["format"] == "gif" => trn("Exported {name}; {n} kinds of content were changed or left out", n, &[("name", &file)]),
        n => trn("Exported {name}; {n} kinds of content were left out", n, &[("name", &file)]),
    });
    crate::import_report::capture_export(app, &file, result);
}

/// Save the whole file as `.fig`, or a board as `.jam` (`format`); the toast says how much was left
/// out.
fn save_fig(app: &mut FigApp, name: &str, format: &'static str) {
    let filename = format!("{name}.{format}");
    if app.services.downloads() {
        if let Some(mut r) = app.run("file.export", json!({"format": format}))
            && app.download(&filename, &r)
        {
            r["name"] = json!(filename);
            fig_exported(app, &r);
        }
        return;
    }
    app.pick_save(tr("Export"), &filename, &[format], move |app, p| {
        if let Some(r) = app.run("file.export", json!({"format": format, "path": p.to_string_lossy()})) {
            fig_exported(app, &r);
        }
    });
}

/// Save the selected stickies, or the selected table's cells, as a `.csv` file.
fn save_csv(app: &mut FigApp, name: &str, ids: Vec<figcraft_doc::NodeId>) {
    let filename = format!("{name}.csv");
    if app.services.downloads() {
        if let Some(mut r) = app.run("file.export", json!({"format": "csv", "ids": ids}))
            && app.download(&filename, &r)
        {
            r["name"] = json!(filename);
            csv_exported(app, &r);
        }
        return;
    }
    app.pick_save(tr("Export"), &filename, &["csv"], move |app, p| {
        if let Some(r) = app.run("file.export", json!({"format": "csv", "ids": ids, "path": p.to_string_lossy()})) {
            csv_exported(app, &r);
        }
    });
}

/// A CSV export keeps everything; the toast says when the CSV import can't read all of it back,
/// and the export report lists why.
fn csv_exported(app: &mut FigApp, result: &Value) {
    let file = result_file_name(result);
    if result["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
        app.toast(trf("Exported {name}. The CSV import can't read all of it back: see the export report.", &[("name", &file)]));
        crate::import_report::capture_export(app, &file, result);
    } else {
        app.toast(trf("Exported {name}", &[("name", &file)]));
    }
}

/// What the Export dialog was asked to do.
enum ExportChoice {
    /// Every layer with export settings, with those settings.
    Layers,
    /// The layers together as one file.
    Once(ExportSetting),
    /// The layers as PNGs in an app project's folders (`file.exportLayers {layout}`, #1689).
    App(&'static str),
    /// The whole file as `.fig` (experimental).
    Fig,
    /// A board as FigJam's `.jam` (experimental).
    Jam,
    /// A board's selected stickies or table as CSV.
    Csv,
    /// The page's Motion timeline in a format (`motion.export {format}`): json, or webm, a video;
    /// a video of one top-level frame when it names one.
    Motion(&'static str, Option<figcraft_doc::NodeId>),
}

/// The app project layouts the Export dialog offers: `layout`, its row and the files it writes.
const APP_LAYOUTS: [(&str, &str, &str); 3] = [
    ("flutter", tr_noop("Flutter: 1x, 2x and 3x"), tr_noop("name.png, 2.0x/name.png and 3.0x/name.png")),
    ("ios", tr_noop("iOS image set: 1x, 2x and 3x"), tr_noop("name.imageset/ with name.png, name@2x.png, name@3x.png and Contents.json")),
    ("android", tr_noop("Android: mdpi to xxxhdpi"), tr_noop("drawable-mdpi/ to drawable-xxxhdpi/, at 1x, 1.5x, 2x, 3x and 4x")),
];

/// The dialog's content width.
const W: f32 = 320.0;
/// The height of the picture of what is exported.
const PICTURE_H: f32 = 140.0;
/// How long a picture stays before a changed file draws it anew, in seconds.
const PICTURE_REFRESH: f64 = 0.3;
/// The scales offered for images.
const SCALES: [f64; 5] = [0.5, 1.0, 2.0, 3.0, 4.0];
/// How many of the files made with the layers' own settings are named.
const NAMED_FILES: usize = 3;

/// What the dialog exports, worked out each frame.
struct Subject {
    doc: std::sync::Arc<figcraft_doc::Document>,
    /// The file and its revision (the picture is drawn anew when they change).
    revision: (u64, u64),
    /// The selected layers, else the page's: they make one file.
    ids: Vec<NodeId>,
    /// The layers whose own export settings make files, those files' names and the layers' count.
    with_settings: Vec<NodeId>,
    files: Vec<String>,
    layers: usize,
    board: bool,
    animated: bool,
    /// The one selected layer, when it is a top-level frame whose animation plays: a video of it
    /// alone.
    animated_frame: Option<NodeId>,
}

fn subject(app: &FigApp) -> Option<Subject> {
    let sel = app.session.selection();
    let ds = app.session.ds().ok()?;
    let (doc, page) = (ds.doc.clone(), ds.page);
    let animated_frame = match sel[..] {
        [f] if cfg!(not(target_arch = "wasm32")) && figcraft_engine::cmd::animation::gif_frames(&doc, page).contains(&f) => Some(f),
        _ => None,
    };
    let ids = if sel.is_empty() { doc.node(page).map(|p| p.children.clone()).unwrap_or_default() } else { sel.clone() };
    // With nothing selected, every layer on the page that has export settings.
    let with_settings = if sel.is_empty() { exportable_layers(&doc, page) } else { sel };
    let jobs = export_jobs(&doc, &with_settings);
    Some(Subject {
        revision: (ds.uid, ds.revision),
        board: figcraft_engine::board::is_board(&doc),
        animated: !figcraft_doc::anim::motion::animated_nodes(&doc, page).is_empty(),
        layers: jobs.iter().map(|j| j.id).collect::<std::collections::BTreeSet<_>>().len(),
        files: jobs.into_iter().map(|j| j.file).collect(),
        animated_frame,
        with_settings,
        ids,
        doc,
    })
}

/// The Export dialog: a picture of the selection (or the page), its format and size and one button;
/// under them what else this file can be exported as.
pub(super) fn export_dialog(app: &mut FigApp, ctx: &Context) {
    let Some(what) = subject(app) else {
        app.ui.export_preview = false;
        return;
    };
    let mut open = true;
    let mut choice = None;
    // A short window or a larger interface size scrolls the rows rather than cutting them off.
    window(tr("Export"), ctx).open(&mut open).show(ctx, |ui| {
        super::scrolling_body(ui, |ui| {
            ui.set_width(W);
            choice = one_file(app, ui, &what).or(others(app, ui, &what));
        })
    });
    let close = choice.is_some() || !open;
    if let Some(choice) = choice {
        run(app, &what, choice);
    }
    if close {
        app.ui.export_preview = false;
        ctx.data_mut(|d| d.remove::<Picture>(picture_id()));
    }
}

/// Return in the open dialog presses its Export button, before the canvas's shortcuts see the key
/// (it would step into the selected frame). A control of the dialog that has the keyboard keeps it.
pub(super) fn confirm(app: &mut FigApp, ctx: &Context) {
    let in_dialog = |id| ctx.read_response(id).is_some_and(|r| r.layer_id.order != egui::Order::Background);
    if ctx.memory(|m| m.focused()).is_some_and(in_dialog) || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        return;
    }
    if let Some(what) = subject(app).filter(|w| !w.ids.is_empty()) {
        let setting = once(app);
        app.ui.export_preview = false;
        run(app, &what, ExportChoice::Once(setting));
    }
}

/// The format and size chosen in the dialog.
fn once(app: &FigApp) -> ExportSetting {
    let format = app.ui.export_format;
    let value = if format.is_raster() { app.ui.export_scale } else { 1.0 };
    ExportSetting { size: ExportSize::Scale { value }, format, print: app.ui.pdf_print, ..Default::default() }
}

fn run(app: &mut FigApp, what: &Subject, choice: ExportChoice) {
    let (doc, ids) = (&what.doc, &what.ids);
    match choice {
        ExportChoice::Layers => export_layers(app, &what.with_settings, false),
        ExportChoice::Once(s) if !ids.is_empty() => save_one(app, ids, &s, &suggested_name(doc, ids, &s, "Export")),
        ExportChoice::App(layout) if !ids.is_empty() => export_files(app, json!({"ids": ids, "layout": layout})),
        ExportChoice::Once(_) | ExportChoice::App(_) => app.toast(tr("Nothing to export")),
        ExportChoice::Fig => save_fig(app, &doc.name, "fig"),
        ExportChoice::Jam => save_fig(app, &doc.name, "jam"),
        ExportChoice::Csv => {
            let sel = app.session.selection();
            match figcraft_engine::board_table::csv_rows(doc, &sel) {
                Ok(_) => save_csv(app, &doc.name, sel),
                Err(_) => app.toast(tr("Select one table, or stickies, to export as CSV")),
            }
        }
        ExportChoice::Motion(format, node) => crate::menus::export_motion(app, format, node),
    }
}

/// The picture shown, and what it was drawn from.
#[derive(Clone)]
struct Picture {
    ids: Vec<NodeId>,
    /// A JPG is drawn over white.
    opaque: bool,
    revision: (u64, u64),
    at: f64,
    /// The size of the export at 1x.
    size: Option<egui::Vec2>,
    texture: Option<egui::TextureHandle>,
}

fn picture_id() -> egui::Id {
    egui::Id::unique("export_dialog_picture")
}

/// The picture of what is exported, drawn again only when that changes.
fn picture(ui: &egui::Ui, what: &Subject, setting: &ExportSetting) -> Picture {
    let now = ui.input(|i| i.time);
    let opaque = setting.format == ExportFormat::Jpg;
    if let Some(p) = ui.data(|d| d.get_temp::<Picture>(picture_id()))
        && p.ids == what.ids
        && p.opaque == opaque
    {
        if p.revision == what.revision {
            return p;
        }
        if (0.0..PICTURE_REFRESH).contains(&(now - p.at)) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(PICTURE_REFRESH));
            return p;
        }
    }
    // The picture leaves out what the export does (fills hidden from exports).
    let doc = what.doc.for_export();
    let size = figcraft_engine::cmd::file::export_area(&doc, &what.ids, setting).map(|b| vec2(b.width() as f32, b.height() as f32));
    let px = W * ui.ctx().pixels_per_point();
    let texture = crate::assets_panel::export_pixmap(&doc, &what.ids, setting, px).map(|pix| {
        let image = crate::render_worker::screen_image(&pix, doc.color_profile);
        ui.ctx().load_texture("export-dialog", image, egui::TextureOptions::LINEAR)
    });
    let p = Picture { ids: what.ids.clone(), opaque, revision: what.revision, at: now, size, texture };
    ui.data_mut(|d| d.insert_temp(picture_id(), p.clone()));
    p
}

/// The layers as one file: how it looks, its format and size, and the button.
fn one_file(app: &mut FigApp, ui: &mut egui::Ui, what: &Subject) -> Option<ExportChoice> {
    let t = Tokens::get(ui.ctx());
    let setting = once(app);
    let shown = picture(ui, what, &setting);
    let (frame, _) = ui.allocate_exact_size(vec2(W, PICTURE_H), Sense::hover());
    crate::export_panel::paint_preview(ui, frame, shown.texture.as_ref());
    ui.add_space(8.0);
    // What goes into the file, and how many pixels an image has.
    let mut about = trn("{n} layers as one file", what.ids.len(), &[]);
    if let (ExportSize::Scale { value }, Some(size), true) = (&setting.size, shown.size, setting.format.is_raster()) {
        let px = |v: f32| (f64::from(v) * value).round().max(1.0);
        about = format!("{about} · {} × {} px", px(size.x), px(size.y));
    }
    caption(ui, &about);
    ui.add_space(12.0);

    let formats = ExportFormat::ALL;
    let labels = formats.map(ExportFormat::label);
    let active = formats.iter().position(|f| *f == setting.format).unwrap_or(0);
    let picked = field(ui, tr("Format"), |ui| crate::widgets::segmented_text(ui, &labels, active));
    if let Some(f) = picked.and_then(|i| formats.get(i)) {
        app.ui.export_format = *f;
    }
    if setting.format.is_raster() {
        ui.add_space(8.0);
        let labels = SCALES.map(|s| format!("{s}x"));
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let active = SCALES.iter().position(|s| *s == app.ui.export_scale).unwrap_or(1);
        let picked = field(ui, tr("Size"), |ui| crate::widgets::segmented_text(ui, &labels, active));
        if let Some(s) = picked.and_then(|i| SCALES.get(i)) {
            app.ui.export_scale = *s;
        }
    } else if let Some(tip) = crate::export_panel::format_tip(setting.format) {
        ui.add_space(8.0);
        caption(ui, tip);
    }
    if setting.format == ExportFormat::Pdf {
        ui.add_space(8.0);
        caption(ui, tr("PDF print options"));
        if let Some(next) = crate::export_panel::print_options(ui, egui::Id::unique("export_dialog_print"), &app.ui.pdf_print) {
            app.ui.pdf_print = next;
        }
    }
    ui.add_space(14.0);
    let clicked = crate::widgets::button_wide(ui, tr("Export"), W, true, !what.ids.is_empty()).clicked();
    if what.ids.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("Nothing to export")).font(regular(11.0)).color(t.text_secondary));
    }
    clicked.then(|| ExportChoice::Once(once(app)))
}

/// What else can be exported here: the layers' own settings, the page's animation, a board's data
/// and, unfolded on request, app projects and the whole file.
fn others(app: &mut FigApp, ui: &mut egui::Ui, what: &Subject) -> Option<ExportChoice> {
    let mut choice = None;
    if !what.files.is_empty() {
        divider(ui);
        caption(ui, tr("With the layers' export settings"));
        ui.add_space(2.0);
        let t = Tokens::get(ui.ctx());
        for file in what.files.iter().take(NAMED_FILES) {
            let shown = crate::widgets::elide(ui, file, W);
            ui.label(RichText::new(shown).font(regular(11.0)).color(t.text));
        }
        if what.files.len() > NAMED_FILES {
            caption(ui, &trn("and {n} more", what.files.len() - NAMED_FILES, &[]));
        }
        ui.add_space(6.0);
        if crate::widgets::button_wide(ui, &trn("Export {n} layers", what.layers, &[]), W, false, true).clicked() {
            choice = Some(ExportChoice::Layers);
        }
    }
    if what.animated {
        divider(ui);
        caption(ui, tr("This page's animation"));
        ui.add_space(4.0);
        let tip = tr("Every animated layer's keyframes, easing and clips, for developers");
        if row(ui, tr("Motion timeline as JSON"), Some(tip)) {
            choice = Some(ExportChoice::Motion("json", None));
        }
        // The browser version has no video encoder: no row it would refuse.
        let tip = tr("Every frame of the timeline at its frame rate, as a WebM video");
        if cfg!(not(target_arch = "wasm32")) && row(ui, tr("Motion timeline as WebM video"), Some(tip)) {
            choice = Some(ExportChoice::Motion("webm", None));
        }
    }
    if let Some(frame) = what.animated_frame {
        divider(ui);
        caption(ui, tr("The selected frame's animation"));
        ui.add_space(4.0);
        let tip = tr("The selected frame alone, at its own size, every frame of the timeline at its frame rate");
        if row(ui, tr("Selected frame as MP4 video"), Some(tip)) {
            choice = Some(ExportChoice::Motion("mp4", Some(frame)));
        }
        if row(ui, tr("Selected frame as WebM video"), Some(tip)) {
            choice = Some(ExportChoice::Motion("webm", Some(frame)));
        }
    }
    if what.board {
        divider(ui);
        caption(ui, tr("The selection's data"));
        ui.add_space(4.0);
        let tip = tr("The selected table's cells, or a row per selected sticky with its text, colour, author and stamps");
        if row(ui, tr("Stickies or table as CSV"), Some(tip)) {
            choice = Some(ExportChoice::Csv);
        }
        // A board's own file is as usual an export as its picture.
        divider(ui);
        choice = choice.or(whole_file(ui, true));
    }
    divider(ui);
    if crate::widgets::disclosure(ui, tr("More formats"), app.ui.export_more) {
        app.ui.export_more = !app.ui.export_more;
    }
    if app.ui.export_more {
        ui.add_space(6.0);
        caption(ui, &trn("{n} layers as PNGs in an app project's folders", what.ids.len(), &[]));
        ui.add_space(4.0);
        for (layout, label, tip) in APP_LAYOUTS {
            if row(ui, tr(label), Some(tr(tip))) {
                choice = Some(ExportChoice::App(layout));
            }
        }
        if !what.board {
            ui.add_space(10.0);
            choice = choice.or(whole_file(ui, false));
        }
    }
    choice
}

/// The whole file in other apps' formats.
fn whole_file(ui: &mut egui::Ui, board: bool) -> Option<ExportChoice> {
    caption(ui, tr("The whole file"));
    ui.add_space(4.0);
    let mut choice = row(ui, tr(".fig (experimental)"), None).then_some(ExportChoice::Fig);
    // A board also writes the whiteboard's own file, its stickies and shapes as FigJam's.
    if board && row(ui, tr(".jam (experimental)"), None) {
        choice = Some(ExportChoice::Jam);
    }
    caption(
        ui,
        if board {
            tr("Other apps may not open every .jam file exported here.")
        } else {
            tr("Other apps may not open every .fig file exported here.")
        },
    );
    choice
}

fn caption(ui: &mut egui::Ui, s: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(s).font(regular(11.0)).color(t.text_secondary));
}

fn divider(ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(W, 1.0), Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.border));
    ui.add_space(12.0);
}

/// `label` with its control beside it.
fn field<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // Leaves a width that both the formats and the scales divide evenly.
    const LABEL: f32 = 50.0;
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, resp) = ui.allocate_exact_size(vec2(LABEL, crate::widgets::FIELD_H), Sense::hover());
        let shown = crate::widgets::elide(ui, label, LABEL - 6.0);
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, &shown, regular(11.0), t.text_secondary);
        if shown != label {
            resp.on_hover_text(label);
        }
        add(ui)
    })
    .inner
}

/// A row that exports on a click.
fn row(ui: &mut egui::Ui, label: &str, tip: Option<&str>) -> bool {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(W, 28.0), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, CornerRadius::same(crate::theme::CONTROL_RADIUS), t.hover);
    }
    ui.painter().text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, label, regular(12.0), t.text);
    crate::a11y::named_button(&resp, label);
    match tip {
        Some(tip) => resp.on_hover_text(tip).clicked(),
        None => resp.clicked(),
    }
}

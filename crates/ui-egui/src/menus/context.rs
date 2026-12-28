//! The right-click menu of the canvas and the layers list: only the commands that do something to
//! what was clicked, each with its icon.

use egui::Ui;
use figcraft_doc::{Document, Node, NodeId, NodeKind};
use figcraft_engine::cmd::{component, image, view};
use figcraft_engine::components::inside_instance;

use super::{available, invoke, item_with, paste, select_layer_menu, separator, submenu_with};
use crate::FigApp;
use crate::i18n::{self, tr};
use crate::icons::Icon;
use crate::theme::Tokens;

/// One line of the menu.
enum Row {
    Item(String, &'static str),
    /// A submenu: its label, its key in the tree (its icon's too) and its items.
    Sub(&'static str, &'static str, Vec<(String, &'static str)>),
    /// The agent's rows (they act on the right-clicked layers themselves).
    #[cfg(not(target_arch = "wasm32"))]
    Agent,
    Sep,
}

/// The submenus' keys in the menu tree.
const COPY_AS: &str = "Copy as";
const FLIP: &str = "Flip";

/// A vector with more segments than this is offered Split without counting its pieces.
const COUNTED_SEGMENTS: usize = 4_000;

/// Draw the menu for `ids`, opened at `pos` on the screen. Returns whether it is done.
pub(super) fn rows(app: &mut FigApp, ui: &mut Ui, pos: egui::Pos2, ids: &[NodeId], t: &Tokens) -> bool {
    let mut close = select_layer_menu(app, ui, pos, t);
    let rows = if ids.is_empty() { canvas_rows(app) } else { layer_rows(app, ids) };
    // The selection now, not when the menu opened: a collaborator may have deleted it meanwhile.
    // Copy link falls back to the page.
    let selected = !app.session.selection().is_empty();
    let mut last_sep = true;
    for row in rows {
        if matches!(row, Row::Sep) && last_sep {
            continue;
        }
        last_sep = matches!(row, Row::Sep);
        let picked = match row {
            Row::Sep => {
                separator(ui);
                None
            }
            #[cfg(not(target_arch = "wasm32"))]
            Row::Agent => {
                close |= crate::chat::context_menu(app, ui, t, ids);
                None
            }
            Row::Item(label, id) => command_row(app, ui, &label, id, true, t).then_some(id),
            Row::Sub(label, key, items) => submenu_with(ui, key, label, icon(key).and_then(shown_icon), t, |ui| {
                let mut picked = None;
                for (label, id) in &items {
                    if command_row(app, ui, label, id, key != COPY_AS || selected || *id == "edit.copyLink", t) {
                        picked = Some(*id);
                    }
                }
                picked
            }),
        };
        match picked {
            Some("edit.paste") => {
                let p = app.to_page(pos);
                paste(app, None, Some((p.x, p.y)));
            }
            #[cfg(target_os = "macos")]
            Some(EDIT_IMAGE) => crate::photo::open(app),
            Some(id) => invoke(app, id),
            None => continue,
        }
        close = true;
    }
    close
}

/// Opens the image editor (macOS): the window's own mode, not an engine command.
#[cfg(target_os = "macos")]
const EDIT_IMAGE: &str = "photo.open";

fn runs(id: &str) -> bool {
    #[cfg(target_os = "macos")]
    if id == EDIT_IMAGE {
        return true;
    }
    available(id)
}

/// A command's row; one that is switched on shows a check in place of its icon.
fn command_row(app: &FigApp, ui: &mut Ui, label: &str, id: &str, enabled: bool, t: &Tokens) -> bool {
    let enabled = enabled && runs(id);
    let checked = view::checked(&app.session, id).unwrap_or(false);
    item_with(ui, label, icon(id).and_then(shown_icon), crate::shortcuts::shortcut(id).unwrap_or(""), enabled, checked, t)
}

/// `icon` where menus show icons: macOS.
pub(crate) fn shown_icon(icon: Icon) -> Option<Icon> {
    cfg!(target_os = "macos").then_some(icon)
}

/// The menu of the empty canvas (or a ruler guide on it).
fn canvas_rows(app: &FigApp) -> Vec<Row> {
    let item = |label: &str, id| Row::Item(label.to_string(), id);
    let mut rows = Vec::new();
    // A right-clicked ruler guide (selected, with no layers) can be removed.
    if app.session.ds().is_ok_and(|d| d.selected_guide().is_some()) {
        rows.extend([item(tr("Remove guide"), "guide.remove"), Row::Sep]);
    }
    rows.extend([
        item(tr("Paste here"), "edit.paste"),
        Row::Sep,
        item(tr("Select all"), "select.all"),
        item(tr("Unlock all"), "object.unlockAll"),
        Row::Sep,
        item(tr("Show/Hide UI"), "view.toggleUi"),
        item(tr("Zoom to fit"), "view.zoomFit"),
        item(tr("Rulers"), "view.rulers"),
        item(tr("Pixel grid"), "view.pixelGrid"),
    ]);
    rows
}

/// The menu of the layers `ids`. What the commands change is the selection, which is wider than
/// `ids` when one row of several selected was right-clicked, so what is offered is judged on it.
fn layer_rows(app: &FigApp, ids: &[NodeId]) -> Vec<Row> {
    let Ok(doc) = app.session.doc() else { return Vec::new() };
    let mut sel = app.session.selection();
    if sel.is_empty() {
        sel = ids.to_vec();
    }
    let nodes: Vec<&Node> = sel.iter().filter_map(|i| doc.node(*i)).collect();
    let clicked: Vec<&Node> = ids.iter().filter_map(|i| doc.node(*i)).collect();
    let item = |label: &str, id| Row::Item(label.to_string(), id);

    let mut rows = vec![
        item(tr("Copy"), "edit.copy"),
        item(tr("Paste here"), "edit.paste"),
        item(tr("Paste to replace"), "edit.pasteReplace"),
        Row::Sub(
            tr("Copy as"),
            COPY_AS,
            vec![
                (tr("Copy as CSS").into(), "edit.copyAsCss"),
                (tr("Copy as SwiftUI").into(), "edit.copyAsSwiftUi"),
                (tr("Copy as Compose").into(), "edit.copyAsCompose"),
                (tr("Copy as SVG").into(), "edit.copyAsSvg"),
                (tr("Copy as PNG").into(), "edit.copyAsPng"),
                (i18n::command("edit.copyLink", "Copy link to selection").to_string(), "edit.copyLink"),
            ],
        ),
        Row::Sep,
    ];
    let images = !nodes.is_empty() && nodes.iter().all(|n| image::top_image_fill(n).is_some());
    if images {
        if nodes.len() == 1 {
            #[cfg(target_os = "macos")]
            rows.push(item(tr("Edit image"), EDIT_IMAGE));
            rows.push(item(tr("Crop image"), "image.crop"));
            // The app's own editor is the one offered on macOS; the Object menu has both.
            if cfg!(not(target_os = "macos")) && available("image.editInPhotoCraft") {
                rows.push(item(tr("Edit in PhotoCraft"), "image.editInPhotoCraft"));
            }
        }
        rows.extend([item(tr("Vectorize"), "image.vectorize"), Row::Sep]);
    }
    rows.extend([
        item(tr("Bring to front"), "arrange.front"),
        item(tr("Send to back"), "arrange.back"),
        Row::Sep,
        item(tr("Group selection"), "object.group"),
        item(tr("Frame selection"), "object.frameSelection"),
    ]);
    structure_rows(doc, &nodes, &clicked, images, &mut rows);
    rows.push(Row::Sep);
    component_rows(app, doc, ids, &nodes, &clicked, &mut rows);
    rows.extend([Row::Sep, item(tr("Show/Hide"), "object.toggleVisible"), item(tr("Lock/Unlock"), "object.toggleLock")]);
    // Sections in the selection add a contents toggle naming what it will do.
    let sections: Vec<bool> = clicked.iter().filter(|n| matches!(n.kind, NodeKind::Section { .. })).map(|n| n.hides_contents()).collect();
    if !sections.is_empty() {
        let label = if sections.iter().all(|h| *h) { tr("Show section contents") } else { tr("Hide section contents") };
        rows.push(item(label, "section.toggleContents"));
    }
    rows.push(Row::Sub(tr("Flip"), FLIP, vec![(tr("Flip horizontal").into(), "object.flipH"), (tr("Flip vertical").into(), "object.flipV")]));
    rows.push(Row::Sep);
    #[cfg(not(target_arch = "wasm32"))]
    rows.extend([Row::Agent, Row::Sep]);
    rows.push(item(tr("Delete"), "edit.delete"));
    rows
}

/// What the layers can be put in, taken out of or turned into.
fn structure_rows(doc: &Document, nodes: &[&Node], clicked: &[&Node], images: bool, rows: &mut Vec<Row>) {
    let mut add = |on: bool, label: &str, id| {
        if on {
            rows.push(Row::Item(label.to_string(), id));
        }
    };
    let section = |n: &Node| matches!(n.kind, NodeKind::Section { .. });
    // Sections hold what stands on the page (or in a section).
    let on_board = |n: &Node| n.parent.and_then(|p| doc.node(p)).is_some_and(|p| p.is_page() || section(p));
    let holder = |n: &Node| section(n) || n.kind.is_frame_like();
    add(nodes.iter().all(|n| on_board(n) && holder(n)), tr("Wrap in new section"), "object.wrapInSection");
    if !clicked.is_empty() {
        let frames = clicked.iter().all(|n| matches!(n.kind, NodeKind::Frame) && on_board(n));
        add(clicked.iter().all(|n| section(n)), tr("Convert to frame"), "object.convertToFrame");
        add(frames, tr("Convert to section"), "object.convertToSection");
    }
    let ungroups = |n: &Node| section(n) || matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp { .. } | NodeKind::Frame);
    add(nodes.iter().any(|n| ungroups(n)), tr("Ungroup"), "object.ungroup");
    let outline_already = |n: &Node| matches!(n.kind, NodeKind::Vector { .. } | NodeKind::Slice);
    add(!images && (nodes.len() > 1 || !nodes.iter().any(|n| outline_already(n))), tr("Flatten"), "vector.flatten");
    let strokes = |n: &Node| n.has_visible_stroke() || matches!(n.kind, NodeKind::Text(_));
    add(nodes.iter().any(|n| strokes(n)), tr("Outline stroke"), "vector.outlineStroke");
    let splits = |n: &Node| match &n.kind {
        NodeKind::Vector { network } => !inside_instance(doc, n.id) && (network.segments.len() > COUNTED_SEGMENTS || network.islands().len() > 1),
        _ => false,
    };
    add(nodes.iter().any(|n| splits(n)), tr("Split vector"), "vector.split");
    add(true, tr("Use as mask"), "object.mask");
}

/// Auto layout and components.
fn component_rows(app: &FigApp, doc: &Document, ids: &[NodeId], nodes: &[&Node], clicked: &[&Node], rows: &mut Vec<Row>) {
    let mut add = |on: bool, label: &str, id| {
        if on {
            rows.push(Row::Item(label.to_string(), id));
        }
    };
    let instance = |n: &Node| matches!(n.kind, NodeKind::Instance { .. });
    let lays_out = |n: &Node| n.layout.is_some() && !instance(n) && !inside_instance(doc, n.id);
    add(true, tr("Add auto layout"), "layout.add");
    let nested = nodes.iter().any(|n| doc.subtree(n.id).iter().any(|i| doc.node(*i).is_some_and(lays_out)));
    add(nested, tr("Remove all auto layout"), "layout.removeAll");
    // An instance's actions reach its main component, and a component or component set has nothing
    // to create (#892).
    if clicked.iter().all(|n| instance(n)) {
        add(true, tr("Go to main component"), "component.goToMain");
    } else {
        add(component::can_create(doc, ids), tr("Create component"), "component.create");
    }
    // Two or more main components combine into a component set.
    let combine = component::can_combine_variants(doc, &app.session.selection());
    add(combine, &i18n::command("component.combineVariants", "Combine as variants"), "component.combineVariants");
    add(nodes.iter().any(|n| instance(n) && !inside_instance(doc, n.id)), tr("Detach instance"), "component.detach");
}

/// The icon of a command or submenu; every row the menu can show has one.
fn icon(id: &str) -> Option<Icon> {
    Some(match id {
        #[cfg(target_os = "macos")]
        EDIT_IMAGE => Icon::Adjust,
        COPY_AS | "edit.copyAsCss" | "edit.copyAsSwiftUi" | "edit.copyAsCompose" => Icon::Code,
        FLIP | "object.flipH" => Icon::FlipH,
        "object.flipV" => Icon::FlipV,
        "edit.copy" => Icon::Copy,
        "edit.copyAsSvg" => Icon::Vector,
        "edit.copyAsPng" => Icon::Image,
        "edit.copyLink" => Icon::Link,
        "edit.paste" => Icon::Paste,
        "edit.pasteReplace" => Icon::Swap,
        "edit.delete" | "guide.remove" => Icon::Trash,
        "image.crop" => Icon::Crop,
        "image.editInPhotoCraft" => Icon::PopOut,
        "image.vectorize" => Icon::Pen,
        "arrange.front" => Icon::ToFront,
        "arrange.back" => Icon::ToBack,
        "object.group" => Icon::Group,
        "object.ungroup" => Icon::Slot,
        "object.frameSelection" | "object.convertToFrame" => Icon::Frame,
        "object.wrapInSection" | "object.convertToSection" => Icon::Section,
        "vector.flatten" => Icon::Union,
        "vector.outlineStroke" => Icon::StrokeIcon,
        "vector.split" => Icon::Cut,
        "object.mask" => Icon::Mask,
        "layout.add" => Icon::AutoLayout,
        "layout.removeAll" => Icon::Section2,
        "component.create" | "component.goToMain" => Icon::Component,
        "component.combineVariants" => Icon::ComponentSet,
        "component.detach" => Icon::Detach,
        "object.toggleVisible" => Icon::Eye,
        "section.toggleContents" => Icon::EyeOff,
        "object.toggleLock" => Icon::Lock,
        "object.unlockAll" => Icon::Unlock,
        "select.all" => Icon::ClipContent,
        "view.toggleUi" => Icon::Panels,
        "view.zoomFit" => Icon::FitContents,
        "view.rulers" => Icon::Measure,
        "view.pixelGrid" => Icon::Grid,
        _ => return None,
    })
}

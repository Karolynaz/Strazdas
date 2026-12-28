//! Cloud storage on macOS: the section at the top of the Connections tab, the files of the
//! connected folder on Home, and files whose contents are still only online.
//!
//! The engine does the work ([`figcraft_engine::cloud`]); here it runs on threads of its own, since
//! a synced folder can wait for the network or for macOS to ask the person, and the answers are
//! taken in as each frame begins ([`tick`]).

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Align2, CornerRadius, Margin, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use figcraft_engine::cloud::{self, Connection, Copied, FOLDER, Listing, MAX_LISTED, Service};
use figcraft_engine::file_access;
use serde_json::json;

use crate::chat::{caption, inset, section};
use crate::home_recents::{Menu, Recents, Sort, View};
use crate::i18n::{tr, trf, trn};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::{FigApp, a11y, widgets};

/// How often what is on this Mac, and the folder's files, are looked at again while they show
/// (seconds).
const LOOK_EVERY: f64 = 5.0;
/// The home section's key among the kept views.
const VIEW: &str = "cloud";

/// A synced folder a service keeps here: what `cloud.connect` takes, and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    id: String,
    service: Service,
    name: String,
    /// The synced folder: the connection inside it is this one's.
    root: String,
}

/// What a background thread found or did.
enum Done {
    /// The services here, and whether the folder asked about is there.
    Looked(Vec<Found>, Option<(String, bool)>),
    Connected(String, Result<Connection, String>),
    Listed(String, Result<Listing, String>),
    /// Which files of those a new connection may copy are there.
    Offered(Vec<String>),
    Copied(Copied),
    Downloaded(String, Result<(), String>),
}

/// What follows once a file is on this Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    Open,
    /// Read again into the tabs that show it (`file.refresh`).
    Refresh,
    /// The tab with this uid goes back to it.
    Revert(u64),
}

/// The window's cloud storage state.
#[derive(Default)]
pub struct State {
    channel: Option<(Sender<Done>, Receiver<Done>)>,
    /// The services found here (`None`: not looked yet).
    places: Option<Vec<Found>>,
    /// The connected folder and whether it was there when last looked at.
    folder: Option<(String, bool)>,
    looking: bool,
    looked: f64,
    /// The service being connected.
    connecting: Option<String>,
    error: Option<String>,
    /// Files a new connection offers to copy, and whether they are being copied.
    offer: Vec<String>,
    copying: bool,
    /// The connected folder's files as last listed.
    listing: Option<(String, Result<Listing, String>)>,
    listing_now: bool,
    listed: f64,
    recents: Recents,
    downloads: Vec<(String, Vec<Then>)>,
}

/// What the person asked for in the section.
pub(crate) enum Act {
    Connect(String),
    Disconnect,
    Get(&'static str),
    Copy,
    KeepWhereTheyAre,
}

/// Run `work` on a thread of its own, within the roots this window is confined to; `Done` arrives
/// at a later frame's [`tick`]. False when no thread could start.
fn spawn(app: &mut FigApp, work: impl FnOnce() -> Done + Send + 'static) -> bool {
    let roots = file_access::current().or_else(|| app.automation_roots.clone());
    let (ctx, window) = (app.ui_context.clone(), crate::windows::viewport(app.windows.current));
    let tx = app.ui.cloud.channel.get_or_insert_with(channel).0.clone();
    let started = std::thread::Builder::new().name("figcraft-cloud".into()).spawn(move || {
        let _ = tx.send(file_access::confined(roots.as_ref(), work));
        if let Some(ctx) = ctx {
            ctx.request_repaint_of(window);
        }
    });
    if let Err(e) = &started {
        log::warn!("cloud storage: {e}");
    }
    started.is_ok()
}

/// Before the frame's dialogs: take in what the threads found, and look again when due.
pub(crate) fn tick(app: &mut FigApp) {
    let done: Vec<Done> = app.ui.cloud.channel.as_ref().map(|(_, rx)| rx.try_iter().collect()).unwrap_or_default();
    for d in done {
        take(app, d);
    }
    for path in std::mem::take(&mut app.session.restore.online_only) {
        fetch(app, &path, Then::Open);
    }
    let connected = app.session.prefs.cloud.as_ref().map(|c| c.folder.clone());
    if app.ui.cloud.folder.as_ref().map(|(f, _)| f) != connected.as_ref() {
        // Connected or let go by a command: look at once.
        app.ui.cloud.folder = None;
        app.ui.cloud.listing = None;
    }
    let shown = app.ui.home || !app.has_files() || app.ui.left_tab == crate::LeftTab::Connections;
    let now = app.now_secs();
    let state = &app.ui.cloud;
    let first = connected.is_some() && state.folder.is_none();
    if !state.looking && (first || (shown && (state.places.is_none() || now - state.looked >= LOOK_EVERY))) {
        look(app, connected, now);
    }
}

fn look(app: &mut FigApp, folder: Option<String>, now: f64) {
    let Some(home) = app.session.cloud_home.clone() else { return };
    app.ui.cloud.looked = now;
    app.ui.cloud.looking = spawn(app, move || {
        let places = cloud::places(&home);
        let found = places
            .iter()
            .zip(cloud::names(&places))
            .map(|(p, name)| Found { id: p.id(), service: p.service, name, root: p.root.to_string_lossy().into_owned() })
            .collect();
        Done::Looked(found, folder.map(|f| (f.clone(), file_access::is_dir(&f))))
    });
}

fn take(app: &mut FigApp, done: Done) {
    match done {
        Done::Looked(places, folder) => {
            let state = &mut app.ui.cloud;
            state.looking = false;
            state.places = Some(places);
            state.folder = folder;
        }
        Done::Connected(id, Ok(c)) => {
            app.ui.cloud.connecting = None;
            let folder = c.folder.clone();
            if app.run("cloud.connect", json!({"service": id, "folder": folder})).is_some() {
                app.ui.cloud.error = None;
                app.ui.cloud.folder = Some((folder.clone(), true));
                let files = cloud::copy_candidates(&app.session, &folder);
                spawn(app, move || Done::Offered(files.into_iter().filter(|f| file_access::exists(f)).collect()));
            }
        }
        Done::Connected(_, Err(why)) => {
            app.ui.cloud.connecting = None;
            app.ui.cloud.error = Some(why);
        }
        Done::Offered(files) => app.ui.cloud.offer = files,
        Done::Listed(folder, files) => {
            app.ui.cloud.listing_now = false;
            app.ui.cloud.listing = Some((folder, files));
        }
        Done::Copied(copied) => {
            app.ui.cloud.copying = false;
            app.ui.cloud.offer.clear();
            app.ui.cloud.listed = f64::NEG_INFINITY;
            match copied.failed.first() {
                None => app.toast(trf("Files copied to Strazdas files: {n}", &[("n", &copied.copies.len())])),
                Some((path, why)) => {
                    log::warn!("cloud storage: {path}: {why}");
                    app.show_error(trf("Files that couldn't be copied: {n}. {why}", &[("n", &copied.failed.len()), ("why", why)]));
                }
            }
        }
        Done::Downloaded(path, result) => downloaded(app, &path, result),
    }
}

/// Where Save as starts for the file in front: the connected folder, or the folder in it the file
/// is in already. `None` without one, or while it isn't there.
pub(crate) fn save_folder(app: &FigApp) -> Option<std::path::PathBuf> {
    let c = app.session.prefs.cloud.as_ref()?;
    if app.ui.cloud.folder.as_ref().is_some_and(|(f, there)| *f == c.folder && !there) {
        return None;
    }
    let own = app.session.ds().ok().and_then(|d| d.path.as_deref()).filter(|p| cloud::within(&c.folder, p));
    own.and_then(|p| Path::new(p).parent()).or(Some(Path::new(&c.folder))).map(Path::to_path_buf)
}

// Files that are only online so far.

/// Open `path` once its contents are here, when they aren't yet; false when it can be read now.
pub(crate) fn open_when_here(app: &mut FigApp, path: &str) -> bool {
    let online = cloud::online_only(path);
    if online {
        fetch(app, path, Then::Open);
    }
    online
}

/// Have the service put `path` on this Mac, away from the interface's thread, then do `then`.
pub(crate) fn fetch(app: &mut FigApp, path: &str, then: Then) {
    if let Some((_, waiting)) = app.ui.cloud.downloads.iter_mut().find(|(p, _)| p == path) {
        if !waiting.contains(&then) {
            waiting.push(then);
        }
        return;
    }
    if then != Then::Refresh {
        app.toast(trf("Downloading {name}…", &[("name", &file_name(path))]));
    }
    let wanted = path.to_string();
    if spawn(app, move || {
        let result = cloud::download(Path::new(&wanted)).map_err(|e| e.to_string());
        Done::Downloaded(wanted, result)
    }) {
        app.ui.cloud.downloads.push((path.to_string(), vec![then]));
    }
}

fn downloaded(app: &mut FigApp, path: &str, result: Result<(), String>) {
    let at = app.ui.cloud.downloads.iter().position(|(p, _)| p == path);
    let waiting = at.map(|i| app.ui.cloud.downloads.swap_remove(i).1).unwrap_or_default();
    if let Err(why) = result {
        log::warn!("cloud storage: {path}: {why}");
        // A refresh is tried again when the file or the tab next changes.
        if waiting.iter().any(|t| *t != Then::Refresh) {
            app.show_error(trf("{name} couldn't be downloaded: {why}", &[("name", &file_name(path)), ("why", &why)]));
        }
        return;
    }
    for then in waiting {
        match then {
            Then::Open => app.ui.pending_opens.push(crate::pending_open::PendingOpen {
                label: file_name(path),
                params: json!({"path": path}),
                command: "file.open",
                target: None,
                read: None,
                opened: None,
            }),
            Then::Refresh => {
                app.run("file.refresh", json!({"automatic": true}));
            }
            // The command acts on the tab in front; the person may have gone to another meanwhile.
            Then::Revert(uid) => {
                if let Some(i) = app.session.docs.iter().position(|d| d.uid == uid) {
                    let front = std::mem::replace(&mut app.session.active, i);
                    app.run("file.revert", json!({}));
                    app.session.active = front;
                }
            }
        }
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

// The section in the Connections tab.

/// Draw the section.
pub(crate) fn storage(state: &mut State, connection: Option<&Connection>, ui: &mut Ui) -> Option<Act> {
    let t = Tokens::get(ui.ctx());
    section(ui, &t, tr("Cloud storage"));
    caption(
        ui,
        &t,
        tr(
            "Keeps your files, with their version history, in a \"Strazdas files\" folder. Connect the same service on another Mac to find them there.",
        ),
    );
    services(state, connection, ui, &t)
}

/// The connected folder wasn't there when last looked at.
fn missing(state: &State) -> bool {
    state.folder.as_ref().is_some_and(|(_, there)| !there)
}

/// A row that opens what is under it: `title` with `detail` at its end.
pub(crate) fn disclosure(ui: &mut Ui, t: &Tokens, title: &str, detail: &str, open: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    a11y::disclosure(&resp, &if detail.is_empty() { title.to_string() } else { format!("{title}, {detail}") }, open);
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.hover);
    }
    // Painted, not laid out: a label would take the click.
    let (rtl, room) = (widgets::rtl(ui), rect.shrink2(vec2(widgets::PAD, 0.0)));
    let at = |x: f32| pos2(widgets::flip_x(rtl, rect, x), rect.center().y);
    let (start, end) = if rtl { (Align2::RIGHT_CENTER, Align2::LEFT_CENTER) } else { (Align2::LEFT_CENTER, Align2::RIGHT_CENTER) };
    let mark = if open { Icon::Chevron } else { Icon::ChevronRight };
    icons::paint(ui.painter(), Rect::from_center_size(at(room.min.x + 6.0), vec2(12.0, 12.0)), mark, t.icon_secondary);
    let words = ui.painter().layout_no_wrap(title.to_string(), semibold(11.5), t.text).size().x.min(room.width() * 0.6);
    let detail = widgets::elide_font(ui, detail, (room.width() - words - 28.0).max(0.0), regular(10.5));
    let ends = ui.painter().text(at(room.max.x), end, detail, regular(10.5), t.text_secondary);
    let shown = widgets::elide_font(ui, title, (room.width() - ends.width() - 28.0).max(40.0), semibold(11.5));
    ui.painter().text(at(room.min.x + 20.0), start, shown, semibold(11.5), t.text);
    a11y::ring_around(ui, rect, &resp);
    resp.clicked()
}

/// A row for each service, one for each account of one that has several.
fn services(state: &mut State, connection: Option<&Connection>, ui: &mut Ui, t: &Tokens) -> Option<Act> {
    let mut act = None;
    let Some(places) = state.places.clone() else {
        inset(ui, |ui| ui.spinner());
        ui.add_space(8.0);
        return None;
    };
    let in_use = |p: &Found| connection.is_some_and(|c| c.service == p.service && cloud::within(&p.root, &c.folder));
    // The service signed out or its app went: the connection still says so, and can be let go.
    if let Some(c) = connection.filter(|_| !places.iter().any(in_use)) {
        card(ui, t, &c.name, |ui| {
            gone(ui, t);
            disconnect(ui, &c.name, &mut act);
        });
    }
    for service in Service::ALL {
        let mut here = places.iter().filter(|p| p.service == service).peekable();
        if here.peek().is_none() && connection.is_none_or(|c| c.service != service) {
            match service.download_page() {
                Some(page) => row(ui, t, service.name(), (tr("Not installed"), t.text_secondary), |ui| {
                    let get = widgets::button(ui, tr("Get"), false, true);
                    a11y::link(&get, &trf("Get {name}", &[("name", &service.name())]));
                    if get.clicked() {
                        act = Some(Act::Get(page));
                    }
                }),
                None => card(ui, t, service.name(), |ui| line(ui, tr("Turn on iCloud Drive in System Settings"), t.text_secondary)),
            }
        }
        for p in here {
            let on = in_use(p);
            let connect = |ui: &mut Ui, act: &mut Option<Act>| {
                let connect = widgets::button(ui, tr("Connect"), connection.is_none(), state.connecting.is_none());
                a11y::named_button(&connect, &trf("Connect {name}", &[("name", &p.name)]));
                if connect.clicked() {
                    *act = Some(Act::Connect(p.id.clone()));
                }
            };
            if state.connecting.as_ref() == Some(&p.id) {
                row(ui, t, &p.name, (tr("Connecting… macOS may ask for access."), t.text_secondary), |ui| {
                    ui.spinner();
                });
            } else if on && missing(state) {
                card(ui, t, &p.name, |ui| {
                    gone(ui, t);
                    ui.horizontal(|ui| {
                        connect(ui, &mut act);
                        disconnect(ui, &p.name, &mut act);
                    });
                });
            } else if on {
                row(ui, t, &p.name, (&format!("✓ {}", tr("Connected")), t.success), |ui| disconnect(ui, &p.name, &mut act));
            } else {
                row(ui, t, &p.name, (tr("On this Mac"), t.text_secondary), |ui| connect(ui, &mut act));
            }
            if on && !state.offer.is_empty() {
                card(ui, t, &trf("Copy your files ({n}) into Strazdas files?", &[("n", &state.offer.len())]), |ui| {
                    line(ui, tr("Your open and recent files. The originals stay where they are."), t.text_secondary);
                    ui.horizontal(|ui| {
                        if state.copying {
                            ui.spinner();
                            return;
                        }
                        if widgets::button(ui, tr("Copy"), true, true).clicked() {
                            act = Some(Act::Copy);
                        }
                        if widgets::button(ui, tr("Not now"), false, true).clicked() {
                            act = Some(Act::KeepWhereTheyAre);
                        }
                    });
                });
            }
        }
    }
    if let Some(e) = &state.error {
        inset(ui, |ui| {
            a11y::announce(&ui.label(RichText::new(e.as_str()).font(regular(10.5)).color(t.danger)), e);
        });
        ui.add_space(6.0);
    }
    act
}

fn gone(ui: &mut Ui, t: &Tokens) {
    line(ui, tr("Folder not found. Files are saved as usual until it is back."), t.danger);
}

fn disconnect(ui: &mut Ui, name: &str, act: &mut Option<Act>) {
    let resp = widgets::button(ui, tr("Disconnect"), false, true);
    a11y::named_button(&resp, &trf("Disconnect {name}", &[("name", &name)]));
    if resp.on_hover_text(tr("The files stay where they are")).clicked() {
        *act = Some(Act::Disconnect);
    }
}

fn line(ui: &mut Ui, text: &str, color: egui::Color32) {
    ui.label(RichText::new(text).font(regular(10.5)).color(color));
}

/// A bordered card named `title`, holding its own controls.
fn card(ui: &mut Ui, t: &Tokens, title: &str, add: impl FnOnce(&mut Ui)) {
    inset(ui, |ui| {
        egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).font(semibold(12.0)).color(t.text));
                add(ui);
            },
        );
    });
    ui.add_space(6.0);
}

/// A [`card`] of one row: `title` over its `state`, and the control `add` puts at the end.
fn row(ui: &mut Ui, t: &Tokens, title: &str, (state, ink): (&str, egui::Color32), add: impl FnOnce(&mut Ui)) {
    /// The room for the control.
    const END: f32 = 88.0;
    inset(ui, |ui| {
        let frame = egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(CornerRadius::same(8));
        frame.inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let words = (ui.available_width() - END).max(60.0);
                ui.vertical(|ui| {
                    ui.set_width(words);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(title).font(semibold(12.0)).color(t.text));
                    line(ui, state, ink);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
            });
        });
    });
    ui.add_space(2.0);
}

/// Do what was asked in the section.
pub(crate) fn dispatch(app: &mut FigApp, ctx: &egui::Context, act: Option<Act>) {
    match act {
        Some(Act::Connect(id)) => {
            let Some(home) = app.session.cloud_home.clone() else { return };
            app.ui.cloud.error = None;
            app.ui.cloud.offer.clear();
            let wanted = id.clone();
            if spawn(app, move || {
                let made = cloud::connect(&home, &wanted).map_err(|e| e.to_string());
                Done::Connected(wanted, made)
            }) {
                app.ui.cloud.connecting = Some(id);
            }
        }
        Some(Act::Disconnect) => {
            app.run("cloud.disconnect", json!({}));
            app.ui.cloud.offer.clear();
        }
        Some(Act::Get(page)) => ctx.open_url(egui::OpenUrl::new_tab(page)),
        Some(Act::Copy) => {
            let Some(folder) = app.session.prefs.cloud.as_ref().map(|c| c.folder.clone()) else { return };
            let files = app.ui.cloud.offer.clone();
            app.ui.cloud.copying = spawn(app, move || Done::Copied(cloud::copy_into(Path::new(&folder), &files)));
        }
        Some(Act::KeepWhereTheyAre) => app.ui.cloud.offer.clear(),
        None => {}
    }
}

// The folder on Home.

/// The connected folder's files, with a `query` (lower case) those that have it in their path and
/// aren't open or among the recent files. How many are shown.
pub(crate) fn home(app: &mut FigApp, ui: &mut Ui, t: &Tokens, query: &str) -> usize {
    let searching = !query.is_empty();
    let Some(c) = app.session.prefs.cloud.clone() else { return 0 };
    let now = app.now_secs();
    if !app.ui.cloud.listing_now && (app.ui.cloud.listing.is_none() || now - app.ui.cloud.listed >= LOOK_EVERY) {
        app.ui.cloud.listed = now;
        let folder = c.folder.clone();
        app.ui.cloud.listing_now = spawn(app, move || {
            let files = cloud::files(Path::new(&folder), MAX_LISTED).map_err(|e| e.to_string());
            Done::Listed(folder, files)
        });
    }
    if !searching {
        ui.label(RichText::new(FOLDER).font(semibold(18.0)).color(t.text));
        ui.add_space(4.0);
        ui.label(RichText::new(&c.name).font(regular(12.0)).color(t.text_secondary));
        // A file another computer adds shows up while this is on screen.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(LOOK_EVERY));
    }
    let listing = match &app.ui.cloud.listing {
        Some((folder, Ok(listing))) if *folder == c.folder => listing,
        _ if searching => return 0,
        Some((folder, Err(_))) if *folder == c.folder => {
            ui.add_space(24.0);
            widgets::label(ui, tr("Folder not found. Files are saved as usual until it is back."), t.text_secondary);
            return 0;
        }
        _ => {
            ui.add_space(24.0);
            ui.spinner();
            return 0;
        }
    };
    let more = listing.more;
    let mut paths: Vec<String> =
        listing.files.iter().map(|f| f.path.clone()).filter(|p| file_access::allowed(p, file_access::Access::Read)).collect();
    if searching {
        let known = |p: &String| app.session.prefs.recent_files.contains(p) || app.session.docs.iter().any(|d| d.path.as_ref() == Some(p));
        paths.retain(|p| p.get(c.folder.len()..).unwrap_or(p).to_lowercase().contains(query) && !known(p));
        if paths.is_empty() {
            return 0;
        }
    }
    if paths.is_empty() {
        ui.add_space(24.0);
        ui.label(RichText::new(tr("No files here yet")).font(semibold(13.0)).color(t.text));
        ui.add_space(6.0);
        widgets::label(
            ui,
            tr("Files you save from now on start in this folder. Those from your other Macs show here once they sync."),
            t.text_secondary,
        );
        return 0;
    }
    let time = ui.input(|i| i.time);
    let reduce_motion = app.reduce_motion();
    let (view, sort) = (View::of_section(&app.session.prefs, VIEW), Sort::of(&app.session.prefs));
    let state = &mut app.ui.cloud.recents;
    state.refresh(ui.ctx(), &paths, time);
    let files = crate::home_recents::sorted(state.shown(&paths), sort);
    let with_created = files.iter().any(|f| f.stat.is_some_and(|s| s.created.is_some()));
    let count = trn("{n} files", files.len(), &[]);
    let title = if searching { FOLDER } else { count.as_str() };
    let mut action = crate::home_recents::toolbar(ui, t, title, view, sort, with_created).0;
    ui.add_space(16.0);
    let menu = Menu { projects: &app.session.projects, library: false, recent: false };
    let clock = figcraft_engine::cmd::comment::now_secs();
    let chosen = match view {
        View::Grid => crate::home_recents::grid(ui, t, state, &files, clock, time, reduce_motion, &menu),
        View::List => crate::home_recents::list(ui, t, state, &files, clock, sort, with_created, &menu),
    };
    action = action.or(chosen);
    if more && !searching {
        ui.add_space(12.0);
        widgets::label(ui, &trf("The newest {n} files are shown. Use Open file for the others.", &[("n", &files.len())]), t.text_secondary);
    }
    let shown = files.len();
    if let Some(action) = action {
        crate::home_recents::apply(app, action, VIEW);
    }
    shown
}

//! The Connections tab's cloud section, the connected folder on Home, where Save as starts and the
//! question about a file saved elsewhere, drawn headless over temporary home folders.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use figcraft_engine::Session;
use figcraft_engine::cloud::FOLDER;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::{DialogFuture, LeftTab, Services};

/// What screen readers are told of the nodes with `role`: their text and place.
fn nodes_in(out: &egui::FullOutput, role: Role) -> Vec<(String, egui::Rect)> {
    let update = out.platform_output.accesskit_update.as_ref().expect("an AccessKit update");
    let nodes = update.nodes.iter().filter(|(_, n)| n.role() == role);
    nodes
        .filter_map(|(_, n)| {
            let b = n.bounds()?;
            let rect = egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32));
            Some((n.label().or(n.value())?.to_string(), rect))
        })
        .collect()
}

struct Home(PathBuf);

impl Home {
    fn new(folders: &[&str]) -> Home {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("figcraft-cloud-ui-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for folder in folders {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        Home(dir)
    }

    fn folder(&self) -> PathBuf {
        self.0.join("Library/CloudStorage/Dropbox").join(FOLDER)
    }

    /// The Connections tab over this home, with a file open.
    fn connections(&self) -> Ui {
        let mut s = Session::new();
        s.cloud_home = Some(self.0.clone());
        let mut u = Ui::new(s);
        u.app.ui.left_tab = LeftTab::Connections;
        // No model, and no looking for installed programs: only their cards matter here.
        u.app.chat.ensure_loaded(None);
        u.ctx.enable_accesskit();
        u
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Draw until `done` (what the threads found is taken in a frame later), or fail.
fn until(u: &mut Ui, what: &str, mut done: impl FnMut(&mut Ui) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(u) {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn button(u: &mut Ui, name: &str) -> Option<egui::Rect> {
    let out = u.frame_output(vec![]);
    [Role::Button, Role::Link].into_iter().flat_map(|role| nodes_in(&out, role)).find(|(l, _)| l == name).map(|(_, r)| r)
}

fn click(u: &mut Ui, name: &str) {
    until(u, name, |u| button(u, name).is_some());
    let at = button(u, name).unwrap().center();
    u.button(at, true);
    u.button(at, false);
}

#[test]
fn connecting_from_the_panel_makes_the_folder_and_disconnecting_keeps_it() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut u = home.connections();
    until(&mut u, "the services", |u| button(u, "Connect Dropbox").is_some());
    assert!(button(&mut u, "Get Google Drive").is_some(), "a service that isn't installed can be got");
    assert!(!home.folder().exists(), "looking makes nothing");
    click(&mut u, "Connect Dropbox");
    until(&mut u, "the connection", |u| {
        u.frame(vec![]);
        u.app.session.prefs.cloud.is_some()
    });
    assert!(home.folder().is_dir());
    std::fs::write(home.folder().join("kept.figcraft"), b"x").unwrap();
    click(&mut u, "Disconnect Dropbox");
    u.frame(vec![]);
    assert!(u.app.session.prefs.cloud.is_none() && home.folder().join("kept.figcraft").is_file());
}

#[test]
fn claude_and_codex_come_first_and_the_rest_under_more() {
    let home = Home::new(&[]);
    let mut u = home.connections();
    // Tall enough for every card at once.
    u.screen = egui::vec2(1440.0, 2400.0);
    let labels = |u: &mut Ui| -> Vec<(String, f32)> {
        let out = u.frame_output(vec![]);
        [Role::Label, Role::Button].into_iter().flat_map(|role| nodes_in(&out, role)).map(|(l, r)| (l, r.min.y)).collect()
    };
    let at = |list: &[(String, f32)], name: &str| list.iter().find(|(l, _)| l == name).map(|(_, y)| *y);
    until(&mut u, "the services", |u| at(&labels(u), "Dropbox").is_some());
    let closed = labels(&mut u);
    let (storage, claude, codex) = (at(&closed, "Dropbox").unwrap(), at(&closed, "Claude Code").unwrap(), at(&closed, "Codex").unwrap());
    assert!(storage < claude && claude < codex, "cloud storage, then Claude and Codex");
    for name in ["OpenCode", "OpenRouter", "DeepSeek", "Ollama"] {
        assert!(at(&closed, name).is_none(), "{name} waits under More");
    }
    click(&mut u, "More, API keys, OpenCode, local models");
    let open = labels(&mut u);
    for name in figcraft_agent::SUBSCRIPTIONS.iter().map(|s| s.name).chain(figcraft_agent::PRESETS.iter().map(|p| p.name)) {
        assert!(at(&open, name).is_some_and(|y| y >= claude), "{name} can still be connected");
    }
}

#[test]
fn the_agent_gets_a_tab_of_its_own_once_an_ai_is_connected() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut u = home.connections();
    let tab = |u: &mut Ui, name: &str| nodes_in(&u.frame_output(vec![]), Role::Tab).into_iter().any(|(l, _)| l == name);
    until(&mut u, "the services", |u| button(u, "Connect Dropbox").is_some());
    assert!(tab(&mut u, "Connections") && !tab(&mut u, "Agent"));
    assert!(button(&mut u, "Send").is_none(), "nothing to write to yet");
    // Asked for from the canvas's menu before that, it leads to where one is connected.
    u.app.ui.left_tab = LeftTab::File;
    crate::chat::ask(&mut u.app, Some("Make a card"));
    assert_eq!(u.app.ui.left_tab, LeftTab::Connections);
    let claude = figcraft_agent::SUBSCRIPTIONS.iter().find(|s| s.name == "Claude Code").unwrap();
    u.app.chat.connect(figcraft_agent::Provider::from_cli(claude));
    u.frame(vec![]);
    assert!(tab(&mut u, "Agent") && tab(&mut u, "Connections"));
    u.app.ui.left_tab = LeftTab::Agent;
    assert!(button(&mut u, "Send").is_some());
    assert!(button(&mut u, "Connect Dropbox").is_none(), "the conversation has the panel to itself");
}

/// Records the folder each save dialog starts in.
struct Dialogs(Arc<Mutex<Vec<Option<PathBuf>>>>);

impl Services for Dialogs {
    fn pick_save(&mut self, _: &str, _: &str, _: &[&str]) -> DialogFuture {
        self.0.lock().unwrap().push(None);
        Box::pin(std::future::ready(None))
    }
    fn pick_save_in(&mut self, _: &str, _: &str, _: &[&str], dir: &Path) -> DialogFuture {
        self.0.lock().unwrap().push(Some(dir.to_path_buf()));
        Box::pin(std::future::ready(None))
    }
}

#[test]
fn saving_starts_in_the_connected_folder_until_it_is_gone() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut u = home.connections();
    let log = Arc::new(Mutex::new(Vec::new()));
    u.app.services = Box::new(Dialogs(log.clone()));
    let save = |u: &mut Ui| {
        u.app.save();
        u.frame(vec![]);
        log.lock().unwrap().pop().expect("a dialog")
    };
    assert_eq!(save(&mut u), None);
    u.app.run("cloud.connect", json!({"service": "dropbox"})).unwrap();
    assert_eq!(save(&mut u), Some(home.folder()));
    // The service signed out while the app was closed: its folder went, the connection stays.
    std::fs::remove_dir_all(home.0.join("Library/CloudStorage/Dropbox")).unwrap();
    u.app.ui.cloud = Default::default();
    until(&mut u, "the disconnect offer", |u| button(u, "Disconnect Dropbox").is_some());
    let out = u.frame_output(vec![]);
    assert!(nodes_in(&out, Role::Label).iter().any(|(l, _)| l.starts_with("Folder not found")));
    assert_eq!(save(&mut u), None);
}

#[test]
fn home_lists_the_connected_folders_files_and_opens_them() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut u = home.connections();
    u.app.run("cloud.connect", json!({"service": "dropbox"})).unwrap();
    let sub = home.folder().join("Client");
    std::fs::create_dir_all(&sub).unwrap();
    // Saved by another Mac: this one never had it open.
    let mut other = Session::new();
    other.execute("file.save", &json!({"path": text(&sub.join("Shop.figcraft"))})).unwrap();
    u.app.ui.home = true;
    u.app.ui.home_view.section = crate::home::Section::Cloud;
    let card = |u: &mut Ui| {
        let out = u.frame_output(vec![]);
        nodes_in(&out, Role::Button).into_iter().find(|(l, _)| l.starts_with("Shop")).map(|(_, r)| r.center())
    };
    until(&mut u, "the file", |u| card(u).is_some());
    let at = card(&mut u).unwrap();
    for _ in 0..2 {
        u.button(at, true);
        u.button(at, false);
    }
    assert_eq!(u.app.session.ds().unwrap().path, Some(text(&sub.join("Shop.figcraft"))));
}

/// The app with unsaved edits on a file another Mac saved since, and the file.
fn conflict(home: &Home) -> (Ui, PathBuf, Vec<u8>) {
    let path = home.0.join("Shop.figcraft");
    let mut s = Session::new();
    s.execute("file.save", &json!({"path": text(&path)})).unwrap();
    s.execute("page.rename", &json!({"name": "Mine"})).unwrap();
    let mut other = Session::new();
    other.execute("file.open", &json!({"path": text(&path)})).unwrap();
    other.execute("page.rename", &json!({"name": "Theirs"})).unwrap();
    other.execute("file.save", &json!({})).unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.app.save_in_background();
    let theirs = std::fs::read(&path).unwrap();
    (u, path, theirs)
}

fn page(path: &Path) -> String {
    let mut s = Session::new();
    s.execute("file.open", &json!({"path": text(path)})).unwrap();
    let ds = s.ds().unwrap();
    ds.doc.node(ds.page).unwrap().name.clone()
}

#[test]
fn a_save_over_another_macs_asks_and_each_answer_does_what_it_says() {
    let home = Home::new(&[]);
    // Later: nothing is written, and the next Save asks again.
    let (mut u, path, theirs) = conflict(&home);
    click(&mut u, "Later");
    assert!(button(&mut u, "Overwrite").is_none());
    assert_eq!(std::fs::read(&path).unwrap(), theirs);
    u.app.save();
    assert_eq!(std::fs::read(&path).unwrap(), theirs);

    click(&mut u, "Keep mine as a copy");
    let copy = home.0.join("Shop 2.figcraft");
    assert_eq!((page(&path), page(&copy)), ("Theirs".into(), "Mine".into()));
    assert_eq!(u.app.session.ds().unwrap().path, Some(text(&copy)), "work goes on in the copy");
    assert!(button(&mut u, "Overwrite").is_none());

    let (mut u, path, _) = conflict(&home);
    click(&mut u, "Reload");
    let ds = u.app.session.ds().unwrap();
    assert_eq!(ds.doc.node(ds.page).unwrap().name, "Theirs");
    assert_eq!(page(&path), "Theirs");

    let (mut u, path, _) = conflict(&home);
    click(&mut u, "Overwrite");
    assert_eq!(page(&path), "Mine");
}

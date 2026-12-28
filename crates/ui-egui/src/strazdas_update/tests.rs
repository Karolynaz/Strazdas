use std::sync::Mutex;

use base64::Engine as _;
use figcraft_engine::Session;
use ring::signature::{Ed25519KeyPair, KeyPair as _};

use super::manifest::{Archive, Manifest, signed_bytes, verify};
use super::*;
use crate::export_preview_tests::{click, labelled};
use crate::layers_drag_tests::Ui;

fn new_key() -> (Ed25519KeyPair, String) {
    let made = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(made.as_ref()).unwrap();
    let public = base64::engine::general_purpose::STANDARD.encode(key.public_key().as_ref());
    (key, public)
}

fn sign(list: &[u8], key: &Ed25519KeyPair) -> String {
    base64::engine::general_purpose::STANDARD.encode(key.sign(&signed_bytes(list)))
}

fn list(version: &str, name: &str) -> Vec<u8> {
    let file = Archive { arch: "arm64".into(), name: name.into(), size: 10, sha256: "ab".repeat(32) };
    serde_json::to_vec(&Manifest { version: version.into(), files: vec![file] }).unwrap()
}

#[test]
fn only_a_list_signed_with_the_built_in_key_is_read() {
    let ((key, public), (stranger, _)) = (new_key(), new_key());
    let good = list("1.1.0", "strazdas.zip");
    assert_eq!(verify(&good, &sign(&good, &key), &public).unwrap().version, "1.1.0");
    let changed = list("1.1.0", "other.zip");
    assert!(verify(&changed, &sign(&good, &key), &public).is_err(), "changed after signing");
    assert!(verify(&good, &sign(&good, &stranger), &public).is_err(), "someone else's signature");
    let bare = base64::engine::general_purpose::STANDARD.encode(key.sign(&good));
    assert!(verify(&good, &bare, &public).is_err(), "a signature of the same bytes made for something else");
    for signature in ["", "AAAA", "not base64"] {
        assert!(verify(&good, signature, &public).is_err(), "{signature:?}");
    }
}

#[test]
fn a_signed_list_names_plain_files_only() {
    let (key, public) = new_key();
    for name in ["../Strazdas.zip", "a/b.zip", ".hidden.zip", "strazdas.sh", "", "a b.zip"] {
        let list = list("1.1.0", name);
        assert!(verify(&list, &sign(&list, &key), &public).is_err(), "{name:?}");
    }
}

#[test]
fn a_list_serves_its_own_version_and_kind_of_mac() {
    let (key, public) = new_key();
    let old = list("1.0.0", "strazdas.zip");
    let signature = sign(&old, &key);
    let version = |v: &str| craft_update::parse_version(v).unwrap();
    assert!(archive_for(&old, &signature, &public, &version("1.0.0"), "arm64").is_ok());
    assert!(archive_for(&old, &signature, &public, &version("1.1.0"), "arm64").is_err(), "an old release under a new tag");
    assert!(archive_for(&old, &signature, &public, &version("1.0.0"), "x86_64").is_err());
}

#[test]
fn only_a_newer_version_is_an_update() {
    assert_eq!(newer("v9999.0.0", "a/b").unwrap().page, "https://github.com/a/b/releases/tag/v9999.0.0");
    for tag in [concat!("v", env!("CARGO_PKG_VERSION")), "v0.0.1", "latest", ""] {
        assert_eq!(newer(tag, "a/b"), None, "{tag:?}");
    }
}

#[test]
fn the_last_updates_outcome_is_read_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new folder/last-update.txt");
    for outcome in [Outcome::Installed("1.1.0".into()), Outcome::Failed("no room".into())] {
        outcome.write(&path);
        assert_eq!(Outcome::take(&path), Some(outcome));
        assert_eq!(Outcome::take(&path), None);
    }
}

/// A release page that answers with what it is given.
struct Stand {
    latest: Result<Option<&'static str>, &'static str>,
    obstacle: Option<&'static str>,
    fetched: Mutex<Vec<Result<Staged, String>>>,
}

impl Source for Stand {
    fn latest(&self) -> Result<Option<Found>, String> {
        self.latest.map(|v| v.and_then(|v| newer(v, "a/b"))).map_err(str::to_string)
    }
    fn obstacle(&self) -> Option<String> {
        self.obstacle.map(str::to_string)
    }
    fn fetch(&self, _: &Found, _: &Stop, at: &mut dyn FnMut(Step)) -> Result<Staged, String> {
        at(Step::Bytes { done: 1, total: 2 });
        at(Step::Preparing);
        self.fetched.lock().unwrap().remove(0)
    }
}

fn app(stand: Stand) -> Ui {
    let mut u = Ui::new(Session::new());
    u.app.updates_rt.strazdas = Some(Updates::new(Arc::new(stand)));
    u.frame(vec![]);
    u
}

/// Draw until `words` show, and say where.
fn wait_for(u: &mut Ui, words: &str) -> egui::Pos2 {
    let mut shown = Vec::new();
    for _ in 0..400 {
        shown = labelled(u);
        if let Some((_, at)) = shown.iter().find(|(text, _)| text.contains(words)) {
            return *at;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("no {words:?} in {shown:?}")
}

fn shows(u: &mut Ui, words: &str) -> bool {
    labelled(u).iter().any(|(text, _)| text.contains(words))
}

const NEW: &str = "v9999.0.0";

#[test]
fn an_update_goes_from_the_menu_to_the_restart() {
    let fetched = Mutex::new(vec![Err("the network went away".into()), Ok(Staged::stand_in("9999.0.0"))]);
    let mut u = app(Stand { latest: Ok(Some(NEW)), obstacle: None, fetched });
    crate::menus::invoke(&mut u.app, "help.checkForUpdates");
    let title = wait_for(&mut u, "9999.0.0 is available");
    let at = wait_for(&mut u, "Install");
    assert!(at.y - title.y < 4.0 * crate::widgets::DIALOG_BUTTON.y, "the answers sit right under the text: {title:?} {at:?}");
    click(&mut u, at);
    wait_for(&mut u, "The network went away.");
    let at = wait_for(&mut u, "Try again");
    click(&mut u, at);
    let at = wait_for(&mut u, "Restart now");
    click(&mut u, at);
    assert!(!u.app.ui.update_window && crate::windows::is_quitting(&u.app));
    assert!(u.app.updates_rt.strazdas.as_ref().unwrap().restart, "the new app opens after the quit");
}

/// An app whose update is ready to install.
fn ready(session: Session, staged: Staged) -> Ui {
    let mut u = Ui::new(session);
    let mut updates = Updates::new(Arc::new(Stand { latest: Ok(None), obstacle: None, fetched: Mutex::default() }));
    updates.state = State::Ready(newer(NEW, "a/b").unwrap(), staged);
    updates.show = true;
    u.app.updates_rt.strazdas = Some(updates);
    u.frame(vec![]);
    u
}

fn edited() -> Session {
    let mut s = Session::new();
    s.execute("shape.rectangle", &serde_json::json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap();
    s
}

fn restart_now(u: &mut Ui) {
    let at = wait_for(u, "Restart now");
    click(u, at);
}

#[test]
fn a_restart_called_off_is_forgotten() {
    let mut u = ready(edited(), Staged::stand_in("9999.0.0"));
    restart_now(&mut u);
    assert!(u.app.ui.confirm_close && u.app.updates_rt.strazdas.as_ref().unwrap().restart, "unsaved changes are asked about");
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    u.frame(vec![escape]);
    u.frame(vec![]);
    assert!(!u.app.ui.confirm_close && !u.app.ui.quit);
    let updates = u.app.updates_rt.strazdas.as_ref().unwrap();
    assert!(!updates.restart, "a quit much later is only a quit");
    assert!(matches!(updates.state, State::Ready(..)), "and still installs the update");
}

#[test]
fn a_restart_with_more_windows_keeps_the_files_of_each_open() {
    for unsaved in [false, true] {
        let mut s = if unsaved { edited() } else { Session::new() };
        s.execute("file.new", &serde_json::json!({"name": "Other"})).unwrap();
        let mut u = ready(s, Staged::stand_in("9999.0.0"));
        let ctx = u.ctx.clone();
        ctx.set_embed_viewports(false);
        crate::windows::open(&mut u.app, &ctx, Some(1), None, None).unwrap();
        restart_now(&mut u);
        assert_eq!(u.app.session.docs.len(), 2, "unsaved: {unsaved}");
        assert_eq!(u.app.ui.quit, !unsaved, "unsaved files are saved first");
        assert_eq!(u.app.updates_rt.strazdas.as_ref().unwrap().restart, !unsaved);
    }
}

#[test]
fn an_app_moved_since_the_download_stays_open() {
    let staged = Staged::stand_in("9999.0.0");
    staged.move_away();
    let mut u = ready(Session::new(), staged);
    restart_now(&mut u);
    wait_for(&mut u, "was moved while it was open");
    assert!(!crate::windows::is_quitting(&u.app));
}

#[test]
fn the_check_at_start_speaks_up_only_for_a_newer_version() {
    for (latest, speaks) in [(Ok(Some(NEW)), true), (Ok(None), false), (Err("offline"), false)] {
        let mut u = app(Stand { latest, obstacle: None, fetched: Mutex::default() });
        u.app.set_startup_update_check(true);
        for _ in 0..40 {
            u.frame(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(u.app.ui.update_window, speaks, "{latest:?}");
    }
}

#[test]
fn a_copy_that_cant_update_itself_is_offered_the_page() {
    let mut u = app(Stand { latest: Ok(Some(NEW)), obstacle: Some("Move it first."), fetched: Mutex::default() });
    crate::menus::invoke(&mut u.app, "help.checkForUpdates");
    wait_for(&mut u, "Open download page");
    assert!(shows(&mut u, "Move it first.") && !shows(&mut u, "Install"));
}

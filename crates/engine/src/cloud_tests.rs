//! Cloud folders: finding each service's synced folder, making and forgetting ours, listing and
//! copying files, and telling another computer's save from a sync that only touched the dates. All
//! in temporary homes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::json;

use crate::Session;
use crate::cloud::{self, FOLDER, MAX_LISTED, Service};

/// A home folder of its own, removed when the test ends.
struct Home(PathBuf);

impl Home {
    fn new(folders: &[&str]) -> Home {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("figcraft-cloud-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let home = Home(dir);
        for folder in folders {
            std::fs::create_dir_all(home.0.join(folder)).unwrap();
        }
        home
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    /// A session that may keep files in this home's cloud folders.
    fn session(&self) -> Session {
        let mut s = Session::new();
        s.cloud_home = Some(self.0.clone());
        s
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

/// Date `path` `secs` after 1970.
fn date(path: &Path, secs: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
}

#[test]
fn each_service_is_found_by_the_folder_its_app_keeps() {
    let home = Home::new(&[
        "Library/Mobile Documents/com~apple~CloudDocs",
        "Library/CloudStorage/GoogleDrive-me@example.com",
        "Library/CloudStorage/GoogleDrive-work@example.com",
        "Library/CloudStorage/OneDrive-Personal",
        "Library/CloudStorage/OneDrive-SharedLibraries-Firm",
        "Library/CloudStorage/Box-Box",
        "Dropbox",
    ]);
    let places = cloud::places(&home.0);
    let ids: Vec<String> = places.iter().map(cloud::Place::id).collect();
    assert_eq!(ids, ["iCloud", "googleDrive:me@example.com", "googleDrive:work@example.com", "dropbox", "oneDrive:Personal"]);
    // The account shows only where a service has several.
    let names = cloud::names(&places);
    assert!(names[1].contains("me@example.com") && names[2].contains("work@example.com"), "{names:?}");
    assert_eq!(names[4], "OneDrive");
    assert!(cloud::places(&Home::new(&[]).0).is_empty());
}

#[cfg(unix)]
#[test]
fn a_dropbox_reached_by_two_paths_is_listed_once() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    std::os::unix::fs::symlink(home.at("Library/CloudStorage/Dropbox"), home.at("Dropbox")).unwrap();
    assert_eq!(cloud::places(&home.0).len(), 1);
}

#[test]
fn connecting_makes_the_folder_once_and_disconnecting_leaves_its_files() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut s = home.session();
    let made = s.execute("cloud.connect", &json!({"service": "dropbox"})).unwrap();
    let folder = home.at("Library/CloudStorage/Dropbox").join(FOLDER);
    assert_eq!(made["folder"], json!(text(&folder)));
    assert!(folder.is_dir());
    assert!(s.prefs_unsaved, "kept at once");
    // The preferences bring it back.
    let kept: crate::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    assert_eq!(kept.cloud, s.prefs.cloud);

    let file = folder.join("Shop.figcraft");
    s.execute("file.save", &json!({"path": text(&file)})).unwrap();
    assert_eq!(s.execute("cloud.disconnect", &json!({})).unwrap()["disconnected"], json!(true));
    assert!(s.prefs.cloud.is_none() && file.is_file());
    // Again, on this computer or another: the same folder with its files.
    s.execute("cloud.connect", &json!({"service": "dropbox"})).unwrap();
    let listed = s.execute("cloud.list", &json!({"files": true})).unwrap();
    assert_eq!(listed["files"][0]["path"], json!(text(&file)));
    assert_eq!(listed["services"][0]["connected"], json!(true));
}

#[cfg(unix)]
#[test]
fn google_drive_uses_the_persons_own_drive_whatever_its_name() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = "Library/CloudStorage/GoogleDrive-me@example.com";
    let home = Home::new(&[&format!("{root}/.shortcut-targets-by-id"), &format!("{root}/Bendrinami diskai"), &format!("{root}/Mano diskas")]);
    let shared = home.at(root).join("Bendrinami diskai");
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o500)).unwrap();
    let c = cloud::connect(&home.0, "googleDrive").unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(c.folder, text(&home.at(root).join("Mano diskas").join(FOLDER)));
    assert_eq!(c.service, Service::GoogleDrive);
}

#[test]
fn an_account_is_named_when_a_service_has_several() {
    let home = Home::new(&["Library/CloudStorage/OneDrive-Personal", "Library/CloudStorage/OneDrive-Firm"]);
    assert!(cloud::connect(&home.0, "oneDrive").is_err());
    let c = cloud::connect(&home.0, "oneDrive:Firm").unwrap();
    assert!(c.folder.contains("OneDrive-Firm") && c.name.contains("Firm"));
    assert!(!home.at("Library/CloudStorage/OneDrive-Personal").join(FOLDER).exists());
}

#[test]
fn a_folder_made_already_must_be_that_services_own() {
    let home = Home::new(&["Library/CloudStorage/Dropbox/Strazdas files", "elsewhere/Strazdas files"]);
    let mut s = home.session();
    let refused = s.execute("cloud.connect", &json!({"service": "dropbox", "folder": text(&home.at("elsewhere").join(FOLDER))}));
    assert!(refused.is_err() && s.prefs.cloud.is_none());
    s.execute("cloud.connect", &json!({"service": "dropbox", "folder": text(&home.at("Library/CloudStorage/Dropbox").join(FOLDER))})).unwrap();
    assert!(s.prefs.cloud.is_some());
}

#[test]
fn a_folder_that_went_is_said_and_never_made_again_unasked() {
    let home = Home::new(&["Library/CloudStorage/Dropbox"]);
    let mut s = home.session();
    s.execute("cloud.connect", &json!({"service": "dropbox"})).unwrap();
    std::fs::remove_dir_all(home.at("Library/CloudStorage/Dropbox")).unwrap();
    let listed = s.execute("cloud.list", &json!({})).unwrap();
    assert_eq!(listed["connection"]["found"], json!(false));
    assert!(s.execute("cloud.list", &json!({"files": true})).is_err());
    assert!(!home.at("Library/CloudStorage/Dropbox").exists());
}

#[test]
fn without_a_home_the_commands_refuse() {
    let mut s = Session::new();
    for (id, p) in [("cloud.list", json!({})), ("cloud.connect", json!({"service": "dropbox"})), ("cloud.copyFiles", json!({}))] {
        assert!(s.execute(id, &p).is_err(), "{id}");
    }
}

#[test]
fn files_are_listed_newest_first_with_those_in_subfolders() {
    let home = Home::new(&["f/Client/Old", "f/.trash"]);
    for (name, secs) in [("f/a.figcraft", 100), ("f/Client/Old/b.figcraft", 300), ("f/Client/c.FIGCRAFT", 200)] {
        std::fs::write(home.at(name), b"x").unwrap();
        date(&home.at(name), secs);
    }
    for name in ["f/notes.txt", "f/.hidden.figcraft", "f/.trash/d.figcraft"] {
        std::fs::write(home.at(name), b"x").unwrap();
    }
    let list = cloud::files(&home.at("f"), MAX_LISTED).unwrap();
    let names: Vec<&str> = list.files.iter().map(|f| f.path.rsplit('/').next().unwrap_or_default()).collect();
    assert!(names.first().is_some_and(|n| n.ends_with("b.figcraft")), "{names:?}");
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(list.files.windows(2).all(|w| w[0].modified >= w[1].modified) && !list.more);
    let short = cloud::files(&home.at("f"), 2).unwrap();
    assert!(short.files.len() == 2 && short.more, "more are left out, and it is said");
}

#[test]
fn copying_never_replaces_or_moves_a_file() {
    let home = Home::new(&["Library/CloudStorage/Dropbox", "work"]);
    let mut s = home.session();
    s.execute("cloud.connect", &json!({"service": "dropbox"})).unwrap();
    let folder = home.at("Library/CloudStorage/Dropbox").join(FOLDER);
    std::fs::write(folder.join("Shop.figcraft"), b"theirs").unwrap();
    let mine = home.at("work/Shop.figcraft");
    s.execute("file.save", &json!({"path": text(&mine)})).unwrap();
    let done = s.execute("cloud.copyFiles", &json!({})).unwrap();
    assert_eq!(done["copied"], json!([text(&folder.join("Shop 2.figcraft"))]));
    assert_eq!(std::fs::read(folder.join("Shop.figcraft")).unwrap(), b"theirs");
    assert_eq!(std::fs::read(folder.join("Shop 2.figcraft")).unwrap(), std::fs::read(&mine).unwrap());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "nothing half-written stays");
    // One that can't be copied is said, and costs the others nothing.
    let done = cloud::copy_into(&folder, &[text(&home.at("work/gone.figcraft")), text(&mine)]);
    assert!(done.copies.len() == 1 && done.failed.len() == 1);
}

/// A tab with an unsaved edit on the file at the path, and the file's path.
fn edited(home: &Home) -> (Session, PathBuf) {
    let path = home.at("Shop.figcraft");
    let mut s = home.session();
    s.execute("file.save", &json!({"path": text(&path)})).unwrap();
    s.execute("shape.rectangle", &json!({"width": 10, "height": 10})).unwrap();
    (s, path)
}

/// Services put their own dates on a file they sync (and may replace it by an equal one).
#[cfg(target_os = "macos")]
#[test]
fn a_sync_that_only_touches_the_dates_is_no_change() {
    let home = Home::new(&[]);
    let (mut s, path) = edited(&home);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(home.at("twin"), &bytes).unwrap();
    std::fs::rename(home.at("twin"), &path).unwrap();
    date(&path, 1_000);
    assert!(!s.ds().unwrap().changed_on_disk());
    assert_eq!(s.execute("file.refresh", &json!({})).unwrap()["conflicts"], json!([]));
    assert_eq!(s.undo_depth().0, 1, "the tab keeps its history");
    s.execute("file.save", &json!({})).unwrap();
}

#[test]
fn another_computers_save_is_not_replaced_unasked() {
    let home = Home::new(&[]);
    let (mut s, path) = edited(&home);
    let mut other = home.session();
    other.execute("file.open", &json!({"path": text(&path)})).unwrap();
    other.execute("page.rename", &json!({"name": "Theirs"})).unwrap();
    other.execute("file.save", &json!({})).unwrap();
    let theirs = std::fs::read(&path).unwrap();
    assert!(s.ds().unwrap().changed_on_disk());
    s.execute("file.refresh", &json!({})).unwrap();
    assert!(s.ds().unwrap().disk_conflict().is_some());
    assert!(s.execute("file.save", &json!({})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), theirs);
}

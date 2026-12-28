//! Cloud storage through the folder a service's own Mac app keeps in sync (iCloud Drive, Google
//! Drive, Dropbox, OneDrive): no sign-in and no keys here, only a folder of ours in the service's.
//!
//! Every function takes the folder it looks in (the home folder, a service's, ours), so nothing
//! here knows the person's own and a test gives its own. Looking in a synced folder can wait for
//! the network or for macOS to ask the person, so the interface calls these off its thread; the
//! `cloud.*` commands call them in place.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::file_access;
use crate::params::{boolean, get, req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// The folder kept in the service's, the same on every computer.
pub const FOLDER: &str = "Strazdas files";
/// Most files listed (the newest), how many entries are looked at for them, and how deep.
pub const MAX_LISTED: usize = 300;
const MAX_VISITED: usize = 20_000;
const MAX_DEPTH: usize = 8;

/// The services offered, in the order they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Service {
    ICloud,
    GoogleDrive,
    Dropbox,
    OneDrive,
}

impl Service {
    pub const ALL: [Service; 4] = [Service::ICloud, Service::GoogleDrive, Service::Dropbox, Service::OneDrive];

    pub fn id(self) -> &'static str {
        match self {
            Service::ICloud => "iCloud",
            Service::GoogleDrive => "googleDrive",
            Service::Dropbox => "dropbox",
            Service::OneDrive => "oneDrive",
        }
    }

    /// The service's own name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Service::ICloud => "iCloud Drive",
            Service::GoogleDrive => "Google Drive",
            Service::Dropbox => "Dropbox",
            Service::OneDrive => "OneDrive",
        }
    }

    /// Where its Mac app is downloaded (`None`: part of macOS).
    pub fn download_page(self) -> Option<&'static str> {
        match self {
            Service::ICloud => None,
            Service::GoogleDrive => Some("https://www.google.com/drive/download/"),
            Service::Dropbox => Some("https://www.dropbox.com/install"),
            Service::OneDrive => Some("https://www.microsoft.com/microsoft-365/onedrive/download"),
        }
    }
}

/// A synced folder found on this computer: one account of a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub service: Service,
    /// The account as the service names its folder (`me@example.com`, `Personal`).
    pub account: Option<String>,
    /// The synced folder itself.
    pub root: PathBuf,
}

impl Place {
    /// What `cloud.connect` takes: the service, with the account when it has one.
    pub fn id(&self) -> String {
        match &self.account {
            Some(account) => format!("{}:{account}", self.service.id()),
            None => self.service.id().into(),
        }
    }
}

/// The names `places` show by: the account too where a service has several.
pub fn names(places: &[Place]) -> Vec<String> {
    let several = |service| places.iter().filter(|p| p.service == service).count() > 1;
    places
        .iter()
        .map(|p| match &p.account {
            Some(account) if several(p.service) => format!("{} ({account})", p.service.name()),
            _ => p.service.name().into(),
        })
        .collect()
}

/// The folder files are kept in now (`Prefs::cloud`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub service: Service,
    /// The service as it is shown, with the account where that tells two apart.
    pub name: String,
    /// The folder, [`FOLDER`] in the service's.
    pub folder: String,
}

/// Reads the saved connection; anything that isn't one reads as none, so a settings file edited by
/// hand never costs the other preferences.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Connection>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// The synced folders in `home`, by the names the services give them. Only names are read, not
/// what is in them: macOS asks the person before an app looks inside.
pub fn places(home: &Path) -> Vec<Place> {
    let mut found = Vec::new();
    let icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if file_access::is_dir(&icloud) {
        found.push(Place { service: Service::ICloud, account: None, root: icloud });
    }
    for root in file_access::read_dir(home.join("Library/CloudStorage")).unwrap_or_default() {
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Some((service, account)) = mounted(&name) else { continue };
        if file_access::is_dir(&root) {
            found.push(Place { service, account, root });
        }
    }
    // Dropbox's older place; now often a link to the one above.
    let own = home.join("Dropbox");
    if file_access::is_dir(&own) && !found.iter().any(|p| p.service == Service::Dropbox && same_folder(&p.root, &own)) {
        found.push(Place { service: Service::Dropbox, account: None, root: own });
    }
    found.sort_by(|a, b| (a.service, &a.account, &a.root).cmp(&(b.service, &b.account, &b.root)));
    found
}

/// Whether two paths lead to one folder, without opening it.
fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((file_access::resolved(a), file_access::resolved(b)), (Ok(a), Ok(b)) if a == b)
}

/// The service and account a folder in `CloudStorage` is of, by its name.
fn mounted(name: &str) -> Option<(Service, Option<String>)> {
    let (service, rest) = [(Service::GoogleDrive, "GoogleDrive"), (Service::Dropbox, "Dropbox"), (Service::OneDrive, "OneDrive")]
        .into_iter()
        .find_map(|(service, prefix)| Some((service, name.strip_prefix(prefix)?)))?;
    // Libraries a company shares, not the person's own files.
    if rest.starts_with("-SharedLibraries") {
        return None;
    }
    let account = match rest.chars().next() {
        None => None,
        Some('-') => Some(rest[1..].to_string()),
        Some(' ') => Some(rest.trim().trim_start_matches('(').trim_end_matches(')').to_string()),
        Some(_) => return None,
    };
    Some((service, account.filter(|a| !a.is_empty())))
}

/// The folders in `place` that can hold ours, the likeliest first. Google Drive shows the person's
/// own drive beside what others share, under a name in their language: the shared ones can't be
/// written to at their top.
fn homes(place: &Place) -> Result<Vec<PathBuf>> {
    if place.service != Service::GoogleDrive {
        return Ok(vec![place.root.clone()]);
    }
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut found: Vec<PathBuf> = file_access::read_dir(&place.root)?
        .into_iter()
        .filter(|p| {
            let name = name(p);
            !name.starts_with('.')
                && !matches!(name.as_str(), "Shared drives" | "Other computers")
                && file_access::metadata(p).is_ok_and(|m| m.is_dir() && !m.permissions().readonly())
        })
        .collect();
    found.sort_by_key(|p| (name(p) != "My Drive", name(p)));
    Ok(found)
}

/// Make (or find again) our folder in the synced folder `id` names among those in `home`.
pub fn connect(home: &Path, id: &str) -> Result<Connection> {
    let places = places(home);
    let mut matching = places.iter().zip(names(&places)).filter(|(p, _)| p.id() == id || p.service.id() == id);
    let (place, name) = matching.next().ok_or_else(|| EngineError::Other(format!("{id} isn't set up on this computer")))?;
    if place.id() != id && matching.next().is_some() {
        return Err(EngineError::Other(format!("{} has several accounts here: name one, as cloud.list gives it", place.service.name())));
    }
    let homes = homes(place)?;
    let mut refused = None;
    // One made before, on this computer or another, comes before making one.
    let folder = homes.iter().map(|h| h.join(FOLDER)).find(|f| file_access::is_dir(f)).or_else(|| {
        homes.iter().map(|h| h.join(FOLDER)).find(|f| match file_access::create_dir_all(f) {
            Ok(()) => true,
            Err(e) => {
                refused.get_or_insert(e);
                false
            }
        })
    });
    match folder {
        Some(folder) => Ok(Connection { service: place.service, name, folder: folder.to_string_lossy().into_owned() }),
        None => Err(refused
            .unwrap_or_else(|| EngineError::Other(format!("{} has no folder to write to yet: open its app and sign in", place.service.name())))),
    }
}

/// A design file in our folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFile {
    pub path: String,
    /// Seconds since 1970.
    pub modified: u64,
    /// Its contents are only online so far ([`online_only`]).
    pub online_only: bool,
}

/// The files in our folder, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub files: Vec<CloudFile>,
    /// There are more than are listed.
    pub more: bool,
}

/// The `.figcraft` files in `folder` and the folders in it, at most `limit`. Nothing is opened, so
/// nothing is downloaded; links and hidden entries are passed over.
pub fn files(folder: &Path, limit: usize) -> Result<Listing> {
    let mut list = Listing::default();
    let mut folders = vec![(folder.to_path_buf(), 0)];
    let mut visited = 0;
    while let Some((dir, depth)) = folders.pop() {
        let entries = match file_access::read_dir(&dir) {
            Ok(entries) => entries,
            // Ours must be there; one inside that can't be read costs only its own files.
            Err(e) if depth == 0 => return Err(e),
            Err(_) => continue,
        };
        for path in entries {
            visited += 1;
            if visited > MAX_VISITED {
                list.more = true;
                folders.clear();
                break;
            }
            if path.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.')) {
                continue;
            }
            let Ok(meta) = file_access::link_metadata(&path) else { continue };
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    folders.push((path, depth + 1));
                } else {
                    list.more = true;
                }
            } else if meta.is_file() && is_design_file(&path) {
                let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                list.files.push(CloudFile { online_only: dataless(&meta), path: path.to_string_lossy().into_owned(), modified });
            }
        }
    }
    list.files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    list.more |= list.files.len() > limit;
    list.files.truncate(limit);
    Ok(list)
}

fn is_design_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("figcraft"))
}

/// The service keeps only the file's name and dates here and downloads the rest when it is read,
/// which then waits for the network.
#[cfg(target_os = "macos")]
fn dataless(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    /// `SF_DATALESS` of `<sys/stat.h>`.
    const DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn dataless(_: &std::fs::Metadata) -> bool {
    false
}

/// Whether reading `path` would first download it. Asking reads and downloads nothing.
pub fn online_only(path: impl AsRef<Path>) -> bool {
    file_access::metadata(path).is_ok_and(|m| dataless(&m))
}

/// Read `path` through, so the service puts it on this computer (never on the interface's thread).
pub fn download(path: &Path) -> Result<()> {
    std::io::copy(&mut file_access::open(path)?, &mut std::io::sink()).map_err(|e| EngineError::Other(format!("{}: {e}", path.display())))?;
    Ok(())
}

/// `name` in `dir`, numbered when a file has it already: "Shop.figcraft", "Shop 2.figcraft"…
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    std::iter::once(dir.join(name))
        .chain((2..=u32::MAX).map(|n| dir.join(format!("{stem} {n}{ext}"))))
        .find(|p| !taken(p))
        .unwrap_or_else(|| dir.join(name))
}

/// Whether anything has the name `path`, a broken link too.
fn taken(path: &Path) -> bool {
    file_access::link_metadata(path).is_ok()
}

/// What [`copy_into`] did: the copies made, and the files it couldn't copy with why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub copies: Vec<String>,
    pub failed: Vec<(String, String)>,
}

/// Copy the files `paths` into `folder`. The originals stay; a name in use gets a number.
pub fn copy_into(folder: &Path, paths: &[String]) -> Copied {
    let mut out = Copied::default();
    for path in paths {
        match copy(folder, Path::new(path)) {
            Ok(to) => out.copies.push(to.to_string_lossy().into_owned()),
            Err(e) => out.failed.push((path.clone(), e.to_string())),
        }
    }
    out
}

fn copy(folder: &Path, from: &Path) -> Result<PathBuf> {
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| EngineError::Other("no file name".into()))?;
    // A file that came in from another computer meanwhile has the name first: try the next.
    for _ in 0..8 {
        let to = free_name(folder, &name);
        if file_access::copy_new(from, &to)? {
            return Ok(to);
        }
    }
    Err(EngineError::Other(format!("{}: no free name in the folder", from.display())))
}

/// What tells a `.figcraft` file's contents apart, whatever a service does to its dates when it
/// syncs it: the archive's directory, which has the checksum of everything in it. `None` when the
/// file isn't such an archive, or isn't here to read: then only its dates and size tell. Only where
/// cloud folders are offered.
pub(crate) fn content_mark(path: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    use std::io::{Read as _, Seek as _, SeekFrom};

    /// The end record without a comment, and the directory's most bytes read.
    const END: u64 = 22;
    const MAX: u64 = 4 << 20;
    if !cfg!(target_os = "macos") || !is_design_file(Path::new(path)) || online_only(path) {
        return None;
    }
    let mut file = file_access::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.checked_sub(END)?)).ok()?;
    let mut end = [0; END as usize];
    file.read_exact(&mut end).ok()?;
    let directory = u64::from(u32::from_le_bytes([end[12], end[13], end[14], end[15]]));
    if end[..4] != *b"PK\x05\x06" || directory == 0 || directory > MAX {
        return None;
    }
    file.seek(SeekFrom::Start(len.checked_sub(END + directory)?)).ok()?;
    let mut bytes = Vec::new();
    file.take(END + directory).read_to_end(&mut bytes).ok()?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (len, bytes).hash(&mut hash);
    Some(hash.finish())
}

/// Whether file `path` is in `folder`, by its name alone.
pub fn within(folder: &str, path: &str) -> bool {
    Path::new(path).starts_with(folder)
}

/// The design files a new connection offers to copy: those open and the recent ones that aren't in
/// `folder`, each once. By their names alone: some may be gone.
pub fn copy_candidates(s: &Session, folder: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in s.docs.iter().filter_map(|d| d.path.as_ref()).chain(&s.prefs.recent_files) {
        if is_design_file(Path::new(path)) && !within(folder, path) && !out.contains(path) {
            out.push(path.clone());
        }
    }
    out
}

/// The home folder, where cloud folders are offered (the desktop app on macOS).
fn home(cmd: &str, s: &Session) -> Result<PathBuf> {
    s.cloud_home.clone().ok_or_else(|| {
        EngineError::Disabled(
            cmd.into(),
            "cloud folders are kept by the desktop app on macOS: run this in its window or through its control channel".into(),
        )
    })
}

fn connection_json(c: &Connection) -> Value {
    json!({"service": c.service.id(), "name": c.name, "folder": c.folder, "found": file_access::is_dir(&c.folder)})
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let home = home("cloud.list", s)?;
    let places = places(&home);
    let connected = s.prefs.cloud.as_ref();
    let found: Vec<Value> = places
        .iter()
        .zip(names(&places))
        .map(|(p, name)| {
            let on = connected.is_some_and(|c| Path::new(&c.folder).starts_with(&p.root));
            json!({"id": p.id(), "service": p.service.id(), "name": name, "connected": on})
        })
        .collect();
    let mut out = json!({"services": found, "connection": connected.map(connection_json)});
    if boolean(p, "files").unwrap_or(false) {
        let c = connected.ok_or_else(|| EngineError::Disabled("cloud.list".into(), "no cloud folder is connected".into()))?;
        let listing = files(Path::new(&c.folder), MAX_LISTED)?;
        out["files"] =
            listing.files.iter().map(|f| json!({"path": f.path, "modified": f.modified, "onlineOnly": f.online_only})).collect::<Vec<_>>().into();
        out["more"] = json!(listing.more);
    }
    Ok(out)
}

fn connect_command(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cloud.connect";
    let home = home(CMD, s)?;
    let id = req_string(CMD, p, "service")?;
    let connection = match string(p, "folder") {
        // Made already, off the interface's thread: only its name is checked.
        Some(folder) => {
            let path = Path::new(&folder);
            let places = places(&home);
            let at = places.iter().position(|p| p.id() == id && path.starts_with(&p.root));
            let at = at.filter(|_| path.file_name().is_some_and(|n| n == FOLDER) && file_access::is_dir(path));
            let (place, name) = at
                .and_then(|i| Some((places.get(i)?, names(&places).get(i)?.clone())))
                .ok_or_else(|| bad(CMD, format!("`folder` must be the \"{FOLDER}\" folder of that service; leave it out to have it made")))?;
            Connection { service: place.service, name, folder }
        }
        None => connect(&home, &id)?,
    };
    let out = connection_json(&connection);
    s.prefs.cloud = Some(connection);
    s.prefs_unsaved = true;
    Ok(out)
}

fn disconnect(s: &mut Session, _: &Value) -> Result<Value> {
    home("cloud.disconnect", s)?;
    let was = s.prefs.cloud.take();
    s.prefs_unsaved |= was.is_some();
    Ok(json!({"disconnected": was.is_some()}))
}

fn copy_files(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cloud.copyFiles";
    home(CMD, s)?;
    let folder =
        s.prefs.cloud.as_ref().map(|c| c.folder.clone()).ok_or_else(|| EngineError::Disabled(CMD.into(), "no cloud folder is connected".into()))?;
    let paths = match get(p, "paths") {
        None => copy_candidates(s, &folder).into_iter().filter(|path| file_access::exists(path)).collect(),
        Some(Value::Array(a)) => {
            a.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().ok_or_else(|| bad(CMD, "`paths` must be a list of paths"))?
        }
        Some(_) => return Err(bad(CMD, "`paths` must be a list of paths")),
    };
    let done = copy_into(Path::new(&folder), &paths);
    let failed: Vec<Value> = done.failed.iter().map(|(path, why)| json!({"path": path, "error": why})).collect();
    Ok(json!({"copied": done.copies, "failed": failed}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "cloud.list",
            "List cloud folders",
            "{files? (also the .figcraft files in the connected folder, newest first)} → {services: [{id, service, name, connected}], connection: {service, name, folder, found} | null, files?: [{path, modified, onlineOnly}], more?}: the synced folders the services' own apps keep on this Mac (iCloud Drive, Google Drive, Dropbox, OneDrive)",
            false,
            list
        ),
        spec!(
            "cloud.connect",
            "Connect cloud folder",
            "{service (an `id` from cloud.list), folder? (its \"Strazdas files\" folder when it is there already)}: make or find the \"Strazdas files\" folder in that service and keep files there from now on (Save as starts in it, Home lists it); one at a time",
            false,
            connect_command
        ),
        spec!("cloud.disconnect", "Disconnect cloud folder", "{}: forget the connected folder; its files stay where they are", false, disconnect),
        spec!(
            "cloud.copyFiles",
            "Copy files to cloud folder",
            "{paths? (default: the open and recent .figcraft files)}: copy files into the connected folder; the originals stay and a name in use gets a number",
            false,
            copy_files
        ),
    ]
}

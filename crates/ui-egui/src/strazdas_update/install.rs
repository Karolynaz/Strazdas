//! Putting a checked release in the running app's place.
//!
//! The new app is unpacked in a folder of its own beside the running one (the same volume, readable
//! only by its owner), checked, and exchanged with it in one step when Strazdas quits: at no moment is
//! there half an app, or none. A short-lived shell then waits for the old process, opens the new app
//! if it was asked to, and removes the old one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use craft_update::process;
use craft_update::version::Version;

/// The start of the name of the folders the new app is unpacked in.
const STAGING: &str = ".Strazdas-update-";
/// The app inside the archive.
const APP: &str = "Strazdas.app";
/// Unpacking and checking an app take seconds; a tool that takes longer than this hangs.
const TOOL_LIMIT: Duration = Duration::from_secs(300);

/// The application bundle this process runs from; `None` for a bare program (a developer's build).
pub(super) fn running_bundle() -> Option<PathBuf> {
    bundle_of(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent().filter(|d| d.ends_with("Contents/MacOS"))?;
    let bundle = macos.parent()?.parent()?;
    bundle.extension().is_some_and(|e| e == "app").then(|| bundle.to_path_buf())
}

/// Why `bundle` can't be replaced where it is, if it can't.
pub(super) fn obstacle(bundle: &Path) -> Option<&'static str> {
    // macOS runs a downloaded app that was never moved from a read-only copy elsewhere.
    if bundle.components().any(|c| c.as_os_str() == "AppTranslocation") || bundle.starts_with("/Volumes") {
        return Some(crate::i18n::tr_noop("Move Strazdas to the Applications folder and open it from there, so it can update itself."));
    }
    // Moving a folder elsewhere takes leave to write in it too: another account's app isn't ours to.
    let writable = rustix::fs::access(bundle, rustix::fs::Access::WRITE_OK).is_ok()
        && bundle.parent().is_some_and(|dir| tempfile::Builder::new().prefix(STAGING).tempdir_in(dir).is_ok());
    (!writable).then_some(crate::i18n::tr_noop("Strazdas can't change the folder it is in, so it can't update itself."))
}

/// A bundle's `Info.plist` entry.
fn info(bundle: &Path, key: &str) -> Option<String> {
    let plist = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok()?;
    plist.as_dictionary()?.get(key)?.as_string().map(str::to_string)
}

/// The macOS this Mac runs.
fn system_version() -> Option<String> {
    let plist = plist::Value::from_file("/System/Library/CoreServices/SystemVersion.plist").ok()?;
    plist.as_dictionary()?.get("ProductVersion")?.as_string().map(str::to_string)
}

/// The parts of a macOS version, to compare: 15 is 15.0.
fn numbers(version: &str) -> [u32; 3] {
    let mut parts = version.split('.').map(|part| part.parse().unwrap_or(0));
    std::array::from_fn(|_| parts.next().unwrap_or(0))
}

/// The version of the app at `bundle`.
fn version_of(bundle: &Path) -> Option<Version> {
    craft_update::parse_version(&info(bundle, "FigCraftVersion")?)
}

/// A new version, unpacked and checked, beside the app it replaces. Dropped before it is installed,
/// it removes itself.
#[derive(Debug)]
pub(crate) struct Staged {
    pub(super) version: Version,
    bundle: PathBuf,
    dir: tempfile::TempDir,
}

/// Unpack `archive` beside `bundle` and check that it holds `version` of the same app, whole.
pub(super) fn stage(archive: &Path, bundle: &Path, version: &Version) -> Result<Staged, String> {
    let parent = bundle.parent().ok_or("the app isn't in a folder")?;
    let dir = tempfile::Builder::new().prefix(STAGING).tempdir_in(parent).map_err(|e| format!("couldn't write beside the app ({e})"))?;
    let (Some(from), Some(to)) = (archive.to_str(), dir.path().to_str()) else { return Err("unusual characters in a path".into()) };
    process::run("/usr/bin/ditto", &["-x", "-k", from, to], TOOL_LIMIT).map_err(|e| format!("couldn't unpack the download: {e}"))?;
    let app = dir.path().join(APP);
    let is_folder = std::fs::symlink_metadata(&app).is_ok_and(|m| m.is_dir());
    if !is_folder || info(&app, "CFBundleIdentifier").is_none() || info(&app, "CFBundleIdentifier") != info(bundle, "CFBundleIdentifier") {
        return Err("the download isn't Strazdas".into());
    }
    if version_of(&app).as_ref() != Some(version) {
        return Err(format!("the app in the download isn't version {version}"));
    }
    if let (Some(needs), Some(has)) = (info(&app, "LSMinimumSystemVersion"), system_version())
        && numbers(&needs) > numbers(&has)
    {
        return Err(format!("it needs macOS {needs} or newer, and this Mac has {has}"));
    }
    // Whole and unchanged since it was built: every file still fits the bundle's own seal.
    let path = app.to_str().ok_or("unusual characters in a path")?;
    process::run("/usr/bin/codesign", &["--verify", "--deep", "--strict", path], TOOL_LIMIT)
        .map_err(|e| format!("the app in the download is damaged: {e}"))?;
    Ok(Staged { version: version.clone(), bundle: bundle.to_path_buf(), dir })
}

/// Remove what an update that was cut off (the Mac went off, say) left beside the app over a day ago.
pub(super) fn remove_stale(parent: &Path) {
    let day = Duration::from_secs(24 * 60 * 60);
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_str().is_some_and(|n| n.starts_with(STAGING));
        let old = entry.metadata().is_ok_and(|m| m.is_dir() && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day)));
        if ours && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl Staged {
    /// Exchange the new app with the old one. An app another window's Strazdas updated meanwhile stays.
    fn exchange(&self) -> Result<(), String> {
        if version_of(&self.bundle).is_some_and(|there| there >= self.version) {
            return Ok(());
        }
        let new = self.dir.path().join(APP);
        let cwd = rustix::fs::CWD;
        match rustix::fs::renameat_with(cwd, &new, cwd, &self.bundle, rustix::fs::RenameFlags::EXCHANGE) {
            Ok(()) => Ok(()),
            // A volume that can't exchange two names (not APFS): one after the other.
            Err(rustix::io::Errno::NOTSUP | rustix::io::Errno::INVAL) => {
                let old = self.dir.path().join("old.app");
                std::fs::rename(&self.bundle, &old).map_err(|e| format!("couldn't move the old app ({e})"))?;
                std::fs::rename(&new, &self.bundle).map_err(|e| {
                    let back = std::fs::rename(&old, &self.bundle);
                    format!("couldn't move the new app into place ({e}){}", if back.is_err() { "; the old one is beside it" } else { "" })
                })
            }
            Err(e) => Err(format!("couldn't replace the app ({e})")),
        }
    }

    /// Install it, now that this process is about to end: exchange the apps, then leave a shell to
    /// remove the old one once this process is gone, opening the app first when `reopen` (the old
    /// one, still in place, when the exchange failed).
    pub(super) fn finish(self, reopen: bool) -> Result<(), String> {
        let exchanged = self.exchange();
        let bundle = self.bundle.clone();
        // From here the folder is the shell's to remove: it holds the app that is still running.
        let old = self.dir.keep();
        if !bundle.exists() {
            // The folder may hold the only copy there is.
            return exchanged.and(Err("the app isn't where it was".into()));
        }
        exchanged.and(process::spawn_detached(after_exit(std::process::id(), &bundle, &old, reopen)))
    }

    /// Why it can't be installed any more, if the app was moved or its folder changed since.
    pub(super) fn obstacle(&self) -> Option<&'static str> {
        if self.bundle.join("Contents/Info.plist").exists() {
            obstacle(&self.bundle)
        } else {
            Some(crate::i18n::tr_noop("Strazdas was moved while it was open. Quit it, open it from its new place and update again."))
        }
    }
}

/// Waits (a minute at most) for process `$1` to end, opens the app `$2` when `$4` is 1, and removes
/// the folder `$3`. The paths are arguments, never part of the script.
const AFTER_EXIT: &str = r#"n=0
while /bin/kill -0 "$1" 2>/dev/null && [ "$n" -lt 300 ]; do /bin/sleep 0.2; n=$((n+1)); done
[ "$4" = 1 ] && /usr/bin/open -n "$2"
/bin/rm -rf -- "$3""#;

fn after_exit(pid: u32, bundle: &Path, old: &Path, reopen: bool) -> std::process::Command {
    let mut shell = process::command("/bin/sh");
    shell.args(["-c", AFTER_EXIT, "strazdas-update"]).arg(pid.to_string()).arg(bundle).arg(old).arg(if reopen { "1" } else { "0" });
    // Not a member of this process's group, which a terminal or the system may end with it.
    std::os::unix::process::CommandExt::process_group(&mut shell, 0);
    shell
}

#[cfg(test)]
impl Staged {
    /// One with nothing in it, to follow the window with.
    pub(super) fn stand_in(version: &str) -> Self {
        let version = craft_update::parse_version(version).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("in use").join(APP);
        std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        std::fs::write(bundle.join("Contents/Info.plist"), "").unwrap();
        Self { version, bundle, dir }
    }

    /// The person moves the app elsewhere.
    pub(super) fn move_away(&self) {
        std::fs::remove_dir_all(&self.bundle).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the app at `at`: a sealed bundle of `version` whose program prints it.
    fn app(at: &Path, version: &str, id: &str) {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleExecutable</key><string>Strazdas</string><key>FigCraftVersion</key><string>{version}</string></dict></plist>"#
        );
        std::fs::write(at.join("Contents/Info.plist"), plist).unwrap();
        std::fs::copy("/usr/bin/true", at.join("Contents/MacOS/Strazdas")).unwrap();
        process::run("/usr/bin/codesign", &["--force", "--sign", "-", at.to_str().unwrap()], TOOL_LIMIT).unwrap();
    }

    /// The archive of a new app, made as `cargo xtask strazdas pack` makes it.
    fn archive(dir: &Path, version: &str, id: &str, spoil: impl Fn(&Path)) -> PathBuf {
        let (source, zip) = (dir.join(APP), dir.join("new.zip"));
        app(&source, version, id);
        spoil(&source);
        process::run("/usr/bin/ditto", &["-c", "-k", "--keepParent", source.to_str().unwrap(), zip.to_str().unwrap()], TOOL_LIMIT).unwrap();
        zip
    }

    fn v(text: &str) -> Version {
        craft_update::parse_version(text).unwrap()
    }

    const ID: &str = "local.strazdas.test";

    #[test]
    fn a_new_version_takes_the_old_ones_place_and_leaves_nothing_behind() {
        let (apps, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let bundle = apps.path().join("My Strazdas's copy.app");
        app(&bundle, "1.0.0", ID);
        let staged = stage(&archive(made.path(), "1.1.0", ID, |_| {}), &bundle, &v("1.1.0")).unwrap();
        assert_eq!(version_of(&bundle), Some(v("1.0.0")), "nothing changes while the app runs");
        staged.exchange().unwrap();
        assert_eq!(version_of(&bundle), Some(v("1.1.0")));
        // The shell that ends the job, for a process that is gone already.
        let old = staged.dir.keep();
        let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        gone.wait().unwrap();
        assert!(after_exit(gone.id(), &bundle, &old, false).status().unwrap().success());
        let left: Vec<_> = std::fs::read_dir(apps.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["My Strazdas's copy.app"]);
    }

    #[test]
    fn a_download_that_isnt_the_promised_app_is_refused_and_removed() {
        let spoiled = |app: &Path| std::fs::write(app.join("Contents/MacOS/Strazdas"), b"#!/bin/sh\necho no\n").unwrap();
        type Spoil = Box<dyn Fn(&Path)>;
        let cases: [(&str, &str, Spoil); 3] =
            [("1.1.0", "local.someone.else", Box::new(|_| {})), ("1.2.0", ID, Box::new(|_| {})), ("1.1.0", ID, Box::new(spoiled))];
        for (version, id, spoil) in cases {
            let (apps, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let bundle = apps.path().join(APP);
            app(&bundle, "1.0.0", ID);
            assert!(stage(&archive(made.path(), version, id, spoil), &bundle, &v("1.1.0")).is_err(), "{version} {id}");
            assert_eq!(version_of(&bundle), Some(v("1.0.0")));
            assert_eq!(std::fs::read_dir(apps.path()).unwrap().count(), 1, "nothing is left beside the app");
        }
    }

    #[test]
    fn an_app_for_a_newer_macos_is_refused() {
        let (apps, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let bundle = apps.path().join(APP);
        app(&bundle, "1.0.0", ID);
        for (needs, fits) in [("11.0", true), ("999.0", false)] {
            let need = |app: &Path| {
                let plist = app.join("Contents/Info.plist");
                let text = std::fs::read_to_string(&plist).unwrap();
                std::fs::write(&plist, text.replace("</dict>", &format!("<key>LSMinimumSystemVersion</key><string>{needs}</string></dict>")))
                    .unwrap();
                process::run("/usr/bin/codesign", &["--force", "--sign", "-", app.to_str().unwrap()], TOOL_LIMIT).unwrap();
            };
            let _ = std::fs::remove_dir_all(made.path().join(APP));
            let staged = stage(&archive(made.path(), "1.1.0", ID, need), &bundle, &v("1.1.0"));
            assert_eq!(staged.is_ok(), fits, "{needs}: {staged:?}");
        }
        assert!(numbers("15") == numbers("15.0") && numbers("9.10") > numbers("9.9"));
    }

    #[test]
    fn an_app_updated_meanwhile_is_not_taken_back() {
        let (apps, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let bundle = apps.path().join(APP);
        app(&bundle, "1.0.0", ID);
        let staged = stage(&archive(made.path(), "1.1.0", ID, |_| {}), &bundle, &v("1.1.0")).unwrap();
        std::fs::remove_dir_all(&bundle).unwrap();
        app(&bundle, "1.2.0", ID);
        staged.exchange().unwrap();
        assert_eq!(version_of(&bundle), Some(v("1.2.0")));
    }

    #[test]
    fn a_failed_exchange_keeps_the_only_copy() {
        let (apps, made) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let bundle = apps.path().join(APP);
        app(&bundle, "1.0.0", ID);
        let staged = stage(&archive(made.path(), "1.1.0", ID, |_| {}), &bundle, &v("1.1.0")).unwrap();
        std::fs::remove_dir_all(&bundle).unwrap();
        assert!(staged.finish(false).is_err());
        let kept = std::fs::read_dir(apps.path()).unwrap().flatten().next().unwrap().path();
        assert_eq!(version_of(&kept.join(APP)), Some(v("1.1.0")));
    }

    #[test]
    fn only_an_app_in_a_folder_of_its_own_updates_itself() {
        assert_eq!(bundle_of(Path::new("/Applications/Strazdas.app/Contents/MacOS/Strazdas")), Some(PathBuf::from("/Applications/Strazdas.app")));
        assert_eq!(bundle_of(Path::new("/src/target/debug/figcraft")), None);
        assert!(obstacle(Path::new("/private/var/folders/x/AppTranslocation/1/d/Strazdas.app")).is_some());
        assert!(obstacle(Path::new("/Volumes/Strazdas/Strazdas.app")).is_some());
        assert!(obstacle(Path::new("/System/Applications/Strazdas.app")).is_some(), "a folder it can't write in");
    }
}

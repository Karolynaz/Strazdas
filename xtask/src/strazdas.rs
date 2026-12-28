//! `cargo xtask strazdas …`: releases of Strazdas, the macOS edition, for its own updater
//! (`crates/ui-egui/src/strazdas_update.rs`).
//!
//! - `key`   make the signing key (once) and write its public half into the source. The private half
//!   stays in [`key_path`], readable by its owner only, and never goes into the repository
//! - `licences DIR`  write the licence texts the app must carry into `DIR` (the build script does)
//! - `pack`  put `target/Strazdas.app` in an archive and sign its description: `target/strazdas-release/`
//!   then holds the files to attach to the GitHub release

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest as _, Sha256};

#[path = "../../crates/ui-egui/src/strazdas_update/manifest.rs"]
mod manifest;

use manifest::{Archive, Manifest};

pub fn run(task: Option<&str>, option: Option<&str>) -> bool {
    let done = match task {
        Some("key") => key(option == Some("--replace")),
        Some("pack") => pack(),
        Some("licences") => option.ok_or_else(|| "licences needs a folder".to_string()).and_then(|to| licences(Path::new(to))),
        _ => Err("strazdas tasks: key, pack, licences DIR".into()),
    };
    match done {
        Ok(()) => true,
        Err(why) => {
            eprintln!("strazdas: {why}");
            false
        }
    }
}

type Done = Result<(), String>;

/// Whether another key stands in for the maintainer's ([`key_path`]).
fn is_trial() -> bool {
    std::env::var_os("STRAZDAS_SIGNING_KEY").is_some()
}

/// `STRAZDAS_SIGNING_KEY`, to try the packaging out with another key, else the maintainer's.
fn key_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("STRAZDAS_SIGNING_KEY") {
        return Ok(path.into());
    }
    let home = std::env::var_os("HOME").ok_or("no home folder")?;
    Ok(Path::new(&home).join("Library/Application Support/Strazdas Signing/strazdas-update.key"))
}

fn read_key(path: &Path) -> Result<Ed25519KeyPair, String> {
    let at = path.display();
    let mode = std::fs::metadata(path).map_err(|e| format!("no signing key at {at} ({e}): put your copy of it back there"))?.permissions();
    if mode.mode() & 0o077 != 0 {
        return Err(format!("{at} can be read by others: run `chmod 600` on it"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{at}: {e}"))?;
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|e| format!("{at} isn't a signing key ({e})"))
}

fn public_text(key: &Ed25519KeyPair) -> String {
    STANDARD.encode(key.public_key().as_ref())
}

/// Make the key unless there is one. Installed copies take updates signed with the key they were
/// built with only, so another one takes its place in the source only when told to (`replace`).
fn key(replace: bool) -> Done {
    let path = key_path()?;
    let to = super::root().join("crates/ui-egui/src/strazdas_update/update-key.pub");
    let built_in = std::fs::read_to_string(&to).unwrap_or_default();
    let kept = !is_trial() && !replace && !built_in.trim().is_empty();
    if kept && !path.exists() {
        return Err(format!(
            "Strazdas has a key already, but its private half isn't at {}: put your copy of it back there. If it is lost, `cargo xtask strazdas key --replace` makes another, and everybody has to download the next version by hand",
            path.display()
        ));
    }
    if path.exists() {
        println!("There is a signing key already: {}", path.display());
    } else {
        let made = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|_| "couldn't make a key")?;
        let dir = path.parent().ok_or("the key has no folder")?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut file =
            std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(made.as_ref()).and_then(|()| file.sync_all()).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("Made the signing key {}", path.display());
        println!("Keep a copy somewhere safe and offline. Never put it in the repository or a release.");
    }
    let public = public_text(&read_key(&path)?);
    if is_trial() {
        println!("{public}");
        return Ok(());
    }
    if kept && public != built_in.trim() {
        return Err(format!("{} isn't the key Strazdas was built with: put the right one there, or use --replace", path.display()));
    }
    std::fs::write(&to, format!("{public}\n")).map_err(|e| format!("{}: {e}", to.display()))?;
    println!("Its public half is in {}", to.display());
    Ok(())
}

/// What `program` prints, trimmed.
fn output(program: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Write into `dir` the licence texts an app must carry: one file for each embedded font family and
/// one for the libraries compiled into the program.
fn licences(dir: &Path) -> Done {
    let err = |at: &Path, e: std::io::Error| format!("{}: {e}", at.display());
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| err(dir, e))?;
    let fonts = super::root().join("../craft-fonts/fonts");
    for family in std::fs::read_dir(&fonts).into_iter().flatten().flatten() {
        let from = family.path().join("OFL.txt");
        if from.is_file() {
            std::fs::copy(&from, dir.join(format!("font-{}.txt", family.file_name().to_string_lossy()))).map_err(|e| err(&from, e))?;
        }
    }
    let host = format!("{}-apple-darwin", std::env::consts::ARCH);
    let args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", &host];
    let out = Command::new("cargo").args(args).current_dir(super::root()).output().map_err(|e| format!("cargo: {e}"))?;
    let all: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let packages: BTreeMap<String, serde_json::Value> = list(&all["packages"]).into_iter().map(|p| (text(&p["id"]), p)).collect();
    let nodes: BTreeMap<String, serde_json::Value> = list(&all["resolve"]["nodes"]).into_iter().map(|n| (text(&n["id"]), n)).collect();
    // What the app is linked from: not what only its build or tests use.
    let mut todo: Vec<String> = packages.iter().filter(|(_, p)| p["name"] == "figcraft").map(|(id, _)| id.clone()).collect();
    let mut linked = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if linked.insert(id.clone()) {
            let deps = nodes.get(&id).map(|n| list(&n["deps"])).unwrap_or_default();
            todo.extend(deps.iter().filter(|d| list(&d["dep_kinds"]).iter().any(|k| k["kind"].is_null())).map(|d| text(&d["pkg"])));
        }
    }
    // Many libraries carry the same text: each is written once, under the names of all it covers.
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in linked.iter().filter_map(|id| packages.get(id)).filter(|p| !p["source"].is_null()) {
        let name = format!("{} {} ({}) {}", text(&p["name"]), text(&p["version"]), text(&p["license"]), text(&p["repository"]));
        let manifest = PathBuf::from(text(&p["manifest_path"]));
        let files = manifest.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten();
        let mut found = false;
        for file in files {
            let file_name = file.file_name().to_string_lossy().to_uppercase();
            let legal = ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"].iter().any(|n| file_name.starts_with(n));
            if legal && let Ok(words) = std::fs::read_to_string(file.path()) {
                texts.entry(words.trim().to_string()).or_default().push(name.clone());
                found = true;
            }
        }
        if !found {
            texts.entry(String::new()).or_default().push(name);
        }
    }
    let mut all = String::from("Libraries compiled into Strazdas and their licences. Their source code is at the addresses given.\n");
    for (words, names) in &texts {
        let words = if words.is_empty() { "(No licence file in the package: the licence named above applies.)" } else { words };
        all += &format!("\n{}\n{}\n\n{words}\n", "=".repeat(80), names.join("\n"));
    }
    let to = dir.join("libraries.txt");
    std::fs::write(&to, all).map_err(|e| err(&to, e))?;
    println!("Licences of {} libraries are in {}", linked.len(), dir.display());
    Ok(())
}

fn pack() -> Done {
    let trial = is_trial();
    let key = read_key(&key_path()?)?;
    let public = public_text(&key);
    if !trial && public != manifest::PUBLIC_KEY.trim() {
        return Err("the signing key isn't the one in update-key.pub, so no installed Strazdas would take this release".into());
    }
    let app = std::env::var_os("STRAZDAS_APP").map_or_else(|| super::root().join("target/Strazdas.app"), PathBuf::from);
    let plist = app.join("Contents/Info.plist");
    let version = output("/usr/bin/plutil", &["-extract".as_ref(), "FigCraftVersion".as_ref(), "raw".as_ref(), plist.as_ref()])?;
    if !trial && version != env!("CARGO_PKG_VERSION") {
        return Err(format!(
            "{} is {version}, not {}: build it again with packaging/macos/strazdas-local.sh",
            app.display(),
            env!("CARGO_PKG_VERSION")
        ));
    }
    output("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), app.as_ref()])?;
    let program = app.join("Contents/MacOS/Strazdas");
    // An app without this key in it could never update again.
    let built_in = std::fs::read(&program).map_err(|e| format!("{}: {e}", program.display()))?;
    if !trial && !built_in.windows(public.len()).any(|w| w == public.as_bytes()) {
        return Err(format!("{} was built with another update key: build it again with packaging/macos/strazdas-local.sh", app.display()));
    }
    let archs = output("/usr/bin/lipo", &["-archs".as_ref(), program.as_ref()])?;

    let out = std::env::var_os("STRAZDAS_RELEASE_DIR").map_or_else(|| super::root().join("target/strazdas-release"), PathBuf::from);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let kind = if archs.contains(' ') { "universal" } else { archs.as_str() };
    let name = format!("strazdas-{version}-macos-{kind}.zip");
    let zip = out.join(&name);
    let _ = std::fs::remove_file(&zip);
    output(
        "/usr/bin/ditto",
        &["-c".as_ref(), "-k".as_ref(), "--norsrc".as_ref(), "--noextattr".as_ref(), "--keepParent".as_ref(), app.as_ref(), zip.as_ref()],
    )?;
    let bytes = std::fs::read(&zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let sha256: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let files = archs
        .split(' ')
        .map(|arch| Archive { arch: arch.to_string(), name: name.clone(), size: bytes.len() as u64, sha256: sha256.clone() })
        .collect();
    let list = serde_json::to_vec_pretty(&Manifest { version: version.clone(), files }).map_err(|e| e.to_string())?;
    let signature = format!("{}\n", STANDARD.encode(key.sign(&manifest::signed_bytes(&list))));
    // As the app will read them.
    manifest::verify(&list, &signature, &public)?;
    for (name, bytes) in [(manifest::MANIFEST, list.as_slice()), (manifest::SIGNATURE, signature.as_bytes())] {
        std::fs::write(out.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    println!("Strazdas {version} for {archs} is in {}", out.display());
    println!("On GitHub, make a release with the tag v{version} and attach these three files:");
    println!("  {name}\n  {}\n  {}", manifest::MANIFEST, manifest::SIGNATURE);
    Ok(())
}

//! Strazdas's own updates (macOS): a check of its GitHub releases, a download checked against the
//! maintainer's signature ([`manifest`]), and an installation as the app quits ([`install`]).
//!
//! The rest of the suite updates through `craft_update::updater`, which installs only apps signed by
//! the ArtCraft team, so Strazdas keeps the check and the resumable download from there and does the
//! rest itself. Work runs on a thread; the window only shows where it stands.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use craft_update::http::Transfer;
use craft_update::protocol::{LatestRelease, PAUSED, Source as Origin};
use craft_update::source::{GitHubSource, ReleaseSource as _};
use craft_update::version::Version;
use craft_update::{Http, Paths, Stop};
use egui::{Context, vec2};

use crate::FigApp;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;

mod install;
mod manifest;

use install::Staged;

/// The kind of Mac this build runs on, as a release names it.
const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86_64" };

/// A newer release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    version: Version,
    tag: String,
    /// Its web page.
    page: String,
}

/// Where an update stands, and what the window shows.
#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Offered. `obstacle`: why this copy can't install it, so its page is offered instead.
    Available {
        found: Found,
        obstacle: Option<String>,
    },
    Downloading {
        found: Found,
        done: u64,
        total: u64,
    },
    /// Unpacked and checked.
    Preparing(Found),
    /// Installed when the app quits.
    Ready(Found, Staged),
    /// `found`: the release that failed to install, not the check.
    Failed {
        why: String,
        found: Option<Found>,
    },
}

/// What the worker says.
enum Event {
    Checked(Result<Option<(Found, Option<String>)>, String>),
    Progress { done: u64, total: u64 },
    Preparing,
    Staged(Result<Staged, String>),
}

/// Where releases come from (a stand-in in tests).
pub(crate) trait Source: Send + Sync {
    /// The newest release, when it is newer than this app.
    fn latest(&self) -> Result<Option<Found>, String>;
    /// Why this copy can't install a release itself.
    fn obstacle(&self) -> Option<String>;
    /// Remove what earlier updates that were cut off left on the disk.
    fn tidy(&self) {}
    /// Download, check and unpack `found`; `at` hears how it goes.
    fn fetch(&self, found: &Found, stop: &Stop, at: &mut dyn FnMut(Step)) -> Result<Staged, String>;
}

pub(crate) enum Step {
    Bytes { done: u64, total: u64 },
    Preparing,
}

/// The releases of [`crate::UPDATE_APP`]'s repository.
struct GitHub;

impl GitHub {
    fn http() -> Result<Http, String> {
        Http::new(&format!("{}/Update", crate::UPDATE_APP.name))
    }

    fn paths() -> Result<Paths, String> {
        Paths::for_app(&crate::UPDATE_APP)
    }

    /// The link of `name` in the release `found`: always this repository's own download.
    fn link(found: &Found, name: &str) -> Result<String, String> {
        craft_update::release::expected_download_url(crate::UPDATE_APP.repo, &found.tag, name).ok_or_else(|| "the release has an unusual name".into())
    }
}

impl Source for GitHub {
    fn latest(&self) -> Result<Option<Found>, String> {
        let releases = GitHubSource::new(Self::http()?, Self::paths()?.cache.join("releases.json"));
        let answer = releases.latest(crate::UPDATE_APP.repo, false);
        releases.save();
        // The last answer stands in when GitHub can't be reached: it may be long out of date, so it
        // never says that this version is the newest.
        let live = answer.source != Origin::Cache;
        let known = |found: Option<Found>| {
            if live || found.is_some() { Ok(found) } else { Err(tr("GitHub couldn't be reached. Check the connection and try again.").into()) }
        };
        match answer.latest {
            LatestRelease::Found(release) => known(newer(&release.tag, crate::UPDATE_APP.repo)),
            LatestRelease::None => known(None),
            LatestRelease::RateLimited => Err(tr("GitHub answers no more questions from this network for now. Try again later.").into()),
            LatestRelease::Failed(why) => Err(why),
        }
    }

    fn obstacle(&self) -> Option<String> {
        own_obstacle()
    }

    fn tidy(&self) {
        const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
        if let Ok(paths) = Self::paths() {
            craft_update::http::clean_downloads(&paths.downloads(), WEEK, WEEK);
        }
        if let Some(folder) = install::running_bundle().as_deref().and_then(std::path::Path::parent) {
            install::remove_stale(folder);
        }
    }

    fn fetch(&self, found: &Found, stop: &Stop, at: &mut dyn FnMut(Step)) -> Result<Staged, String> {
        fetch_from(&Self::http()?, &Self::paths()?, &|name| Self::link(found, name), manifest::PUBLIC_KEY, found, stop, at)
    }
}

/// The release tagged `tag` in `repo`, when it is a version newer than this app's.
fn newer(tag: &str, repo: &str) -> Option<Found> {
    let version = craft_update::parse_version(tag)?;
    let current = craft_update::parse_version(env!("CARGO_PKG_VERSION"))?;
    let page = format!("https://github.com/{repo}/releases/tag/{}", tag.replace('+', "%2B"));
    (version > current).then(|| Found { version, tag: tag.to_string(), page })
}

/// Why this copy can't install a release itself.
fn own_obstacle() -> Option<String> {
    match install::running_bundle() {
        Some(bundle) => install::obstacle(&bundle).map(|why| tr(why).to_string()),
        None => Some(tr("This copy of Strazdas isn't an installed app, so it can't update itself.").to_string()),
    }
}

/// A folder served on this computer in place of GitHub, to try an update out before its release is
/// published: `STRAZDAS_UPDATE_TEST` is its address and `STRAZDAS_UPDATE_TEST_KEY` the public key its files
/// are signed with. In developers' builds only: a released app has no such door.
#[cfg(debug_assertions)]
struct Local {
    base: String,
    key: String,
}

#[cfg(debug_assertions)]
impl Local {
    fn from_env() -> Option<Self> {
        let base = std::env::var("STRAZDAS_UPDATE_TEST").ok().filter(|url| craft_update::http::is_loopback(url))?;
        Some(Self { base, key: std::env::var("STRAZDAS_UPDATE_TEST_KEY").ok()? })
    }
}

#[cfg(debug_assertions)]
impl Source for Local {
    fn latest(&self) -> Result<Option<Found>, String> {
        let list = GitHub::http()?.get_text(&format!("{}/{}", self.base, manifest::MANIFEST))?.unwrap_or_default();
        let list: manifest::Manifest = serde_json::from_str(&list).map_err(|e| e.to_string())?;
        Ok(newer(&format!("v{}", list.version), crate::UPDATE_APP.repo))
    }

    fn obstacle(&self) -> Option<String> {
        own_obstacle()
    }

    fn fetch(&self, found: &Found, stop: &Stop, at: &mut dyn FnMut(Step)) -> Result<Staged, String> {
        fetch_from(&GitHub::http()?, &GitHub::paths()?, &|name| Ok(format!("{}/{name}", self.base)), &self.key, found, stop, at)
    }
}

/// Download `found` from where `link` says each of its files is, trusting only what `key` signed.
fn fetch_from(
    http: &Http,
    paths: &Paths,
    link: &dyn Fn(&str) -> Result<String, String>,
    key: &str,
    found: &Found,
    stop: &Stop,
    at: &mut dyn FnMut(Step),
) -> Result<Staged, String> {
    const SMALL: usize = 64 * 1024;
    /// One at a time: a cancelled download ends in its own time, and it uses the same files.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    stop.check()?;
    let bundle = install::running_bundle().ok_or("this copy isn't an installed app")?;
    let get = |name: &str| http.get_bytes(&link(name)?, SMALL)?.ok_or_else(|| format!("the release has no {name}"));
    let (list, signature) = (get(manifest::MANIFEST)?, get(manifest::SIGNATURE)?);
    let archive = archive_for(&list, &String::from_utf8_lossy(&signature), key, &found.version, ARCH)?;
    let file = paths.downloads().join(&archive.name);
    http.download(&link(&archive.name)?, &file, archive.size, &archive.sha256, stop, &mut |t| {
        let (Transfer::Bytes { done, total } | Transfer::Reconnecting { done, total }) = t;
        at(Step::Bytes { done, total });
    })
    .map_err(|why| if why == PAUSED { tr("The connection was lost. Try again to go on from where it stopped.").into() } else { why })?;
    stop.check()?;
    at(Step::Preparing);
    let staged = install::stage(&file, &bundle, &found.version);
    // Unpacked, or not what it should be: either way it isn't used again.
    let _ = std::fs::remove_file(&file);
    staged
}

/// The archive for this kind of Mac in a signed file list, which must be the one of `version`: an
/// older release's list, signed as it is, can't stand in for a newer one.
fn archive_for(list: &[u8], signature: &str, key: &str, version: &Version, arch: &str) -> Result<manifest::Archive, String> {
    let signed = manifest::verify(list, signature, key)?;
    if craft_update::parse_version(&signed.version).as_ref() != Some(version) {
        return Err("the release's file list is for another version".into());
    }
    signed.files.into_iter().find(|f| f.arch == arch).ok_or_else(|| "the release has no app for this kind of Mac".into())
}

/// Strazdas's updates in this run of the app.
pub(crate) struct Updates {
    source: Arc<dyn Source>,
    state: State,
    work: Option<Receiver<Event>>,
    stop: Arc<Stop>,
    /// The check at start ran, and the last update's outcome was read.
    started: bool,
    /// The person asked for the running check, so its answer shows whatever it is.
    asked: bool,
    /// Restart now was pressed: the new app opens once this one has quit.
    restart: bool,
    /// Asked for from a window: the main one, which shows the update, opens it.
    show: bool,
    /// Where this update's outcome is kept for the next start; `None` keeps none (tests).
    outcome: Option<PathBuf>,
}

impl Default for Updates {
    fn default() -> Self {
        #[cfg(debug_assertions)]
        if let Some(local) = Local::from_env() {
            return Self { outcome: outcome_path(), ..Self::new(Arc::new(local)) };
        }
        Self { outcome: outcome_path(), ..Self::new(Arc::new(GitHub)) }
    }
}

impl Updates {
    pub(crate) fn new(source: Arc<dyn Source>) -> Self {
        Self {
            source,
            state: State::Idle,
            work: None,
            stop: Arc::default(),
            started: false,
            asked: false,
            restart: false,
            show: false,
            outcome: None,
        }
    }

    /// Run `job` on a thread that reports to [`Self::poll`].
    fn work(&mut self, ctx: &Context, job: impl FnOnce(&dyn Source, &Stop, &dyn Fn(Event)) + Send + 'static) {
        let (tx, rx): (Sender<Event>, _) = channel();
        self.stop = Arc::default();
        let (source, stop, ctx) = (Arc::clone(&self.source), Arc::clone(&self.stop), ctx.clone());
        let started = std::thread::Builder::new().name("strazdas-update".into()).spawn(move || {
            let say = |event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            };
            job(&*source, &stop, &say);
        });
        match started {
            Ok(_) => self.work = Some(rx),
            Err(e) => self.state = State::Failed { why: e.to_string(), found: None },
        }
    }

    fn check(&mut self, ctx: &Context) {
        self.state = State::Checking;
        self.work(ctx, |source, _, say| {
            source.tidy();
            let latest = source.latest().map(|found| {
                found.map(|found| {
                    let obstacle = source.obstacle();
                    (found, obstacle)
                })
            });
            say(Event::Checked(latest));
        });
    }

    fn install(&mut self, ctx: &Context, found: Found) {
        self.state = State::Downloading { found: found.clone(), done: 0, total: 0 };
        self.work(ctx, move |source, stop, say| {
            let staged = source.fetch(&found, stop, &mut |step| {
                say(match step {
                    Step::Bytes { done, total } => Event::Progress { done, total },
                    Step::Preparing => Event::Preparing,
                });
            });
            say(Event::Staged(staged));
        });
    }

    /// Take in what the worker said. True when the window has something new to show.
    fn poll(&mut self) -> bool {
        let Some(rx) = self.work.take() else { return false };
        let mut show = false;
        loop {
            match rx.try_recv() {
                Ok(Event::Progress { done, total }) => {
                    if let State::Downloading { done: d, total: t, .. } = &mut self.state {
                        (*d, *t) = (done, total);
                    }
                }
                Ok(Event::Preparing) => {
                    if let State::Downloading { found, .. } = &self.state {
                        self.state = State::Preparing(found.clone());
                    }
                }
                Ok(Event::Checked(answer)) => {
                    let asked = std::mem::take(&mut self.asked);
                    self.state = match answer {
                        Ok(Some((found, obstacle))) => {
                            show = true;
                            State::Available { found, obstacle }
                        }
                        Ok(None) if asked => State::UpToDate,
                        Err(why) if asked => State::Failed { why, found: None },
                        Ok(None) => State::Idle,
                        Err(why) => {
                            log::info!("update check: {why}");
                            State::Idle
                        }
                    };
                    return show;
                }
                Ok(Event::Staged(staged)) => {
                    let found = match &self.state {
                        State::Downloading { found, .. } | State::Preparing(found) => Some(found.clone()),
                        _ => None,
                    };
                    self.state = match (staged, found) {
                        (Ok(staged), Some(found)) => State::Ready(found, staged),
                        (Ok(_), None) => State::Idle,
                        (Err(why), found) => State::Failed { why, found },
                    };
                    return true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.work = Some(rx);
                    return show;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.state = State::Failed { why: tr("The update stopped unexpectedly.").into(), found: None };
                    return true;
                }
            }
        }
    }

    /// Stop what is running and forget it.
    fn cancel(&mut self) {
        self.stop.cancel();
        self.work = None;
        self.asked = false;
        self.state = State::Idle;
    }

    /// The app is about to end: install what is ready. A failure is kept for the next start.
    pub(crate) fn finish(&mut self) {
        self.stop.pause();
        let State::Ready(_, staged) = std::mem::take(&mut self.state) else { return };
        let version = staged.version.to_string();
        let outcome = match staged.finish(self.restart) {
            Ok(()) => Outcome::Installed(version),
            Err(why) => {
                log::error!("update to {version}: {why}");
                Outcome::Failed(why)
            }
        };
        if let Some(path) = &self.outcome {
            outcome.write(path);
        }
    }
}

/// How the last update ended, for the next start to say.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Installed(String),
    Failed(String),
}

fn outcome_path() -> Option<PathBuf> {
    GitHub::paths().ok().map(|p| p.data.join("last-update.txt"))
}

impl Outcome {
    fn write(&self, path: &std::path::Path) {
        let text = match self {
            Self::Installed(version) => format!("installed\n{version}"),
            Self::Failed(why) => format!("failed\n{why}"),
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }

    /// Read once: the file goes.
    fn take(path: &std::path::Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let _ = std::fs::remove_file(path);
        match text.split_once('\n')? {
            ("installed", version) => Some(Self::Installed(version.trim().to_string())),
            ("failed", why) => Some(Self::Failed(why.trim().to_string())),
            _ => None,
        }
    }
}

/// Help ▸ Check for updates: show the window, and check unless something is under way already.
pub(crate) fn ask(app: &mut FigApp, ctx: &Context) {
    let Some(updates) = app.updates_rt.strazdas.as_mut() else { return };
    updates.show = true;
    if app.windows.current != 0 {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
    }
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    match updates.state {
        State::Checking => updates.asked = true,
        State::Idle | State::UpToDate | State::Failed { .. } | State::Available { .. } => {
            updates.asked = true;
            updates.check(ctx);
        }
        State::Downloading { .. } | State::Preparing(_) | State::Ready(..) => {}
    }
}

/// Each frame of the app: at the first, say how the last update went and check quietly; then follow
/// the work under way.
pub(crate) fn tick(app: &mut FigApp, ctx: &Context, startup_check: bool) {
    let Some(updates) = app.updates_rt.strazdas.as_mut() else { return };
    if startup_check && !std::mem::replace(&mut updates.started, true) {
        if matches!(updates.state, State::Idle) {
            updates.check(ctx);
        }
        match updates.outcome.as_deref().and_then(Outcome::take) {
            Some(Outcome::Installed(version)) if version == env!("CARGO_PKG_VERSION") => {
                app.toast(trf("Strazdas was updated to {version}", &[("version", &version)]));
            }
            Some(Outcome::Failed(why)) => app.show_error(trf("The update wasn't installed: {why}", &[("why", &why)])),
            _ => {}
        }
        return;
    }
    if updates.poll() | std::mem::take(&mut updates.show) {
        app.ui.update_window = true;
    }
    // The quit Restart now asked for was called off, in whichever of its questions.
    if updates.restart
        && !crate::windows::is_quitting(app)
        && let Some(updates) = app.updates_rt.strazdas.as_mut()
    {
        updates.restart = false;
    }
}

/// Restart now: quit, with everything a quit asks about, and open the new version.
fn restart(app: &mut FigApp, ctx: &Context) {
    app.ui.update_window = false;
    let Some(updates) = app.updates_rt.strazdas.as_mut() else { return };
    if let State::Ready(found, staged) = &updates.state
        && let Some(why) = staged.obstacle()
    {
        updates.state = State::Failed { why: tr(why).into(), found: Some(found.clone()) };
        app.ui.update_window = true;
        return;
    }
    // An image being edited asks what to do with its changes; the update waits meanwhile.
    if crate::photo::hold_close(app, ctx) {
        return;
    }
    match crate::windows::quit_whole(app, ctx) {
        Ok(()) => {
            if let Some(updates) = app.updates_rt.strazdas.as_mut() {
                updates.restart = true;
            }
        }
        Err(why) => app.show_error(why),
    }
}

/// What a button in the window does.
enum Press {
    Hide,
    Cancel,
    Check,
    Install(Found),
    Page(String),
    Restart,
}

/// `why`, which the updater writes as the end of a sentence, as one of its own.
fn sentence(why: &str) -> String {
    let mut letters = why.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let end = if why.ends_with(['.', '!', '?', ')']) { "" } else { "." };
    format!("{first}{}{end}", letters.as_str())
}

const W: f32 = 340.0;

/// The update window.
pub(crate) fn window(app: &mut FigApp, ctx: &Context) {
    if !app.ui.update_window {
        return;
    }
    let Some(updates) = app.updates_rt.strazdas.as_ref() else { return };
    let t = Tokens::get(ctx);
    let mut open = true;
    let mut press = None;
    crate::dialogs::window(tr("Software update"), ctx).order(egui::Order::Foreground).open(&mut open).show(ctx, |ui| {
        ui.set_width(W);
        press = body(ui, &t, &updates.state);
    });
    if !open {
        press = Some(Press::Hide);
    }
    let Some(press) = press else { return };
    let Some(updates) = app.updates_rt.strazdas.as_mut() else { return };
    match press {
        // Whatever is under way goes on, and shows again when it is done.
        Press::Hide => app.ui.update_window = false,
        Press::Cancel => {
            updates.cancel();
            app.ui.update_window = false;
        }
        Press::Check => {
            updates.asked = true;
            updates.check(ctx);
        }
        Press::Install(found) => updates.install(ctx, found),
        Press::Page(url) => {
            app.ui.update_window = false;
            app.services.open_url(&url);
        }
        Press::Restart => restart(app, ctx),
    }
}

fn body(ui: &mut egui::Ui, t: &Tokens, state: &State) -> Option<Press> {
    let current = env!("CARGO_PKG_VERSION");
    let (title, note, bar) = match state {
        State::Idle | State::Checking => (tr("Checking for updates…").to_string(), String::new(), Some(None)),
        State::UpToDate => (trf("Strazdas {version} is the newest version.", &[("version", &current)]), String::new(), None),
        State::Available { found, obstacle } => (
            trf("Strazdas {version} is available", &[("version", &found.version)]),
            obstacle.clone().unwrap_or_else(|| trf("You have {version}. Your files stay as they are.", &[("version", &current)])),
            None,
        ),
        State::Downloading { found, done, total } => {
            let size = crate::dialogs::plugins_ui::size;
            let so_far = if *total > 0 { trf("{done} of {total}", &[("done", &size(*done)), ("total", &size(*total))]) } else { String::new() };
            (trf("Downloading Strazdas {version}…", &[("version", &found.version)]), so_far, Some((*total > 0).then(|| *done as f32 / *total as f32)))
        }
        State::Preparing(found) => (trf("Preparing Strazdas {version}…", &[("version", &found.version)]), String::new(), Some(None)),
        State::Ready(found, _) => (
            trf("Strazdas {version} is ready", &[("version", &found.version)]),
            tr("Restart to use it now, or it is installed when you quit.").to_string(),
            None,
        ),
        State::Failed { why, found } => (
            if found.is_some() { tr("The update wasn't installed").to_string() } else { tr("Couldn't check for updates").to_string() },
            sentence(why),
            None,
        ),
    };
    ui.horizontal(|ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(48.0, 48.0), egui::Sense::hover());
        crate::theme::paint_app_icon(ui, icon);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.add_space(4.0);
            let said = ui.label(egui::RichText::new(&title).font(semibold(13.0)).color(t.text));
            crate::a11y::status(&said, &title, &note);
            if !note.is_empty() {
                ui.label(egui::RichText::new(&note).font(regular(11.0)).color(t.text_secondary));
            }
            if let State::Available { found, .. } = state
                && ui.link(egui::RichText::new(tr("What's new")).font(regular(11.0)).color(t.accent_text)).clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&found.page));
            }
        });
    });
    if let Some(done) = bar {
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(vec2(W, 4.0), egui::Sense::hover());
        crate::live::paint_upload_bar(ui.painter(), r, done, t);
    }
    ui.add_space(16.0);
    let button = |ui: &mut egui::Ui, label: &str, primary: bool| widgets::dialog_button(ui, label, primary, true).clicked();
    widgets::dialog_answers(ui, |ui| match state {
        State::Idle | State::Checking | State::Downloading { .. } | State::Preparing(_) => button(ui, tr("Cancel"), false).then_some(Press::Cancel),
        State::UpToDate => button(ui, tr("OK"), true).then_some(Press::Hide),
        State::Available { found, obstacle } => {
            let go = if obstacle.is_none() {
                button(ui, tr("Install"), true).then(|| Press::Install(found.clone()))
            } else {
                button(ui, tr("Open download page"), true).then(|| Press::Page(found.page.clone()))
            };
            go.or(button(ui, tr("Later"), false).then_some(Press::Hide))
        }
        State::Ready(..) => button(ui, tr("Restart now"), true).then_some(Press::Restart).or(button(ui, tr("Later"), false).then_some(Press::Hide)),
        State::Failed { found, .. } => {
            let again = button(ui, tr("Try again"), true).then(|| found.clone().map_or(Press::Check, Press::Install));
            let page = found.as_ref().and_then(|f| button(ui, tr("Open download page"), false).then(|| Press::Page(f.page.clone())));
            again.or(page).or(button(ui, tr("Close"), false).then_some(Press::Hide))
        }
    })
}

#[cfg(test)]
mod tests;

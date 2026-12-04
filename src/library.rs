//! The library: every application of the catalogue with what is known about it
//! (installed version, latest version, what is being done to it right now).
//!
//! The interface reads a [`State`] and asks for things to be done; the work
//! (network, installers) happens on other threads, which update the state and
//! wake the interface up.

use crate::i18n::{tr, trf};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use crate::catalog::{self, Catalog, CatalogEntry, Extra, DATA_FOLDER, OWNER, OWN_REPO};
use crate::installed::{self, Installed};
use crate::net::{self, Endpoints, Http, NetError};
use crate::releases::{self, Release};
use crate::version;

/// What is being done to an application at this moment.
#[derive(Clone, Debug, PartialEq)]
pub enum Activity {
    Idle,
    Downloading { received: u64, total: u64 },
    Installing,
    Uninstalling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    UpToDate,
    UpdateAvailable,
}

/// An optional download of an application, as it is on this computer.
#[derive(Clone, Debug, Default)]
pub struct ExtraState {
    /// The file is where the application looks for it.
    pub present: bool,
    /// Bytes received and total, while it downloads.
    pub downloading: Option<(u64, u64)>,
    pub error: Option<String>,
    cancel: Arc<AtomicBool>,
}

/// What the user chose when installing an application for the first time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstallChoices {
    /// The tasks of the installer to do; `None` leaves it to the installer
    /// (an update keeps what was chosen the first time).
    pub tasks: Option<Vec<String>>,
    /// Identifiers of the optional downloads to fetch once installed.
    pub extras: Vec<String>,
    /// For every user of the computer or only for this one; `None` leaves it
    /// to the installer (an update keeps how it was installed).
    pub all_users: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct AppState {
    pub entry: CatalogEntry,
    pub installed: Option<Installed>,
    /// Latest published version, once it has been looked up.
    pub latest: Option<Release>,
    /// The repository answered and has no version published yet.
    pub unpublished: bool,
    pub activity: Activity,
    /// Why the last thing asked for did not work.
    pub error: Option<String>,
    /// One per optional download of the entry, in the same order.
    pub extras: Vec<ExtraState>,
    cancel: Arc<AtomicBool>,
}

/// Where an optional download goes: inside the data folder of the applications.
fn extra_path(data_root: Option<&PathBuf>, extra: &Extra) -> Option<PathBuf> {
    let mut path = data_root?.join(DATA_FOLDER);
    path.extend(extra.destination.split(['\\', '/']));
    Some(path)
}

/// The applications take a file of the announced size as downloaded.
fn extra_present(data_root: Option<&PathBuf>, extra: &Extra) -> bool {
    extra_path(data_root, extra)
        .and_then(|path| std::fs::metadata(path).ok())
        .is_some_and(|file| file.is_file() && file.len() == extra.size)
}

impl AppState {
    fn new(entry: CatalogEntry, data_root: Option<&PathBuf>) -> Self {
        let installed = if entry.upcoming() { None } else { installed::find(&entry.installer_id) };
        let extras = entry
            .extras
            .iter()
            .map(|extra| ExtraState { present: extra_present(data_root, extra), ..Default::default() })
            .collect();
        AppState {
            entry,
            installed,
            extras,
            latest: None,
            unpublished: false,
            activity: Activity::Idle,
            error: None,
            cancel: Arc::default(),
        }
    }

    pub fn status(&self) -> Status {
        match (&self.installed, &self.latest) {
            (None, _) => Status::NotInstalled,
            (Some(installed), Some(latest)) if version::is_newer(&latest.version, &installed.version) => {
                Status::UpdateAvailable
            }
            _ => Status::UpToDate,
        }
    }

    pub fn busy(&self) -> bool {
        self.activity != Activity::Idle
    }

    /// The program to open, if the application is installed.
    pub fn executable(&self) -> Option<PathBuf> {
        let installed = self.installed.as_ref()?;
        let mut path = installed.location.clone();
        path.extend(self.entry.executable.split(['\\', '/']));
        Some(path)
    }
}

/// SharkTools' own update.
#[derive(Clone, Debug, Default)]
pub struct OwnUpdate {
    /// A version later than the one running.
    pub latest: Option<Release>,
    /// Bytes received and total, while its installer downloads.
    pub downloading: Option<(u64, u64)>,
    /// The installer, downloaded and verified: SharkTools must close to run it.
    pub ready: Option<PathBuf>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct State {
    pub apps: Vec<AppState>,
    pub own: OwnUpdate,
    /// A search for updates is in progress.
    pub checking: bool,
    pub last_check: Option<SystemTime>,
    /// Why the last search failed, if it did.
    pub check_error: Option<String>,
}

impl State {
    pub fn app(&self, id: &str) -> Option<&AppState> {
        self.apps.iter().find(|app| app.entry.id == id)
    }

    pub fn updates_available(&self) -> usize {
        self.apps.iter().filter(|app| app.status() == Status::UpdateAvailable).count()
    }
}

/// An update found by a search that had not been seen before.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub version: String,
}

/// Every update waiting right now, the one of SharkTools included.
pub fn pending(state: &State) -> Vec<Found> {
    let apps = state
        .apps
        .iter()
        .filter(|app| app.status() == Status::UpdateAvailable)
        .filter_map(|app| Some(Found { name: app.entry.name.clone(), version: app.latest.as_ref()?.version.clone() }));
    let own = state.own.latest.iter().map(|release| Found { name: "SharkTools".into(), version: release.version.clone() });
    apps.chain(own).collect()
}

/// Title and text of the notification that tells about these updates.
pub fn announce(found: &[Found]) -> Option<(String, String)> {
    let names: Vec<String> = found.iter().map(|found| format!("{} {}", found.name, found.version)).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some((tr("Hay una actualización", "There is an update").into(), trf("{} está disponible.", "{} is available.", &[one]))),
        [rest @ .., last] => {
            Some((
                tr("Hay actualizaciones", "There are updates").into(),
                trf("{} y {} están disponibles.", "{} and {} are available.", &[&rest.join(", "), last]),
            ))
        }
    }
}

/// Title and text of the notification that tells what was updated by itself.
pub fn announce_updated(updated: &[Found]) -> Option<(String, String)> {
    let names: Vec<String> = updated.iter().map(|found| format!("{} {}", found.name, found.version)).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some((tr("Aplicación actualizada", "Application updated").into(), trf("{} ya está instalada.", "{} is now installed.", &[one]))),
        [rest @ .., last] => {
            Some((
                tr("Aplicaciones actualizadas", "Applications updated").into(),
                trf("{} y {} ya están instaladas.", "{} and {} are now installed.", &[&rest.join(", "), last]),
            ))
        }
    }
}

struct Inner {
    state: Mutex<State>,
    /// `id versión` of the updates already reported by [`Library::check`].
    reported: Mutex<HashSet<String>>,
    http: Http,
    endpoints: Endpoints,
    cache_dir: Option<PathBuf>,
    /// The user's application data folder, where optional downloads go.
    data_root: Option<PathBuf>,
    own_version: String,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Library {
    inner: Arc<Inner>,
}

/// How long a downloaded icon is used before asking for it again, in case the
/// application changed it.
pub const ICON_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// `sharkviewer-1a2b3c4d5e6f7a8b.png`: the application and its icon's address.
fn icon_file_name(id: &str, url: &str) -> String {
    // FNV-1a: stable between runs and versions, unlike the standard hasher.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    format!("{id}-{hash:016x}.png")
}

fn cached_catalog_name(own_version: &str) -> String {
    // One per version of SharkTools: a newer SharkTools starts from its own list.
    format!("catalogo-{own_version}.json")
}

impl Library {
    /// `wake` is called (from any thread) whenever the state changes.
    pub fn new(endpoints: Endpoints, cache_dir: Option<PathBuf>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_version(endpoints, cache_dir, crate::settings::data_root(), env!("CARGO_PKG_VERSION"), wake)
    }

    pub fn with_version(
        endpoints: Endpoints,
        cache_dir: Option<PathBuf>,
        data_root: Option<PathBuf>,
        own_version: &str,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let catalog = cache_dir
            .as_ref()
            .and_then(|dir| std::fs::read_to_string(dir.join(cached_catalog_name(own_version))).ok())
            .and_then(|text| catalog::parse(&text).ok())
            .filter(|catalog| !catalog.apps.is_empty())
            .unwrap_or_else(catalog::embedded);
        let state = State {
            apps: catalog.apps.into_iter().map(|entry| AppState::new(entry, data_root.as_ref())).collect(),
            own: OwnUpdate::default(),
            checking: false,
            last_check: None,
            check_error: None,
        };
        Library {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                reported: Mutex::default(),
                http: Http::new(),
                endpoints,
                cache_dir,
                data_root,
                own_version: own_version.to_string(),
                wake: Box::new(wake),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A copy of the state, to draw it.
    pub fn snapshot(&self) -> State {
        self.lock().clone()
    }

    pub fn own_version(&self) -> &str {
        &self.inner.own_version
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        (self.inner.wake)();
    }

    fn update_app(&self, id: &str, change: impl FnOnce(&mut AppState)) {
        self.update(|state| {
            if let Some(app) = state.apps.iter_mut().find(|app| app.entry.id == id) {
                change(app);
            }
        });
    }

    fn downloads_dir(&self) -> Result<PathBuf, String> {
        self.inner
            .cache_dir
            .as_ref()
            .map(|dir| dir.join("descargas"))
            .ok_or_else(|| tr("No hay carpeta donde guardar la descarga.", "There is no folder to save the download in.").to_string())
    }

    /// Looks again at what is installed (an application may have been installed
    /// or removed outside SharkTools).
    pub fn refresh_installed(&self) {
        let mut changed = false;
        {
            let mut state = self.lock();
            for app in state.apps.iter_mut().filter(|app| !app.busy() && !app.entry.upcoming()) {
                let installed = installed::find(&app.entry.installer_id);
                if installed != app.installed {
                    app.installed = installed;
                    changed = true;
                }
                for (extra, state) in app.entry.extras.iter().zip(app.extras.iter_mut()) {
                    let present = extra_present(self.inner.data_root.as_ref(), extra);
                    if state.downloading.is_none() && state.present != present {
                        state.present = present;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            (self.inner.wake)();
        }
    }

    // ---- Looking for updates ----

    fn apply_catalog(&self, catalog: Catalog) {
        let data_root = self.inner.data_root.as_ref();
        self.update(|state| {
            let mut previous = std::mem::take(&mut state.apps);
            for entry in catalog.apps {
                let kept = previous.iter().position(|app| app.entry.id == entry.id).map(|i| previous.remove(i));
                state.apps.push(match kept {
                    // Same installer and same optional downloads: only the texts changed.
                    Some(mut app) if app.entry.installer_id == entry.installer_id && app.entry.extras == entry.extras => {
                        app.entry = entry;
                        app
                    }
                    Some(app) if app.extras.iter().any(|extra| extra.downloading.is_some()) => app,
                    Some(app) => AppState { latest: app.latest, unpublished: app.unpublished, ..AppState::new(entry, data_root) },
                    None => AppState::new(entry, data_root),
                });
            }
            // An application in the middle of something stays until it finishes.
            state.apps.extend(previous.into_iter().filter(AppState::busy));
        });
    }

    fn refresh_catalog(&self) {
        let url = format!("{}/{OWNER}/{OWN_REPO}/main/catalogo.json", self.inner.endpoints.raw);
        let Ok(text) = self.inner.http.get_text(&url) else { return };
        let Ok(catalog) = catalog::parse(&text) else { return };
        if catalog.apps.is_empty() {
            return;
        }
        if let Some(dir) = &self.inner.cache_dir {
            let _ = std::fs::write(dir.join(cached_catalog_name(&self.inner.own_version)), &text);
        }
        self.apply_catalog(catalog);
    }

    /// Looks for the latest version of everything and waits for the answer.
    /// Returns the updates that had not been reported before.
    pub fn check(&self) -> Vec<Found> {
        {
            let mut state = self.lock();
            if state.checking {
                return Vec::new();
            }
            state.checking = true;
        }
        (self.inner.wake)();

        self.refresh_catalog();
        self.refresh_installed();

        let entries: Vec<CatalogEntry> =
            self.lock().apps.iter().filter(|app| !app.entry.upcoming()).map(|app| app.entry.clone()).collect();
        let mut first_error = None;
        for entry in entries {
            match releases::latest(&self.inner.http, &self.inner.endpoints, &entry.repo) {
                Ok(release) => self.update_app(&entry.id, |app| {
                    app.unpublished = release.is_none();
                    app.latest = release;
                }),
                Err(error) => first_error = first_error.or(Some(error.to_string())),
            }
        }
        match releases::latest(&self.inner.http, &self.inner.endpoints, OWN_REPO) {
            Ok(release) => {
                let newer = release.filter(|release| version::is_newer(&release.version, &self.inner.own_version));
                self.update(|state| {
                    if state.own.latest.as_ref().map(|r| &r.version) != newer.as_ref().map(|r| &r.version) {
                        state.own.ready = None;
                    }
                    state.own.latest = newer;
                });
            }
            Err(error) => first_error = first_error.or(Some(error.to_string())),
        }

        let mut found = Vec::new();
        self.update(|state| {
            state.checking = false;
            state.check_error = first_error;
            if state.check_error.is_none() {
                state.last_check = Some(SystemTime::now());
            }
            let mut reported = self.inner.reported.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            for update in pending(state) {
                if reported.insert(format!("{} {}", update.name, update.version)) {
                    found.push(update);
                }
            }
        });
        found
    }

    /// Looks for updates without waiting.
    pub fn check_in_background(&self) {
        let library = self.clone();
        std::thread::spawn(move || {
            library.check();
        });
    }

    // ---- Installing, updating, removing, opening ----

    /// Downloads the latest installer of an application and runs it, then
    /// fetches the optional downloads chosen. Installing and updating are the
    /// same thing: the installer replaces what is there.
    pub fn install(&self, id: &str, choices: InstallChoices) {
        let Some(cancel) = self.begin(id, Activity::Downloading { received: 0, total: 0 }) else { return };
        let library = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let result = library.install_blocking(&id, &cancel, &choices);
            let installed = result.is_ok();
            library.finish(&id, result);
            if installed {
                for extra in &choices.extras {
                    library.download_extra(&id, extra);
                }
            }
        });
    }

    /// Marks an application as busy; `None` if it already was or does not exist.
    fn begin(&self, id: &str, activity: Activity) -> Option<Arc<AtomicBool>> {
        let mut cancel = None;
        self.update(|state| {
            let found = state.apps.iter_mut().find(|app| app.entry.id == id && !app.busy() && !app.entry.upcoming());
            if let Some(app) = found {
                app.activity = activity;
                app.error = None;
                app.cancel = Arc::default();
                cancel = Some(app.cancel.clone());
            }
        });
        cancel
    }

    fn finish(&self, id: &str, result: Result<(), String>) {
        self.update_app(id, |app| {
            app.activity = Activity::Idle;
            app.installed = installed::find(&app.entry.installer_id);
            app.error = result.err();
        });
    }

    /// The whole installation, waiting for each step. Public so it can be tested.
    pub fn install_blocking(&self, id: &str, cancel: &AtomicBool, choices: &InstallChoices) -> Result<(), String> {
        let app = self.lock().app(id).cloned().ok_or_else(|| tr("Esa aplicación ya no está en la biblioteca.", "That application is no longer in the library.").to_string())?;
        // Never looked up (offline at the start, or installing straight away).
        let release = match app.latest.clone() {
            Some(release) => release,
            None => {
                let release = releases::latest(&self.inner.http, &self.inner.endpoints, &app.entry.repo)
                    .map_err(|error| error.to_string())?;
                self.update_app(id, |app| {
                    app.unpublished = release.is_none();
                    app.latest = release.clone();
                });
                release.ok_or_else(|| {
                    trf("{} todavía no tiene ninguna versión publicada.", "{} has no published version yet.", &[&app.entry.name])
                })?
            }
        };
        let installer = release
            .installer
            .as_ref()
            .ok_or_else(|| tr("Esta versión no trae instalador para Windows. Descárgala desde su página.", "This version has no installer for Windows. Download it from its page.").to_string())?;
        let sha256 = installer
            .sha256
            .as_deref()
            .ok_or_else(|| tr("Esta versión no se puede comprobar desde aquí. Descárgala desde su página.", "This version cannot be verified from here. Download it from its page.").to_string())?;
        if app.executable().is_some_and(|exe| installed::is_running(&exe)) {
            return Err(trf("Cierra {} antes de actualizarla.", "Close {} before updating it.", &[&app.entry.name]));
        }

        let file = self.downloads_dir()?.join(&installer.name);
        let total = installer.size;
        // A verified download left from before (the installation was cancelled).
        if net::file_sha256(&file).as_deref() != Some(sha256) {
            self.update_app(id, |app| app.activity = Activity::Downloading { received: 0, total });
            let mut last = 0u64;
            self.inner
                .http
                .download(&installer.url, &file, total, sha256, cancel, |received| {
                    // Tell the interface about once per percent.
                    if received == total || received - last >= (total / 100).max(1) {
                        last = received;
                        self.update_app(id, |app| app.activity = Activity::Downloading { received, total });
                    }
                })
                .map_err(|error| error.to_string())?;
        }

        self.update_app(id, |app| app.activity = Activity::Installing);
        installed::run_installer(&file, choices.tasks.as_deref(), choices.all_users)?;
        let _ = std::fs::remove_file(&file);
        match installed::find(&app.entry.installer_id) {
            Some(_) => Ok(()),
            None => Err(tr("El instalador terminó, pero la aplicación no aparece instalada.", "The installer finished, but the application does not show as installed.").into()),
        }
    }

    /// Installs every update waiting, one after another, and returns what was
    /// updated. An application that is open is left for another time: its
    /// installer would close it. One installed for every user is left for the
    /// user to update: Windows would ask for an administrator out of nowhere.
    pub fn auto_update(&self) -> Vec<Found> {
        let waiting: Vec<AppState> =
            self.lock().apps.iter().filter(|app| app.status() == Status::UpdateAvailable && !app.busy()).cloned().collect();
        let mut updated = Vec::new();
        for app in waiting {
            let id = &app.entry.id;
            if app.installed.as_ref().is_some_and(|installed| installed.all_users) {
                continue;
            }
            if app.executable().is_some_and(|exe| installed::is_running(&exe)) {
                continue;
            }
            let Some(cancel) = self.begin(id, Activity::Downloading { received: 0, total: 0 }) else { continue };
            let result = self.install_blocking(id, &cancel, &InstallChoices::default());
            if result.is_ok() {
                let version = app.latest.as_ref().map(|release| release.version.clone()).unwrap_or_default();
                updated.push(Found { name: app.entry.name.clone(), version });
            }
            self.finish(id, result);
        }
        updated
    }

    // ---- Optional downloads ----

    fn update_extra(&self, id: &str, extra_id: &str, change: impl FnOnce(&mut ExtraState)) {
        self.update_app(id, |app| {
            let index = app.entry.extras.iter().position(|extra| extra.id == extra_id);
            if let Some(state) = index.and_then(|index| app.extras.get_mut(index)) {
                change(state);
            }
        });
    }

    /// Fetches an optional download of an application, without waiting.
    pub fn download_extra(&self, id: &str, extra_id: &str) {
        let mut job = None;
        self.update_app(id, |app| {
            let Some(index) = app.entry.extras.iter().position(|extra| extra.id == extra_id) else { return };
            let state = &mut app.extras[index];
            if state.downloading.is_none() && !state.present {
                *state = ExtraState { downloading: Some((0, app.entry.extras[index].size)), ..Default::default() };
                job = Some((app.entry.extras[index].clone(), state.cancel.clone()));
            }
        });
        let Some((extra, cancel)) = job else { return };
        let (library, id) = (self.clone(), id.to_string());
        std::thread::spawn(move || {
            let result = library.download_extra_blocking(&id, &extra, &cancel);
            library.update_extra(&id, &extra.id, |state| {
                state.downloading = None;
                state.present = result.is_ok();
                // Cancelling is not an error to tell about.
                state.error = result.err().filter(|_| !cancel.load(Ordering::Relaxed));
            });
        });
    }

    fn download_extra_blocking(&self, id: &str, extra: &Extra, cancel: &AtomicBool) -> Result<(), String> {
        let path = extra_path(self.inner.data_root.as_ref(), extra).ok_or_else(|| tr("No hay carpeta donde guardar la descarga.", "There is no folder to save the download in.").to_string())?;
        let total = extra.size;
        let mut last = 0u64;
        self.inner
            .http
            .download(&extra.url, &path, total, &extra.sha256, cancel, |received| {
                if received == total || received - last >= (total / 200).max(1) {
                    last = received;
                    self.update_extra(id, &extra.id, |state| state.downloading = Some((received, total)));
                }
            })
            .map_err(|error| error.to_string())
    }

    pub fn cancel_extra(&self, id: &str, extra_id: &str) {
        self.update_extra(id, extra_id, |state| state.cancel.store(true, Ordering::Relaxed));
    }

    /// Deletes an optional download to free its space.
    pub fn remove_extra(&self, id: &str, extra_id: &str) {
        let extra = self.lock().app(id).and_then(|app| app.entry.extras.iter().find(|e| e.id == extra_id).cloned());
        let Some(extra) = extra else { return };
        let result = match extra_path(self.inner.data_root.as_ref(), &extra) {
            Some(path) if path.exists() => std::fs::remove_file(path).map_err(|error| trf("No se pudo quitar: {}", "Could not remove it: {}", &[&error.to_string()])),
            _ => Ok(()),
        };
        self.update_extra(id, extra_id, |state| {
            state.present = result.is_err() && state.present;
            state.error = result.err();
        });
    }

    /// Stops the download of an application, if there is one.
    pub fn cancel(&self, id: &str) {
        if let Some(app) = self.lock().app(id) {
            if matches!(app.activity, Activity::Downloading { .. }) {
                app.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn uninstall(&self, id: &str) {
        if self.begin(id, Activity::Uninstalling).is_none() {
            return;
        }
        let library = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let app = library.lock().app(&id).cloned();
            let result = match app {
                Some(app) => match &app.installed {
                    Some(_) if app.executable().is_some_and(|exe| installed::is_running(&exe)) => {
                        Err(trf("Cierra {} antes de desinstalarla.", "Close {} before uninstalling it.", &[&app.entry.name]))
                    }
                    Some(installed) => installed::uninstall(&app.entry.installer_id, installed),
                    None => Ok(()),
                },
                None => Ok(()),
            };
            library.finish(&id, result);
        });
    }

    /// Opens an installed application.
    pub fn launch(&self, id: &str) {
        let Some(app) = self.lock().app(id).cloned() else { return };
        let result = match app.executable() {
            Some(executable) => installed::launch(&executable),
            None => Err(tr("La aplicación no está instalada.", "The application is not installed.").into()),
        };
        // The folder may be gone: look again so the card tells the truth.
        self.update_app(id, |app| {
            app.error = result.err();
            if app.error.is_some() {
                app.installed = installed::find(&app.entry.installer_id);
            }
        });
    }

    pub fn clear_error(&self, id: &str) {
        self.update_app(id, |app| app.error = None);
    }

    // ---- SharkTools' own update ----

    /// Downloads the installer of the new SharkTools. When it is ready
    /// (`own.ready`), [`Library::start_own_update`] runs it.
    pub fn download_own_update(&self) {
        let mut release = None;
        self.update(|state| {
            if state.own.downloading.is_none() && state.own.ready.is_none() {
                release = state.own.latest.clone();
                if release.is_some() {
                    state.own.downloading = Some((0, 0));
                    state.own.error = None;
                }
            }
        });
        let Some(release) = release else { return };
        let library = self.clone();
        std::thread::spawn(move || {
            let result = library.download_own_blocking(&release);
            library.update(|state| {
                state.own.downloading = None;
                match result {
                    Ok(file) => state.own.ready = Some(file),
                    Err(error) => state.own.error = Some(error),
                }
            });
        });
    }

    fn download_own_blocking(&self, release: &Release) -> Result<PathBuf, String> {
        let installer = release
            .installer
            .as_ref()
            .ok_or_else(|| tr("Esta versión no trae instalador para Windows. Descárgala desde su página.", "This version has no installer for Windows. Download it from its page.").to_string())?;
        let sha256 = installer
            .sha256
            .as_deref()
            .ok_or_else(|| tr("Esta versión no se puede comprobar desde aquí. Descárgala desde su página.", "This version cannot be verified from here. Download it from its page.").to_string())?;
        let file = self.downloads_dir()?.join(&installer.name);
        if net::file_sha256(&file).as_deref() == Some(sha256) {
            return Ok(file);
        }
        let total = installer.size;
        let never = AtomicBool::new(false);
        let mut last = 0u64;
        self.inner
            .http
            .download(&installer.url, &file, total, sha256, &never, |received| {
                if received == total || received - last >= (total / 100).max(1) {
                    last = received;
                    self.update(|state| state.own.downloading = Some((received, total)));
                }
            })
            .map_err(|error: NetError| error.to_string())?;
        Ok(file)
    }

    /// Starts the downloaded installer of SharkTools. On success SharkTools has
    /// to close right away: the installer replaces it and opens it again.
    pub fn start_own_update(&self) -> Result<(), String> {
        let file = self.lock().own.ready.clone().ok_or_else(|| tr("La actualización aún no está descargada.", "The update is not downloaded yet.").to_string())?;
        let result = installed::start_installer(&file);
        if let Err(error) = &result {
            self.update(|state| state.own.error = Some(error.clone()));
        }
        result
    }

    /// The PNG icon of an application whose icon is not inside SharkTools:
    /// from the cache, or downloaded once. Waits for the network.
    pub fn fetch_icon(&self, id: &str) -> Option<Vec<u8>> {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
        let url = self.lock().app(id)?.entry.icon_url.clone();
        if url.is_empty() {
            return None;
        }
        // Named after the address too: a new address in the catalogue is a new icon.
        let folder = self.inner.cache_dir.as_ref().map(|dir| dir.join("iconos"));
        let cached = folder.as_ref().map(|folder| folder.join(icon_file_name(id, &url)));
        let saved = cached.as_ref().and_then(|file| std::fs::read(file).ok()).filter(|bytes| bytes.starts_with(PNG));
        let fresh = cached
            .as_ref()
            .and_then(|file| std::fs::metadata(file).and_then(|meta| meta.modified()).ok())
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age < ICON_MAX_AGE);
        if saved.is_some() && fresh {
            return saved;
        }
        // Without an answer, the saved one is still better than nothing.
        if !self.inner.endpoints.allows_download(&url) {
            return saved;
        }
        let Some(bytes) = self.inner.http.get_bytes(&url, 1024 * 1024).ok().filter(|bytes| bytes.starts_with(PNG)) else {
            return saved;
        };
        if let (Some(folder), Some(file)) = (&folder, &cached) {
            let _ = std::fs::create_dir_all(folder);
            // The icons this application had before, at other addresses.
            if let Ok(entries) = std::fs::read_dir(folder) {
                let prefix = format!("{id}-");
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let old = name == format!("{id}.png") || (name.starts_with(&prefix) && name.ends_with(".png"));
                    if old && entry.path() != *file {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
            let _ = std::fs::write(file, &bytes);
        }
        Some(bytes)
    }

    /// Page with the releases of an application, to download by hand.
    pub fn release_page(&self, id: &str) -> Option<String> {
        let state = self.lock();
        let app = state.app(id)?;
        Some(match &app.latest {
            Some(release) if !release.page_url.is_empty() => release.page_url.clone(),
            _ => releases::releases_page(&app.entry.repo),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_updates_in_plain_words() {
        let found = |name: &str, version: &str| Found { name: name.into(), version: version.into() };
        assert_eq!(announce(&[]), None);
        assert_eq!(
            announce(&[found("SharkCut", "0.2.0")]),
            Some(("Hay una actualización".into(), "SharkCut 0.2.0 está disponible.".into()))
        );
        assert_eq!(
            announce(&[found("SharkCut", "0.2.0"), found("SharkPaint", "0.1.7"), found("SharkTools", "0.1.1")]).unwrap().1,
            "SharkCut 0.2.0, SharkPaint 0.1.7 y SharkTools 0.1.1 están disponibles."
        );
    }
}

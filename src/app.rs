//! The window of SharkTools: the library of applications and the settings.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, vec2, Align, Color32, Layout, RichText, Ui, ViewportCommand};
use sharktools::library::{self, Activity, AppState, InstallChoices, Library, State, Status};
use sharktools::net::Endpoints;
use sharktools::notes;
use sharktools::settings::{self, Settings, CHECK_INTERVAL_HOURS};
use sharktools::{autostart, catalog};

use crate::shell::{self, Signals, Tray};
use crate::theme;
use crate::widgets::{self, ButtonKind};

const CARD_HEIGHT: f32 = 226.0;
const CARD_MIN_WIDTH: f32 = 360.0;
const CARD_GAP: f32 = 8.0;
/// Height of the row of buttons at the bottom of a card.
const ACTIONS_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Library,
    Settings,
}

#[derive(Clone, PartialEq)]
enum Dialog {
    /// What is new in the latest version of an application.
    Notes(String),
    /// What is new in the latest SharkTools.
    OwnNotes,
    ConfirmUninstall(String),
    /// What to install with an application, before installing it.
    Install(String),
    /// The optional downloads of an installed application.
    Extras(String),
}

/// An icon that does not come inside SharkTools.
enum RemoteIcon {
    Loading,
    Ready(Arc<[u8]>),
    Missing,
}

type IconInbox = Arc<Mutex<Vec<(String, Option<Vec<u8>>)>>>;

pub struct SharkToolsApp {
    library: Library,
    settings: Arc<Mutex<Settings>>,
    signals: Arc<Signals>,
    /// The window is hidden and SharkTools lives in the notification area.
    hidden: Arc<AtomicBool>,
    tray: Option<Tray>,
    _instance: shell::Instance,
    page: Page,
    dialog: Option<Dialog>,
    /// Closing for real: the next close request is not turned into hiding.
    quitting: bool,
    autostart: bool,
    autostart_error: Option<String>,
    /// The user asked to update SharkTools: run the installer once downloaded.
    own_update_wanted: bool,
    icons: HashMap<String, RemoteIcon>,
    icon_inbox: IconInbox,
    tray_tooltip: String,
    was_focused: bool,
    /// What is ticked in the installation dialog, by `tarea:id` or `extra:id`.
    picks: HashMap<String, bool>,
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
}

fn ago(time: SystemTime) -> String {
    let minutes = time.elapsed().map(|elapsed| elapsed.as_secs() / 60).unwrap_or(0);
    match minutes {
        0 => "hace un momento".into(),
        1..=59 => format!("hace {minutes} min"),
        _ => format!("hace {} h", minutes / 60),
    }
}

impl SharkToolsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, instance: shell::Instance, start_hidden: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install(&ctx);
        egui_extras::install_image_loaders(&ctx);

        let settings = Arc::new(Mutex::new(Settings::load()));
        let signals = Arc::new(Signals::default());
        let cache = settings::cache_dir();
        let wake = ctx.clone();
        let library = Library::new(Endpoints::from_env(), cache.clone(), move || wake.request_repaint());

        // The icon Windows shows on notifications has to be a file.
        let icon_file = cache.map(|dir| dir.join("sharktools.png"));
        if let Some(file) = &icon_file {
            let _ = std::fs::write(file, include_bytes!("../assets/icons/sharktools.png"));
        }
        shell::register_notifications(icon_file.as_deref());

        let tray = Tray::new(signals.clone(), ctx.clone());
        instance.listen(signals.clone(), ctx.clone());
        let hidden = Arc::new(AtomicBool::new(start_hidden && tray.is_some()));
        if start_hidden && tray.is_none() {
            // Nowhere to come back from: show the window after all.
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        }
        Self::watch_for_updates(library.clone(), settings.clone(), hidden.clone());

        SharkToolsApp {
            library,
            settings,
            signals,
            hidden,
            tray,
            _instance: instance,
            page: Page::Library,
            dialog: None,
            quitting: false,
            autostart: autostart::is_enabled(),
            autostart_error: None,
            own_update_wanted: false,
            icons: HashMap::new(),
            icon_inbox: Arc::default(),
            tray_tooltip: String::new(),
            was_focused: false,
            picks: HashMap::new(),
        }
    }

    /// Looks for updates on opening and every few hours, for as long as the
    /// setting is on. With the window hidden, what it finds is told with a
    /// notification.
    fn watch_for_updates(library: Library, settings: Arc<Mutex<Settings>>, hidden: Arc<AtomicBool>) {
        std::thread::spawn(move || {
            let interval = Duration::from_secs(CHECK_INTERVAL_HOURS * 3600);
            let mut last: Option<Instant> = None;
            loop {
                let now = settings.lock().map(|settings| settings.clone()).unwrap_or_default();
                let tell = now.notify && hidden.load(Ordering::Relaxed);
                let mut found = Vec::new();
                if now.auto_check && last.is_none_or(|last| last.elapsed() >= interval) {
                    last = Some(Instant::now());
                    found = library.check();
                }
                if now.auto_check && now.auto_update {
                    // Every turn, not only after a search: an application that was
                    // open last time may be closed now.
                    let updated = library.auto_update();
                    found.retain(|update| !updated.iter().any(|done| done.name == update.name));
                    if let Some((title, text)) = library::announce_updated(&updated).filter(|_| tell) {
                        shell::notify(&title, &text);
                    }
                }
                if let Some((title, text)) = library::announce(&found).filter(|_| tell) {
                    shell::notify(&title, &text);
                }
                std::thread::sleep(Duration::from_secs(30));
            }
        });
    }

    fn settings(&self) -> Settings {
        self.settings.lock().map(|settings| settings.clone()).unwrap_or_default()
    }

    fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        if let Ok(mut settings) = self.settings.lock() {
            change(&mut settings);
            settings.save();
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.library.refresh_installed();
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        self.hidden.store(true, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        if !self.settings().background_notice_shown {
            self.change_settings(|settings| settings.background_notice_shown = true);
            shell::notify(
                "SharkTools sigue en segundo plano",
                "Busca actualizaciones de vez en cuando. Para cerrarlo del todo, usa su icono junto al reloj.",
            );
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Looks for updates because the tray menu asked: the window may be hidden,
    /// so the answer always comes as a notification too.
    fn check_from_tray(&self) {
        let library = self.library.clone();
        let hidden = self.hidden.clone();
        std::thread::spawn(move || {
            library.check();
            if !hidden.load(Ordering::Relaxed) {
                return;
            }
            let state = library.snapshot();
            match &state.check_error {
                Some(error) => shell::notify("No se pudo buscar actualizaciones", error),
                None => match library::announce(&library::pending(&state)) {
                    Some((title, text)) => shell::notify(&title, &text),
                    None => shell::notify("Todo está al día", "Tienes la última versión de tus aplicaciones."),
                },
            }
        });
    }

    fn open_install_dialog(&mut self, app: &AppState) {
        // Nothing to choose: install straight away.
        if app.entry.tasks.is_empty() && app.entry.extras.is_empty() {
            self.library.install(&app.entry.id, InstallChoices::default());
            return;
        }
        self.picks.clear();
        for task in &app.entry.tasks {
            self.picks.insert(format!("tarea:{}", task.id), task.checked);
        }
        for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
            self.picks.insert(format!("extra:{}", extra.id), extra.checked && !state.present);
        }
        self.dialog = Some(Dialog::Install(app.entry.id.clone()));
    }

    /// A line of a dialog: a switch, a title and a detail under it.
    fn option_row(ui: &mut Ui, on: &mut bool, enabled: bool, title: &str, detail: &str) {
        ui.horizontal_top(|ui| {
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                widgets::switch(ui, on, enabled);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(title).color(theme::TEXTO));
                if !detail.is_empty() {
                    let detail = RichText::new(detail).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(theme::TEXTO_SECUNDARIO);
                    ui.add(egui::Label::new(detail).wrap());
                }
            });
        });
        ui.add_space(6.0);
    }

    fn install_dialog(&mut self, ui: &mut Ui, app: &AppState, close: &mut bool) {
        ui.set_width(440.0);
        ui.label(RichText::new(format!("Instalar {}", app.entry.name)).font(theme::bold(16.0)).color(theme::TEXTO));
        if let Some(release) = &app.latest {
            let size = release.installer.as_ref().map_or(String::new(), |i| format!(" · {} MB", megabytes(i.size)));
            let text = format!("Versión {}{size}", release.version);
            ui.label(RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(theme::TEXTO_SECUNDARIO));
        }
        ui.add_space(8.0);
        for task in &app.entry.tasks {
            let on = self.picks.entry(format!("tarea:{}", task.id)).or_default();
            Self::option_row(ui, on, true, &task.name, "");
        }
        if !app.entry.extras.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new("DESCARGAS OPCIONALES").font(theme::bold(10.5)).color(theme::TEXTO_SECUNDARIO));
            ui.add_space(2.0);
        }
        for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
            let on = self.picks.entry(format!("extra:{}", extra.id)).or_default();
            let title = format!("{} · {} MB", extra.name, megabytes(extra.size));
            if state.present {
                let mut yes = true;
                Self::option_row(ui, &mut yes, false, &title, "Ya está descargado en este equipo.");
            } else {
                Self::option_row(ui, on, true, &title, &extra.description);
            }
        }
        ui.label(
            RichText::new("Lo que no descargues ahora se puede descargar después desde «Componentes».")
                .font(theme::body(theme::TAM_TEXTO_PEQUENO))
                .color(theme::TEXTO_SECUNDARIO),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, "Instalar", ButtonKind::Primary, true).clicked() {
                let picked = |key: String| self.picks.get(&key).copied().unwrap_or(false);
                let tasks = app.entry.tasks.iter().filter(|t| picked(format!("tarea:{}", t.id))).map(|t| t.id.clone());
                let extras = app.entry.extras.iter().filter(|e| picked(format!("extra:{}", e.id))).map(|e| e.id.clone());
                let choices = InstallChoices { tasks: Some(tasks.collect()), extras: extras.collect() };
                self.library.install(&app.entry.id, choices);
                *close = true;
            }
            *close |= widgets::button(ui, "Cancelar", ButtonKind::Plain, true).clicked();
        });
    }

    fn extras_dialog(&mut self, ui: &mut Ui, app: &AppState, close: &mut bool) {
        ui.set_width(540.0);
        ui.label(RichText::new(format!("Componentes de {}", app.entry.name)).font(theme::bold(16.0)).color(theme::TEXTO));
        ui.add_space(8.0);
        let id = &app.entry.id;
        for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(&extra.name).color(theme::TEXTO));
                    let small = |text: String, color| RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(color);
                    match (state.downloading, &state.error) {
                        (Some((received, total)), _) => {
                            ui.add_space(3.0);
                            widgets::progress(ui, 300.0, Some(received as f32 / total.max(1) as f32), theme::ACENTO);
                            ui.label(small(format!("{} de {} MB", megabytes(received), megabytes(total)), theme::TEXTO_SECUNDARIO));
                        }
                        (None, Some(error)) => {
                            ui.add(egui::Label::new(small(error.clone(), theme::ERROR)).wrap());
                        }
                        (None, None) if state.present => {
                            ui.label(small(format!("Descargado · {} MB", megabytes(extra.size)), theme::ACENTO));
                        }
                        (None, None) => {
                            ui.add(egui::Label::new(small(extra.description.clone(), theme::TEXTO_SECUNDARIO)).wrap());
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.downloading.is_some() {
                        if widgets::button(ui, "Cancelar", ButtonKind::Plain, true).clicked() {
                            self.library.cancel_extra(id, &extra.id);
                        }
                    } else if state.present {
                        if widgets::button(ui, "Quitar", ButtonKind::Plain, true).clicked() {
                            self.library.remove_extra(id, &extra.id);
                        }
                    } else if widgets::button(ui, &format!("Descargar · {} MB", megabytes(extra.size)), ButtonKind::Primary, true).clicked() {
                        self.library.download_extra(id, &extra.id);
                    }
                });
            });
            ui.add_space(8.0);
        }
        *close |= widgets::button(ui, "Cerrar", ButtonKind::Plain, true).clicked();
    }

    fn remote_icon(&mut self, id: &str) -> Option<Arc<[u8]>> {
        match self.icons.get(id) {
            Some(RemoteIcon::Ready(bytes)) => return Some(bytes.clone()),
            Some(_) => return None,
            None => {}
        }
        self.icons.insert(id.to_string(), RemoteIcon::Loading);
        let (library, inbox, id) = (self.library.clone(), self.icon_inbox.clone(), id.to_string());
        std::thread::spawn(move || {
            let bytes = library.fetch_icon(&id);
            if let Ok(mut inbox) = inbox.lock() {
                inbox.push((id, bytes));
            }
        });
        None
    }

    // ---- Screens ----

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::Image::new(egui::include_image!("../assets/icons/sharktools.png"))
                    .fit_to_exact_size(vec2(44.0, 44.0)),
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("SharkTools").font(theme::bold(22.0)).color(theme::TEXTO));
                ui.label(
                    RichText::new(format!("Versión {}", self.library.own_version()))
                        .font(theme::body(theme::TAM_TEXTO_PEQUENO))
                        .color(theme::TEXTO_SECUNDARIO),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::tab(ui, "Ajustes", self.page == Page::Settings).clicked() {
                    self.page = Page::Settings;
                }
                if widgets::tab(ui, "Biblioteca", self.page == Page::Library).clicked() {
                    self.page = Page::Library;
                }
            });
        });
    }

    fn own_update_banner(&mut self, ui: &mut Ui, state: &State) {
        let Some(release) = &state.own.latest else { return };
        let width = ui.available_width();
        let height = if state.own.error.is_some() { 96.0 } else { 76.0 };
        widgets::panel(ui, vec2(width, height), theme::AVISO, |ui| {
            let size = vec2(ui.available_width(), ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let title = format!("SharkTools {} está disponible", release.version);
                    ui.label(RichText::new(title).font(theme::bold(14.0)).color(theme::TEXTO));
                    match state.own.downloading {
                        Some((received, total)) if total > 0 => {
                            ui.horizontal(|ui| {
                                widgets::progress(ui, 220.0, Some(received as f32 / total as f32), theme::AVISO);
                                ui.label(format!("{} de {} MB", megabytes(received), megabytes(total)));
                            });
                        }
                        Some(_) => widgets::progress(ui, 220.0, None, theme::AVISO),
                        None => {
                            ui.label(format!("Tienes la {}. Al actualizar, SharkTools se cierra y vuelve a abrirse.", self.library.own_version()));
                        }
                    }
                    if let Some(error) = &state.own.error {
                        ui.label(RichText::new(error).color(theme::ERROR));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let idle = state.own.downloading.is_none() && !self.own_update_wanted;
                    if widgets::button(ui, "Actualizar", ButtonKind::Update, idle || state.own.error.is_some()).clicked() {
                        self.own_update_wanted = true;
                        self.library.download_own_update();
                    }
                    if !release.notes.is_empty() && widgets::text_button(ui, "Novedades", theme::TEXTO_SECUNDARIO).clicked() {
                        self.dialog = Some(Dialog::OwnNotes);
                    }
                });
            });
        });
        ui.add_space(6.0);
    }

    fn status_line(&mut self, ui: &mut Ui, state: &State) {
        ui.horizontal(|ui| {
            let apps = match state.apps.len() {
                1 => "1 aplicación".to_string(),
                count => format!("{count} aplicaciones"),
            };
            let updates = match state.updates_available() {
                0 => String::new(),
                1 => " · 1 actualización disponible".to_string(),
                count => format!(" · {count} actualizaciones disponibles"),
            };
            ui.label(RichText::new(format!("{apps}{updates}")).font(theme::bold(13.0)).color(theme::TEXTO_SECUNDARIO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.checking {
                    ui.label("Buscando actualizaciones…");
                    ui.spinner();
                } else {
                    if widgets::text_button(ui, "Buscar actualizaciones", theme::ACENTO).clicked() {
                        self.library.check_in_background();
                    }
                    if let Some(error) = &state.check_error {
                        ui.label(RichText::new(error).color(theme::ERROR));
                    } else if let Some(time) = state.last_check {
                        ui.label(RichText::new(format!("Última búsqueda: {}", ago(time))).color(theme::TEXTO_SECUNDARIO));
                    }
                }
            });
        });
    }

    fn library_page(&mut self, ui: &mut Ui, state: &State) {
        self.own_update_banner(ui, state);
        self.status_line(ui, state);
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let slot = CARD_MIN_WIDTH;
            let available = ui.available_width() - 8.0;
            let columns = (((available + CARD_GAP) / (slot + CARD_GAP)).floor() as usize).clamp(1, 3);
            let width = (available - CARD_GAP * (columns - 1) as f32) / columns as f32;
            for row in state.apps.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = CARD_GAP;
                    for app in row {
                        self.app_card(ui, app, width);
                    }
                });
                ui.add_space(CARD_GAP - 6.0);
            }
            if state.apps.is_empty() {
                ui.label("No hay aplicaciones en la biblioteca.");
            }
            ui.add_space(40.0);
        });
    }

    fn app_icon(&mut self, ui: &mut Ui, app: &AppState) {
        let size = vec2(52.0, 52.0);
        let image = match app.entry.id.as_str() {
            "sharkcut" => Some(egui::Image::new(egui::include_image!("../assets/icons/sharkcut.png"))),
            "sharkpaint" => Some(egui::Image::new(egui::include_image!("../assets/icons/sharkpaint.png"))),
            id => self
                .remote_icon(id)
                .map(|bytes| egui::Image::from_bytes(format!("bytes://icono-{id}.png"), egui::load::Bytes::Shared(bytes))),
        };
        match image {
            Some(image) => {
                ui.add(image.fit_to_exact_size(size));
            }
            None => {
                // No icon (yet): the initial of the name on a tile of its colour.
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let color = app.entry.rgb().map_or(theme::ACENTO, |[r, g, b]| Color32::from_rgb(r, g, b));
                ui.painter().rect(rect, 12.0, theme::FONDO, egui::Stroke::new(1.5, color), egui::StrokeKind::Inside);
                let initial = app.entry.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initial, theme::bold(22.0), color);
            }
        }
    }

    fn app_card(&mut self, ui: &mut Ui, app: &AppState, width: f32) {
        let id = app.entry.id.clone();
        let status = app.status();
        let ring = if status == Status::UpdateAvailable { theme::AVISO.gamma_multiply(0.6) } else { theme::BORDE };
        widgets::panel(ui, vec2(width, CARD_HEIGHT), ring, |ui| {
            ui.horizontal(|ui| {
                self.app_icon(ui, app);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(&app.entry.name).font(theme::bold(18.0)).color(theme::TEXTO));
                    if !app.entry.tagline.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&app.entry.tagline).color(theme::TEXTO_SECUNDARIO)).truncate());
                    }
                    ui.add_space(3.0);
                    match (status, &app.installed) {
                        (Status::UpdateAvailable, _) => {
                            let version = app.latest.as_ref().map_or("", |release| release.version.as_str());
                            widgets::chip(ui, &format!("Actualización · {version}"), theme::AVISO);
                        }
                        (_, Some(installed)) if installed.version.is_empty() => {
                            widgets::chip(ui, "Instalada", theme::ACENTO);
                        }
                        (_, Some(installed)) => {
                            widgets::chip(ui, &format!("Instalada · {}", installed.version), theme::ACENTO);
                        }
                        (_, None) if app.unpublished => {
                            widgets::chip(ui, "Próximamente", theme::TEXTO_SECUNDARIO);
                        }
                        (_, None) => {
                            let text = match &app.latest {
                                Some(release) => format!("Disponible · {}", release.version),
                                None => "Sin instalar".to_string(),
                            };
                            widgets::chip(ui, &text, theme::TEXTO_SECUNDARIO);
                        }
                    }
                });
            });
            ui.add_space(6.0);
            let mut job = egui::text::LayoutJob::single_section(
                app.entry.description.clone(),
                egui::TextFormat { font_id: theme::body(13.0), color: theme::TEXTO_SECUNDARIO, ..Default::default() },
            );
            job.wrap.max_width = ui.available_width();
            job.wrap.max_rows = 3;
            ui.label(job);

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                self.card_actions(ui, app, &id, status);
                for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
                    if let Some((received, total)) = state.downloading {
                        ui.add_space(4.0);
                        widgets::progress(ui, ui.available_width(), Some(received as f32 / total.max(1) as f32), theme::ACENTO);
                        let text = format!("{}: {} de {} MB", extra.name, megabytes(received), megabytes(total));
                        ui.label(RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(theme::TEXTO_SECUNDARIO));
                    }
                }
                if let Some(error) = &app.error {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::text_button(ui, "Entendido", theme::TEXTO_SECUNDARIO).clicked() {
                            self.library.clear_error(&id);
                        }
                        if error.contains("su página") && widgets::text_button(ui, "Abrir su página", theme::ACENTO).clicked() {
                            if let Some(url) = self.library.release_page(&id) {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            }
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(error).color(theme::ERROR)).wrap());
                }
            });
        });
    }

    fn card_actions(&mut self, ui: &mut Ui, app: &AppState, id: &str, status: Status) {
        match &app.activity {
            Activity::Downloading { received, total } => {
                ui.horizontal(|ui| {
                    let fraction = (*total > 0).then(|| *received as f32 / *total as f32);
                    widgets::progress(ui, (ui.available_width() - 90.0).clamp(80.0, 260.0), fraction, theme::ACENTO);
                    if widgets::text_button(ui, "Cancelar", theme::TEXTO_SECUNDARIO).clicked() {
                        self.library.cancel(id);
                    }
                });
                let text = if *total > 0 {
                    format!("Descargando… {} de {} MB", megabytes(*received), megabytes(*total))
                } else {
                    "Preparando la descarga…".to_string()
                };
                ui.label(RichText::new(text).color(theme::TEXTO_SECUNDARIO));
            }
            Activity::Installing | Activity::Uninstalling => {
                widgets::progress(ui, (ui.available_width() - 90.0).clamp(80.0, 260.0), None, theme::TEXTO_SECUNDARIO);
                let text = if app.activity == Activity::Installing { "Instalando…" } else { "Desinstalando…" };
                ui.label(RichText::new(text).color(theme::TEXTO_SECUNDARIO));
            }
            Activity::Idle => {
                // A row of fixed height: in a bottom-up layout a row would
                // otherwise grow downwards, out of the card.
                let size = vec2(ui.available_width(), ACTIONS_HEIGHT);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    match status {
                        Status::NotInstalled => {
                            let available = !app.unpublished;
                            if widgets::button(ui, "Instalar", ButtonKind::Primary, available).clicked() {
                                self.open_install_dialog(app);
                            }
                        }
                        Status::UpToDate => {
                            if widgets::button(ui, "Abrir", ButtonKind::Primary, true).clicked() {
                                self.library.launch(id);
                            }
                        }
                        Status::UpdateAvailable => {
                            if widgets::button(ui, "Actualizar", ButtonKind::Update, true).clicked() {
                                self.library.install(id, InstallChoices::default());
                            }
                            if widgets::button(ui, "Abrir", ButtonKind::Plain, true).clicked() {
                                self.library.launch(id);
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let more = widgets::more_button(ui).on_hover_text("Más opciones");
                        egui::Popup::menu(&more).show(|ui| {
                            ui.set_min_width(170.0);
                            if !app.entry.web.is_empty() && ui.button("Página web").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(&app.entry.web));
                            }
                            if ui.button("Todas las versiones").clicked() {
                                if let Some(url) = self.library.release_page(id) {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                }
                            }
                            if !app.entry.extras.is_empty() && ui.button("Componentes…").clicked() {
                                self.dialog = Some(Dialog::Extras(id.to_string()));
                            }
                            if app.installed.is_some() {
                                ui.separator();
                                if ui.button("Desinstalar…").clicked() {
                                    self.dialog = Some(Dialog::ConfirmUninstall(id.to_string()));
                                }
                            }
                        });
                        let notes = app.latest.as_ref().is_some_and(|release| !release.notes.is_empty());
                        if notes && widgets::text_button(ui, "Novedades", theme::TEXTO_SECUNDARIO).clicked() {
                            self.dialog = Some(Dialog::Notes(id.to_string()));
                        }
                    });
                });
            }
        }
    }

    fn setting_row(ui: &mut Ui, title: &str, detail: &str, on: &mut bool, enabled: bool) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            let text_width = ui.available_width() - 60.0;
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(title).font(theme::bold(13.0)).color(theme::TEXTO));
                ui.add(egui::Label::new(RichText::new(detail).font(theme::body(11.5)).color(theme::TEXTO_SECUNDARIO)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed = widgets::switch(ui, on, enabled).changed();
            });
        });
        ui.add_space(8.0);
        changed
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 8.0).min(680.0);
            let mut settings = self.settings();
            let before = settings.clone();
            let has_tray = self.tray.is_some();
            let rows = if self.autostart_error.is_some() { 305.0 } else { 279.0 };
            widgets::panel(ui, vec2(width, rows), theme::BORDE, |ui| {
                ui.label(RichText::new("Ajustes").font(theme::bold(16.0)).color(theme::TEXTO));
                ui.add_space(8.0);
                let mut autostart_on = self.autostart;
                if Self::setting_row(
                    ui,
                    "Abrir SharkTools al iniciar Windows",
                    "Se abre sin ventana, en el área de notificaciones junto al reloj.",
                    &mut autostart_on,
                    autostart::is_supported(),
                ) {
                    match autostart::set_enabled(autostart_on) {
                        Ok(()) => self.autostart_error = None,
                        Err(error) => self.autostart_error = Some(error),
                    }
                    self.autostart = autostart::is_enabled();
                }
                if let Some(error) = &self.autostart_error {
                    ui.label(RichText::new(error).color(theme::ERROR));
                }
                Self::setting_row(
                    ui,
                    "Seguir en segundo plano al cerrar la ventana",
                    "SharkTools se queda junto al reloj. Para cerrarlo del todo: clic derecho en su icono → Salir.",
                    &mut settings.keep_in_background,
                    has_tray,
                );
                Self::setting_row(
                    ui,
                    "Buscar actualizaciones automáticamente",
                    &format!("Al abrir SharkTools y cada {CHECK_INTERVAL_HOURS} horas."),
                    &mut settings.auto_check,
                    true,
                );
                Self::setting_row(
                    ui,
                    "Actualizar las aplicaciones automáticamente",
                    "Instala las versiones nuevas al encontrarlas. Una aplicación abierta se deja para cuando la cierres.",
                    &mut settings.auto_update,
                    settings.auto_check,
                );
                Self::setting_row(
                    ui,
                    "Avisar de las actualizaciones",
                    "Con una notificación de Windows, si SharkTools está en segundo plano.",
                    &mut settings.notify,
                    has_tray && settings.auto_check,
                );
            });
            if settings != before {
                self.change_settings(|stored| *stored = settings);
            }

            ui.add_space(CARD_GAP - 6.0);
            widgets::panel(ui, vec2(width, 148.0), theme::BORDE, |ui| {
                ui.label(RichText::new("Acerca de").font(theme::bold(16.0)).color(theme::TEXTO));
                ui.add_space(4.0);
                ui.label(format!("SharkTools {} · © 2026 KyoSumiVT", self.library.own_version()));
                ui.add(
                    egui::Label::new(
                        "Software libre bajo la licencia GPL 3.0. No recoge datos: solo se conecta a GitHub para buscar \
                         versiones y descargar los instaladores, y a Hugging Face si pides el motor de subtítulos.",
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let repo = format!("https://github.com/{}/{}", catalog::OWNER, catalog::OWN_REPO);
                    if widgets::text_button(ui, "Código en GitHub", theme::ACENTO).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&repo));
                    }
                    if widgets::text_button(ui, "Reportar un error o proponer una idea", theme::ACENTO).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{repo}/issues")));
                    }
                });
            });
            ui.add_space(40.0);
        });
    }

    fn notes_dialog(ui: &mut Ui, title: &str, markdown: &str) {
        ui.set_width(460.0);
        ui.label(RichText::new(title).font(theme::bold(16.0)).color(theme::TEXTO));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for line in notes::lines(markdown) {
                match line {
                    notes::Line::Heading(text) => {
                        ui.label(RichText::new(text).font(theme::bold(13.0)).color(theme::TEXTO_SECUNDARIO));
                    }
                    notes::Line::Bullet(text) => {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new("•").color(theme::ACENTO));
                            ui.add(egui::Label::new(text).wrap());
                        });
                    }
                    notes::Line::Text(text) => {
                        ui.add(egui::Label::new(text).wrap());
                    }
                    notes::Line::Gap => ui.add_space(4.0),
                }
            }
        });
        ui.add_space(8.0);
    }

    fn dialogs(&mut self, ctx: &egui::Context, state: &State) {
        let Some(dialog) = self.dialog.clone() else { return };
        let mut close = false;
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(20.0);
        let response = egui::Modal::new(egui::Id::unique("dialogo")).frame(frame).show(ctx, |ui| match &dialog {
            Dialog::Notes(id) => {
                let Some(app) = state.app(id) else { return close = true };
                let Some(release) = &app.latest else { return close = true };
                Self::notes_dialog(ui, &format!("Novedades de {} {}", app.entry.name, release.version), &release.notes);
                ui.horizontal(|ui| {
                    close |= widgets::button(ui, "Cerrar", ButtonKind::Primary, true).clicked();
                    if !release.page_url.is_empty() && widgets::text_button(ui, "Ver en GitHub", theme::ACENTO).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&release.page_url));
                    }
                });
            }
            Dialog::OwnNotes => {
                let Some(release) = &state.own.latest else { return close = true };
                Self::notes_dialog(ui, &format!("Novedades de SharkTools {}", release.version), &release.notes);
                close |= widgets::button(ui, "Cerrar", ButtonKind::Primary, true).clicked();
            }
            Dialog::Install(id) => {
                let Some(app) = state.app(id) else { return close = true };
                self.install_dialog(ui, app, &mut close);
            }
            Dialog::Extras(id) => {
                let Some(app) = state.app(id) else { return close = true };
                self.extras_dialog(ui, app, &mut close);
            }
            Dialog::ConfirmUninstall(id) => {
                let Some(app) = state.app(id) else { return close = true };
                ui.set_width(400.0);
                ui.label(RichText::new(format!("¿Desinstalar {}?", app.entry.name)).font(theme::bold(16.0)).color(theme::TEXTO));
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new("Se quita el programa de este equipo. Tus proyectos y archivos no se borran, y puedes volver a instalarlo cuando quieras.")
                        .wrap(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    if widgets::button(ui, "Desinstalar", ButtonKind::Plain, true).clicked() {
                        self.library.uninstall(id);
                        close = true;
                    }
                    close |= widgets::button(ui, "Cancelar", ButtonKind::Primary, true).clicked();
                });
            }
        });
        if close || response.should_close() {
            self.dialog = None;
        }
    }
}

impl eframe::App for SharkToolsApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Requests from the tray icon or from a second copy of SharkTools.
        if Signals::take(&self.signals.show) {
            self.show_window(ctx);
        }
        if Signals::take(&self.signals.check) {
            self.check_from_tray();
        }
        if Signals::take(&self.signals.quit) {
            self.quit(ctx);
        }

        // Closing the window sends SharkTools to the background, if the user wants.
        let closing = ctx.input(|input| input.viewport().close_requested()) && !self.quitting;
        if closing && self.tray.is_some() && self.settings().keep_in_background {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }

        // Back at the window: something may have been installed or removed meanwhile.
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(false));
        if focused && !self.was_focused {
            self.library.refresh_installed();
        }
        self.was_focused = focused;

        // SharkTools' own update: once downloaded, the installer takes over.
        if self.own_update_wanted {
            let own = self.library.snapshot().own;
            if own.ready.is_some() {
                self.own_update_wanted = false;
                if self.library.start_own_update().is_ok() {
                    self.quit(ctx);
                }
            } else if own.downloading.is_none() {
                self.own_update_wanted = false;
            }
        }

        if let Ok(mut inbox) = self.icon_inbox.lock() {
            for (id, bytes) in inbox.drain(..) {
                let icon = bytes.map_or(RemoteIcon::Missing, |bytes| RemoteIcon::Ready(bytes.into()));
                self.icons.insert(id, icon);
            }
        }

        if let Some(tray) = &self.tray {
            let state = self.library.snapshot();
            let tooltip = match library::pending(&state).len() {
                0 => "SharkTools".to_string(),
                1 => "SharkTools · 1 actualización disponible".to_string(),
                count => format!("SharkTools · {count} actualizaciones disponibles"),
            };
            if tooltip != self.tray_tooltip {
                tray.set_tooltip(&tooltip);
                self.tray_tooltip = tooltip;
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let state = self.library.snapshot();
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::FONDO);
        let margin = egui::Margin::symmetric(16, 12);
        egui::Panel::top("cabecera")
            .frame(egui::Frame::NONE.inner_margin(margin))
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 8, top: 0, bottom: 0 }))
            .show(ui, |ui| match self.page {
                Page::Library => self.library_page(ui, &state),
                Page::Settings => self.settings_page(ui),
            });
        self.dialogs(ui.ctx(), &state);

        // Bars and "hace N min" keep moving while something is going on.
        let extras = state.apps.iter().flat_map(|app| &app.extras).any(|extra| extra.downloading.is_some());
        let busy = extras || state.checking || state.own.downloading.is_some() || state.apps.iter().any(AppState::busy);
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        } else if state.last_check.is_some() {
            ui.ctx().request_repaint_after(Duration::from_secs(30));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::FONDO.to_normalized_gamma_f32()
    }
}

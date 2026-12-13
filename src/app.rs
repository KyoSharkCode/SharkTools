//! The window of SharkTools: the applications first, with filters over them;
//! the settings behind the cog and the support button in the corner.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, vec2, Align, Color32, Layout, RichText, Ui, ViewportCommand};
use sharktools::catalog::category_label;
use sharktools::i18n::{self, tr, trf, Language};
use sharktools::library::{self, Activity, AppState, InstallChoices, Library, State, Status};
use sharktools::net::Endpoints;
use sharktools::notes;
use sharktools::settings::{self, LanguageChoice, Settings, CHECK_INTERVAL_HOURS};
use sharktools::{autostart, catalog};

use crate::shell::{self, Signals, Tray};
use crate::theme;
use crate::widgets::{self, ButtonKind};

const CARD_HEIGHT: f32 = 226.0;
/// An application that is not out yet has no buttons: its card is shorter.
const UPCOMING_HEIGHT: f32 = 142.0;
const CARD_MIN_WIDTH: f32 = 360.0;
const CARD_GAP: f32 = 8.0;
/// Height of the row of buttons at the bottom of a card.
const ACTIONS_HEIGHT: f32 = 32.0;
/// Key, among the choices of the installation dialog, of "for every user".
const ALL_USERS: &str = "todos";
/// Where to support the project.
const KOFI: &str = "https://ko-fi.com/kyosumi";

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Library,
    Settings,
}

/// Which applications the library shows.
#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Installed,
    /// A category, as the catalogue names it.
    Category(String),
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
struct RemoteIcon {
    /// The last one that arrived, if any.
    bytes: Option<Arc<[u8]>>,
    /// Changes with each new picture, so egui does not keep showing the old one.
    generation: u32,
    /// When it was last asked for; it is asked for again after a while.
    asked: Option<Instant>,
    loading: bool,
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
    filter: Filter,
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
    let text = format!("{:.1}", bytes as f64 / (1024.0 * 1024.0));
    match i18n::language() {
        Language::Spanish => text.replace('.', ","),
        Language::English => text,
    }
}

fn ago(time: SystemTime) -> String {
    let minutes = time.elapsed().map(|elapsed| elapsed.as_secs() / 60).unwrap_or(0);
    match minutes {
        0 => tr("hace un momento", "a moment ago").into(),
        1..=59 => trf("hace {} min", "{} min ago", &[&minutes.to_string()]),
        _ => trf("hace {} h", "{} h ago", &[&(minutes / 60).to_string()]),
    }
}

fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(theme::body(theme::TAM_TEXTO_PEQUENO)).color(color)
}

fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text).font(theme::bold(theme::TAM_TITULO)).color(theme::TEXTO)
}

/// The label over a group of controls: capitals, small and spaced out.
fn section_label(text: &str) -> RichText {
    RichText::new(text.to_uppercase())
        .font(theme::bold(theme::TAM_TEXTO_PEQUENO))
        .color(theme::TEXTO_SECUNDARIO)
        .extra_letter_spacing(1.0)
}

impl SharkToolsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, instance: shell::Instance, start_hidden: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install(&ctx);
        egui_extras::install_image_loaders(&ctx);

        let stored = Settings::load();
        i18n::set_language(stored.language.language());
        let settings = Arc::new(Mutex::new(stored));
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
            filter: Filter::All,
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

    /// Looks for updates on opening and every few hours, and installs them if
    /// the user wants, for as long as the settings say so. With the window
    /// hidden, what happens is told with a notification.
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
                tr("SharkTools sigue en segundo plano", "SharkTools keeps running in the background"),
                tr(
                    "Busca actualizaciones de vez en cuando. Para cerrarlo del todo, usa su icono junto al reloj.",
                    "It looks for updates now and then. To close it completely, use its icon next to the clock.",
                ),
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
                Some(error) => {
                    shell::notify(tr("No se pudo buscar actualizaciones", "Could not check for updates"), error)
                }
                None => match library::announce(&library::pending(&state)) {
                    Some((title, text)) => shell::notify(&title, &text),
                    None => shell::notify(
                        tr("Todo está al día", "Everything is up to date"),
                        tr("Tienes la última versión de tus aplicaciones.", "You have the latest version of your applications."),
                    ),
                },
            }
        });
    }

    fn open_url(ui: &Ui, url: &str) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }

    fn remote_icon(&mut self, id: &str) -> Option<(Arc<[u8]>, u32)> {
        let icon = self.icons.entry(id.to_string()).or_insert_with(|| RemoteIcon {
            bytes: None,
            generation: 0,
            asked: None,
            loading: false,
        });
        // Without an icon yet (offline, say), it tries again sooner.
        let wait = if icon.bytes.is_some() { library::ICON_MAX_AGE } else { Duration::from_secs(10 * 60) };
        let due = icon.asked.is_none_or(|asked| asked.elapsed() >= wait);
        if due && !icon.loading {
            // Meanwhile, the one it already has stays on screen.
            icon.loading = true;
            icon.asked = Some(Instant::now());
            let (library, inbox, id) = (self.library.clone(), self.icon_inbox.clone(), id.to_string());
            std::thread::spawn(move || {
                let bytes = library.fetch_icon(&id);
                if let Ok(mut inbox) = inbox.lock() {
                    inbox.push((id, bytes));
                }
            });
        }
        icon.bytes.clone().map(|bytes| (bytes, icon.generation))
    }

    // ---- Top and bottom bars ----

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
                let version = trf("Versión {}", "Version {}", &[self.library.own_version()]);
                ui.label(small(version, theme::TEXTO_SECUNDARIO));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let open = self.page == Page::Settings;
                let hint = if open { tr("Volver a la biblioteca", "Back to the library") } else { tr("Ajustes", "Settings") };
                if widgets::gear_button(ui, open).on_hover_text(hint).clicked() {
                    self.page = if open { Page::Library } else { Page::Settings };
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(small("© 2026 KyoSumiVT", theme::TEXTO_SECUNDARIO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = tr(
                    "SharkTools y sus aplicaciones son gratis. Si te sirven, puedes apoyar su desarrollo.",
                    "SharkTools and its applications are free. If they help you, you can support their development.",
                );
                if widgets::support_button(ui, tr("Apoyar en Ko-fi", "Support on Ko-fi")).on_hover_text(hint).clicked() {
                    Self::open_url(ui, KOFI);
                }
            });
        });
    }

    fn own_update_banner(&mut self, ui: &mut Ui, state: &State) {
        let Some(release) = &state.own.latest else { return };
        let width = ui.available_width() - 8.0;
        let height = if state.own.error.is_some() { 96.0 } else { 76.0 };
        widgets::panel(ui, vec2(width, height), theme::AVISO, |ui| {
            let size = vec2(ui.available_width(), ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let title = trf("SharkTools {} está disponible", "SharkTools {} is available", &[&release.version]);
                    ui.label(RichText::new(title).font(theme::bold(14.0)).color(theme::TEXTO));
                    match state.own.downloading {
                        Some((received, total)) if total > 0 => {
                            ui.horizontal(|ui| {
                                widgets::progress(ui, 220.0, Some(received as f32 / total as f32), theme::AVISO);
                                ui.label(trf("{} de {} MB", "{} of {} MB", &[&megabytes(received), &megabytes(total)]));
                            });
                        }
                        Some(_) => widgets::progress(ui, 220.0, None, theme::AVISO),
                        None => {
                            ui.label(trf(
                                "Tienes la {}. Al actualizar, SharkTools se cierra y vuelve a abrirse.",
                                "You have {}. To update, SharkTools closes and opens again.",
                                &[self.library.own_version()],
                            ));
                        }
                    }
                    if let Some(error) = &state.own.error {
                        ui.label(RichText::new(error).color(theme::ERROR));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let idle = state.own.downloading.is_none() && !self.own_update_wanted;
                    let enabled = idle || state.own.error.is_some();
                    if widgets::button(ui, tr("Actualizar", "Update"), ButtonKind::Update, enabled).clicked() {
                        self.own_update_wanted = true;
                        self.library.download_own_update();
                    }
                    let notes = tr("Novedades", "What's new");
                    if !release.notes.is_empty() && widgets::text_button(ui, notes, theme::TEXTO_SECUNDARIO).clicked() {
                        self.dialog = Some(Dialog::OwnNotes);
                    }
                });
            });
        });
        ui.add_space(4.0);
    }

    // ---- The library ----

    fn shown(&self, app: &AppState) -> bool {
        match &self.filter {
            Filter::All => true,
            Filter::Installed => app.installed.is_some(),
            Filter::Category(category) => app.entry.categories.contains(category),
        }
    }

    /// The filters on the left; the search for updates on the right.
    fn filters(&mut self, ui: &mut Ui, state: &State) {
        // Only the categories that have something, in the order they first appear.
        let mut categories: Vec<&String> = Vec::new();
        for category in state.apps.iter().flat_map(|app| &app.entry.categories) {
            if !categories.contains(&category) {
                categories.push(category);
            }
        }
        if let Filter::Category(category) = &self.filter {
            if !categories.contains(&category) {
                self.filter = Filter::All;
            }
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut choice = |ui: &mut Ui, text: &str, filter: Filter| {
                if widgets::filter(ui, text, self.filter == filter).clicked() {
                    self.filter = filter;
                }
            };
            choice(ui, tr("Todas", "All"), Filter::All);
            let installed = state.apps.iter().filter(|app| app.installed.is_some()).count();
            choice(ui, &format!("{} · {installed}", tr("Instaladas", "Installed")), Filter::Installed);
            for category in categories {
                choice(ui, category_label(category), Filter::Category(category.clone()));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                if state.checking {
                    ui.label(small(tr("Buscando actualizaciones…", "Checking for updates…"), theme::TEXTO_SECUNDARIO));
                    ui.spinner();
                    return;
                }
                if widgets::text_button(ui, tr("Buscar actualizaciones", "Check for updates"), theme::ACENTO).clicked() {
                    self.library.check_in_background();
                }
                if let Some(error) = &state.check_error {
                    ui.add(egui::Label::new(small(error, theme::ERROR)).truncate());
                } else if state.updates_available() > 0 {
                    let text = match state.updates_available() {
                        1 => tr("1 actualización disponible", "1 update available").to_string(),
                        count => trf("{} actualizaciones disponibles", "{} updates available", &[&count.to_string()]),
                    };
                    ui.label(small(text, theme::AVISO));
                } else if let Some(time) = state.last_check {
                    ui.label(small(trf("Al día · {}", "Up to date · {}", &[&ago(time)]), theme::TEXTO_SECUNDARIO));
                }
            });
        });
    }

    fn library_page(&mut self, ui: &mut Ui, state: &State) {
        self.own_update_banner(ui, state);
        self.filters(ui, state);
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // What can be used first; what is coming, smaller, under its own heading.
            let apps: Vec<&AppState> = state.apps.iter().filter(|app| self.shown(app)).collect();
            let (upcoming, ready): (Vec<&AppState>, Vec<&AppState>) = apps.iter().partition(|app| app.entry.upcoming());

            let available = ui.available_width() - 8.0;
            let columns = (((available + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor() as usize).clamp(1, 4);
            let width = (available - CARD_GAP * (columns - 1) as f32) / columns as f32;
            for (group, height) in [(&ready, CARD_HEIGHT), (&upcoming, UPCOMING_HEIGHT)] {
                if group.is_empty() {
                    continue;
                }
                if height == UPCOMING_HEIGHT {
                    ui.add_space(8.0);
                    let title = tr("PRÓXIMAMENTE", "COMING SOON");
                    ui.label(section_label(title));
                    ui.add_space(2.0);
                }
                for row in group.chunks(columns) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = CARD_GAP;
                        for app in row {
                            self.app_card(ui, app, vec2(width, height));
                        }
                    });
                    ui.add_space(CARD_GAP - 6.0);
                }
            }
            if apps.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    let text = match self.filter {
                        Filter::Installed => tr("Todavía no has instalado ninguna aplicación.", "You have not installed any application yet."),
                        _ => tr("No hay aplicaciones aquí.", "There are no applications here."),
                    };
                    ui.label(RichText::new(text).color(theme::TEXTO_SECUNDARIO));
                    if self.filter != Filter::All && widgets::text_button(ui, tr("Ver todas", "See all"), theme::ACENTO).clicked() {
                        self.filter = Filter::All;
                    }
                });
            }
            ui.add_space(12.0);
        });
    }

    fn app_icon(&mut self, ui: &mut Ui, app: &AppState) {
        let size = vec2(52.0, 52.0);
        let image = match app.entry.id.as_str() {
            "sharkcut" => Some(egui::Image::new(egui::include_image!("../assets/icons/sharkcut.png"))),
            "sharkpaint" => Some(egui::Image::new(egui::include_image!("../assets/icons/sharkpaint.png"))),
            _ if app.entry.icon_url.is_empty() => None,
            id => self
                .remote_icon(id)
                .map(|(bytes, generation)| {
                    egui::Image::from_bytes(format!("bytes://icono-{id}-{generation}.png"), egui::load::Bytes::Shared(bytes))
                }),
        };
        match image {
            Some(image) => {
                ui.add(image.fit_to_exact_size(size));
            }
            None => {
                // No icon (yet): the initial of the name on a tile of its colour.
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let color = app.entry.rgb().map_or(theme::ACENTO, |[r, g, b]| Color32::from_rgb(r, g, b));
                let fade = if app.entry.upcoming() { 0.6 } else { 1.0 };
                let stroke = egui::Stroke::new(1.5, color.gamma_multiply(fade));
                ui.painter().rect(rect, 12.0, theme::FONDO, stroke, egui::StrokeKind::Inside);
                // After "Shark", the letter that tells the applications apart.
                let name = app.entry.name.strip_prefix("Shark").filter(|rest| !rest.is_empty()).unwrap_or(&app.entry.name);
                let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initial, theme::bold(22.0), color.gamma_multiply(fade));
            }
        }
    }

    fn status_chip(ui: &mut Ui, app: &AppState, status: Status) {
        if app.entry.upcoming() {
            widgets::chip(ui, tr("Próximamente", "Coming soon"), theme::TEXTO_SECUNDARIO);
            return;
        }
        let latest = app.latest.as_ref().map_or("", |release| release.version.as_str());
        match (status, &app.installed) {
            (Status::UpdateAvailable, _) => {
                widgets::chip(ui, &format!("{} · {latest}", tr("Actualización", "Update")), theme::AVISO)
            }
            (_, Some(installed)) if installed.version.is_empty() => widgets::chip(ui, tr("Instalada", "Installed"), theme::ACENTO),
            (_, Some(installed)) => {
                widgets::chip(ui, &format!("{} · {}", tr("Instalada", "Installed"), installed.version), theme::ACENTO)
            }
            (_, None) if app.unpublished => widgets::chip(ui, tr("Próximamente", "Coming soon"), theme::TEXTO_SECUNDARIO),
            (_, None) if latest.is_empty() => widgets::chip(ui, tr("Sin instalar", "Not installed"), theme::TEXTO_SECUNDARIO),
            (_, None) => widgets::chip(ui, &format!("{} · {latest}", tr("Disponible", "Available")), theme::TEXTO_SECUNDARIO),
        };
    }

    fn app_card(&mut self, ui: &mut Ui, app: &AppState, size: egui::Vec2) {
        let id = app.entry.id.clone();
        let status = app.status();
        let upcoming = app.entry.upcoming();
        let border = if status == Status::UpdateAvailable { theme::AVISO.gamma_multiply(0.6) } else { theme::BORDE };
        widgets::panel(ui, size, border, |ui| {
            ui.horizontal(|ui| {
                self.app_icon(ui, app);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let name_color = if upcoming { theme::TEXTO_SECUNDARIO } else { theme::TEXTO };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(&app.entry.name).font(theme::bold(18.0)).color(name_color));
                        if app.entry.early_access {
                            widgets::chip(ui, tr("Acceso anticipado", "Early access"), theme::ANTICIPADO).on_hover_text(tr(
                                "Ya se puede usar, pero sigue en desarrollo: puede cambiar y tener fallos.",
                                "It can be used already, but it is still in development: it may change and have bugs.",
                            ));
                        }
                    });
                    if !app.entry.tagline().is_empty() {
                        ui.add(egui::Label::new(RichText::new(app.entry.tagline()).color(theme::TEXTO_SECUNDARIO)).truncate());
                    }
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        Self::status_chip(ui, app, status);
                        for category in &app.entry.categories {
                            widgets::chip(ui, category_label(category), theme::TEXTO_SECUNDARIO);
                        }
                    });
                });
            });
            ui.add_space(6.0);
            let mut job = egui::text::LayoutJob::single_section(
                app.entry.description().to_string(),
                egui::TextFormat { font_id: theme::body(theme::TAM_TEXTO), color: theme::TEXTO_SECUNDARIO, ..Default::default() },
            );
            job.wrap.max_width = ui.available_width();
            job.wrap.max_rows = if upcoming { 2 } else { 3 };
            ui.label(job);
            if upcoming {
                return;
            }

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                self.card_actions(ui, app, &id, status);
                for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
                    if let Some((received, total)) = state.downloading {
                        ui.add_space(4.0);
                        widgets::progress(ui, ui.available_width(), Some(received as f32 / total.max(1) as f32), theme::ACENTO);
                        let progress = trf("{} de {} MB", "{} of {} MB", &[&megabytes(received), &megabytes(total)]);
                        ui.label(small(format!("{}: {progress}", extra.label()), theme::TEXTO_SECUNDARIO));
                    }
                }
                if let Some(error) = &app.error {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::text_button(ui, tr("Entendido", "Got it"), theme::TEXTO_SECUNDARIO).clicked() {
                            self.library.clear_error(&id);
                        }
                        let by_hand = error.contains("su página") || error.contains("its page");
                        if by_hand && widgets::text_button(ui, tr("Abrir su página", "Open its page"), theme::ACENTO).clicked() {
                            if let Some(url) = self.library.release_page(&id) {
                                Self::open_url(ui, &url);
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
                    if widgets::text_button(ui, tr("Cancelar", "Cancel"), theme::TEXTO_SECUNDARIO).clicked() {
                        self.library.cancel(id);
                    }
                });
                let text = if *total > 0 {
                    trf("Descargando… {} de {} MB", "Downloading… {} of {} MB", &[&megabytes(*received), &megabytes(*total)])
                } else {
                    tr("Preparando la descarga…", "Preparing the download…").to_string()
                };
                ui.label(RichText::new(text).color(theme::TEXTO_SECUNDARIO));
            }
            Activity::Installing | Activity::Uninstalling => {
                widgets::progress(ui, (ui.available_width() - 90.0).clamp(80.0, 260.0), None, theme::TEXTO_SECUNDARIO);
                let text = if app.activity == Activity::Installing {
                    tr("Instalando…", "Installing…")
                } else {
                    tr("Desinstalando…", "Uninstalling…")
                };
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
                            if widgets::button(ui, tr("Instalar", "Install"), ButtonKind::Primary, !app.unpublished).clicked() {
                                self.open_install_dialog(app);
                            }
                        }
                        Status::UpToDate => {
                            if widgets::button(ui, tr("Abrir", "Open"), ButtonKind::Primary, true).clicked() {
                                self.library.launch(id);
                            }
                        }
                        Status::UpdateAvailable => {
                            if widgets::button(ui, tr("Actualizar", "Update"), ButtonKind::Update, true).clicked() {
                                self.library.install(id, InstallChoices::default());
                            }
                            if widgets::button(ui, tr("Abrir", "Open"), ButtonKind::Plain, true).clicked() {
                                self.library.launch(id);
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let more = widgets::more_button(ui).on_hover_text(tr("Más opciones", "More options"));
                        egui::Popup::menu(&more).show(|ui| {
                            ui.set_min_width(170.0);
                            if !app.entry.web.is_empty() && ui.button(tr("Página web", "Website")).clicked() {
                                Self::open_url(ui, &app.entry.web);
                            }
                            if ui.button(tr("Todas las versiones", "All versions")).clicked() {
                                if let Some(url) = self.library.release_page(id) {
                                    Self::open_url(ui, &url);
                                }
                            }
                            if !app.entry.extras.is_empty() && ui.button(tr("Componentes…", "Components…")).clicked() {
                                self.dialog = Some(Dialog::Extras(id.to_string()));
                            }
                            if app.installed.is_some() {
                                ui.separator();
                                if ui.button(tr("Desinstalar…", "Uninstall…")).clicked() {
                                    self.dialog = Some(Dialog::ConfirmUninstall(id.to_string()));
                                }
                            }
                        });
                        // Among the installed ones, removing is one click away.
                        if self.filter == Filter::Installed {
                            if widgets::button(ui, tr("Desinstalar", "Uninstall"), ButtonKind::Plain, true).clicked() {
                                self.dialog = Some(Dialog::ConfirmUninstall(id.to_string()));
                            }
                            return;
                        }
                        let notes = app.latest.as_ref().is_some_and(|release| !release.notes.is_empty());
                        if notes && widgets::text_button(ui, tr("Novedades", "What's new"), theme::TEXTO_SECUNDARIO).clicked() {
                            self.dialog = Some(Dialog::Notes(id.to_string()));
                        }
                    });
                });
            }
        }
    }

    // ---- Settings ----

    fn setting_row(ui: &mut Ui, title: &str, detail: &str, on: &mut bool, enabled: bool) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            let text_width = ui.available_width() - 60.0;
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(title).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
                ui.add(egui::Label::new(small(detail, theme::TEXTO_SECUNDARIO)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed = widgets::switch(ui, on, enabled).changed();
            });
        });
        ui.add_space(8.0);
        changed
    }

    fn language_row(ui: &mut Ui, choice: &mut LanguageChoice) {
        ui.horizontal(|ui| {
            let text_width = (ui.available_width() - 290.0).max(120.0);
            ui.vertical(|ui| {
                ui.set_width(text_width);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(tr("Idioma", "Language")).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
                let detail = tr(
                    "Las novedades de cada versión se muestran como se publicaron.",
                    "The notes of each version are shown as they were published.",
                );
                ui.add(egui::Label::new(small(detail, theme::TEXTO_SECUNDARIO)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let options = [
                    (LanguageChoice::English, "English"),
                    (LanguageChoice::Spanish, "Español"),
                    (LanguageChoice::Auto, tr("Automático", "Automatic")),
                ];
                for (option, text) in options {
                    if widgets::tab(ui, text, *choice == option).clicked() {
                        *choice = option;
                    }
                }
            });
        });
        ui.add_space(10.0);
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        if widgets::text_button(ui, tr("‹ Volver a la biblioteca", "‹ Back to the library"), theme::ACENTO).clicked() {
            self.page = Page::Library;
        }
        ui.add_space(2.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 8.0).min(680.0);
            let mut settings = self.settings();
            let before = settings.clone();
            let has_tray = self.tray.is_some();
            let rows = if self.autostart_error.is_some() { 366.0 } else { 340.0 };
            widgets::panel(ui, vec2(width, rows), theme::BORDE, |ui| {
                ui.label(heading(tr("Ajustes", "Settings")));
                ui.add_space(8.0);
                Self::language_row(ui, &mut settings.language);
                let mut autostart_on = self.autostart;
                if Self::setting_row(
                    ui,
                    tr("Abrir SharkTools al iniciar Windows", "Open SharkTools when Windows starts"),
                    tr(
                        "Se abre sin ventana, en el área de notificaciones junto al reloj.",
                        "It opens without a window, in the notification area next to the clock.",
                    ),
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
                    tr("Seguir en segundo plano al cerrar la ventana", "Keep running in the background when the window closes"),
                    tr(
                        "SharkTools se queda junto al reloj. Para cerrarlo del todo: clic derecho en su icono → Salir.",
                        "SharkTools stays next to the clock. To close it completely: right-click its icon → Quit.",
                    ),
                    &mut settings.keep_in_background,
                    has_tray,
                );
                let hours = CHECK_INTERVAL_HOURS.to_string();
                Self::setting_row(
                    ui,
                    tr("Buscar actualizaciones automáticamente", "Check for updates automatically"),
                    &trf("Al abrir SharkTools y cada {} horas.", "When SharkTools opens and every {} hours.", &[&hours]),
                    &mut settings.auto_check,
                    true,
                );
                Self::setting_row(
                    ui,
                    tr("Actualizar las aplicaciones automáticamente", "Update the applications automatically"),
                    tr(
                        "Instala las versiones nuevas al encontrarlas. Las abiertas esperan a que las cierres; las instaladas para todos los usuarios, a que lo pidas.",
                        "Installs new versions as they are found. Open ones wait until you close them; those installed for every user, until you ask.",
                    ),
                    &mut settings.auto_update,
                    settings.auto_check,
                );
                Self::setting_row(
                    ui,
                    tr("Avisar de las actualizaciones", "Tell me about updates"),
                    tr(
                        "Con una notificación de Windows, si SharkTools está en segundo plano.",
                        "With a Windows notification, if SharkTools is in the background.",
                    ),
                    &mut settings.notify,
                    has_tray && settings.auto_check,
                );
            });
            if settings != before {
                if settings.language != before.language {
                    i18n::set_language(settings.language.language());
                    if let Some(tray) = &self.tray {
                        tray.refresh_texts();
                    }
                    self.tray_tooltip.clear();
                }
                self.change_settings(|stored| *stored = settings);
            }

            ui.add_space(CARD_GAP - 6.0);
            widgets::panel(ui, vec2(width, 300.0), theme::BORDE, |ui| {
                ui.label(heading(tr("Acerca de", "About")));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SharkTools").font(theme::bold(22.0)).color(theme::TEXTO));
                    ui.label(small(
                        format!("{} · © 2026 KyoSumiVT", self.library.own_version()),
                        theme::TEXTO_SECUNDARIO,
                    ));
                });
                ui.add(
                    egui::Label::new(tr(
                        "Software libre bajo la licencia GPL 3.0. El nombre, el logotipo y el icono son una marca de \
                         KyoSumiVT y no entran en la GPL. No recoge datos: solo se conecta a GitHub para buscar versiones \
                         y descargar los instaladores, y a Hugging Face si pides el motor de subtítulos.",
                        "Free software under the GPL 3.0 licence. The name, the logo and the icon are a trademark of \
                         KyoSumiVT and are not covered by the GPL. It collects no data: it only connects to GitHub to look \
                         for versions and download the installers, and to Hugging Face if you ask for the subtitle engine.",
                    ))
                    .wrap(),
                );
                ui.add_space(8.0);
                let who = tr("¿Quién es KyoSumi?", "Who is KyoSumi?");
                ui.label(RichText::new(who).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
                ui.add(
                    egui::Label::new(tr(
                        "Soy Kyo Sumi, VTuber (KyoSumiVT en Twitch, Kick, YouTube y TikTok) y creadora de SharkTools, \
                         una suite de apps pensadas para hacerle la vida más fácil a quien crea contenido. No soy \
                         desarrolladora: las ideo, las diseño y las pruebo, y están hechas con inteligencia artificial, \
                         con la ayuda de Zoe (Claude, de Anthropic). Puedes bajar cada app por separado o la suite \
                         completa. ¡Gracias por estar aquí!",
                        "I am Kyo Sumi, a VTuber (KyoSumiVT on Twitch, Kick, YouTube and TikTok) and the creator of \
                         SharkTools, a suite of apps made to make life easier for people who create content. I am not \
                         a developer: I come up with them, design them and test them, and they are made with \
                         artificial intelligence, with the help of Zoe (Claude, by Anthropic). You can get each app \
                         on its own or the whole suite. Thank you for being here!",
                    ))
                    .wrap(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let repo = format!("https://github.com/{}/{}", catalog::OWNER, catalog::OWN_REPO);
                    if widgets::text_button(ui, tr("Código en GitHub", "Code on GitHub"), theme::ACENTO).clicked() {
                        Self::open_url(ui, &repo);
                    }
                    let report = tr("Reportar un error o proponer una idea", "Report a bug or suggest an idea");
                    if widgets::text_button(ui, report, theme::ACENTO).clicked() {
                        Self::open_url(ui, &format!("{repo}/issues"));
                    }
                    // The libraries inside SharkTools and their licences.
                    if widgets::text_button(ui, tr("Licencias", "Licences"), theme::ACENTO).clicked() {
                        Self::open_url(ui, &format!("{repo}/blob/main/licenses/LEEME.md"));
                    }
                    if widgets::text_button(ui, tr("Apoyar en Ko-fi", "Support on Ko-fi"), theme::AVISO).clicked() {
                        Self::open_url(ui, KOFI);
                    }
                });
            });
            ui.add_space(12.0);
        });
    }

    // ---- Dialogs ----

    fn open_install_dialog(&mut self, app: &AppState) {
        self.picks.clear();
        for task in &app.entry.tasks {
            self.picks.insert(format!("tarea:{}", task.id), task.checked);
        }
        self.picks.insert(ALL_USERS.to_string(), false);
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
                    ui.add(egui::Label::new(small(detail, theme::TEXTO_SECUNDARIO)).wrap());
                }
            });
        });
        ui.add_space(6.0);
    }

    fn install_dialog(&mut self, ui: &mut Ui, app: &AppState, close: &mut bool) {
        ui.set_width(440.0);
        ui.label(heading(trf("Instalar {}", "Install {}", &[&app.entry.name])));
        if let Some(release) = &app.latest {
            let size = release.installer.as_ref().map_or(String::new(), |i| format!(" · {} MB", megabytes(i.size)));
            let text = trf("Versión {}", "Version {}", &[&release.version]) + &size;
            ui.label(small(text, theme::TEXTO_SECUNDARIO));
        }
        ui.add_space(8.0);
        for task in &app.entry.tasks {
            let on = self.picks.entry(format!("tarea:{}", task.id)).or_default();
            Self::option_row(ui, on, true, task.label(), "");
        }
        let everyone = self.picks.entry(ALL_USERS.to_string()).or_default();
        Self::option_row(
            ui,
            everyone,
            true,
            tr("Instalar para todos los usuarios del equipo", "Install for every user of this computer"),
            tr(
                "Pide permiso de administrador ahora y en cada actualización, que entonces no se instala sola. Sin esto, se instala solo para ti.",
                "Asks for an administrator now and on every update, which then does not install by itself. Without this, it is installed only for you.",
            ),
        );
        if !app.entry.extras.is_empty() {
            ui.add_space(2.0);
            let title = tr("DESCARGAS OPCIONALES", "OPTIONAL DOWNLOADS");
            ui.label(section_label(title));
            ui.add_space(2.0);
        }
        for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
            let on = self.picks.entry(format!("extra:{}", extra.id)).or_default();
            let title = format!("{} · {} MB", extra.label(), megabytes(extra.size));
            if state.present {
                let mut yes = true;
                let detail = tr("Ya está descargado en este equipo.", "It is already downloaded on this computer.");
                Self::option_row(ui, &mut yes, false, &title, detail);
            } else {
                Self::option_row(ui, on, true, &title, extra.detail());
            }
        }
        if !app.entry.extras.is_empty() {
            let later = tr(
                "Lo que no descargues ahora se puede descargar después desde «Componentes».",
                "What you do not download now can be downloaded later from “Components”.",
            );
            ui.add(egui::Label::new(small(later, theme::TEXTO_SECUNDARIO)).wrap());
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, tr("Instalar", "Install"), ButtonKind::Primary, true).clicked() {
                let picked = |key: String| self.picks.get(&key).copied().unwrap_or(false);
                let tasks = app.entry.tasks.iter().filter(|t| picked(format!("tarea:{}", t.id))).map(|t| t.id.clone());
                let extras = app.entry.extras.iter().filter(|e| picked(format!("extra:{}", e.id))).map(|e| e.id.clone());
                let all_users = Some(picked(ALL_USERS.to_string()));
                let choices = InstallChoices { tasks: Some(tasks.collect()), extras: extras.collect(), all_users };
                self.library.install(&app.entry.id, choices);
                *close = true;
            }
            *close |= widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked();
        });
    }

    fn extras_dialog(&mut self, ui: &mut Ui, app: &AppState, close: &mut bool) {
        ui.set_width(540.0);
        ui.label(heading(trf("Componentes de {}", "Components of {}", &[&app.entry.name])));
        ui.add_space(8.0);
        let id = &app.entry.id;
        for (extra, state) in app.entry.extras.iter().zip(&app.extras) {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(extra.label()).color(theme::TEXTO));
                    match (state.downloading, &state.error) {
                        (Some((received, total)), _) => {
                            ui.add_space(3.0);
                            widgets::progress(ui, 300.0, Some(received as f32 / total.max(1) as f32), theme::ACENTO);
                            let text = trf("{} de {} MB", "{} of {} MB", &[&megabytes(received), &megabytes(total)]);
                            ui.label(small(text, theme::TEXTO_SECUNDARIO));
                        }
                        (None, Some(error)) => {
                            ui.add(egui::Label::new(small(error, theme::ERROR)).wrap());
                        }
                        (None, None) if state.present => {
                            let text = format!("{} · {} MB", tr("Descargado", "Downloaded"), megabytes(extra.size));
                            ui.label(small(text, theme::ACENTO));
                        }
                        (None, None) => {
                            ui.add(egui::Label::new(small(extra.detail(), theme::TEXTO_SECUNDARIO)).wrap());
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if state.downloading.is_some() {
                        if widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked() {
                            self.library.cancel_extra(id, &extra.id);
                        }
                    } else if state.present {
                        if widgets::button(ui, tr("Quitar", "Remove"), ButtonKind::Plain, true).clicked() {
                            self.library.remove_extra(id, &extra.id);
                        }
                    } else {
                        let text = format!("{} · {} MB", tr("Descargar", "Download"), megabytes(extra.size));
                        if widgets::button(ui, &text, ButtonKind::Primary, true).clicked() {
                            self.library.download_extra(id, &extra.id);
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }
        *close |= widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
    }

    fn notes_dialog(ui: &mut Ui, title: &str, markdown: &str) {
        ui.set_width(460.0);
        ui.label(heading(title));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for line in notes::lines(markdown) {
                match line {
                    notes::Line::Heading(text) => {
                        ui.label(RichText::new(text).font(theme::bold(theme::TAM_TEXTO)).color(theme::TEXTO));
                    }
                    notes::Line::Bullet(text) => {
                        ui.horizontal_top(|ui| {
                            ui.label(RichText::new("•").color(theme::ACENTO));
                            ui.add(egui::Label::new(RichText::new(text).color(theme::TEXTO_SECUNDARIO)).wrap());
                        });
                    }
                    notes::Line::Text(text) => {
                        ui.add(egui::Label::new(RichText::new(text).color(theme::TEXTO_SECUNDARIO)).wrap());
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
                let title = trf("Novedades de {} {}", "What's new in {} {}", &[&app.entry.name, &release.version]);
                Self::notes_dialog(ui, &title, &release.notes);
                ui.horizontal(|ui| {
                    close |= widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
                    let on_github = tr("Ver en GitHub", "See on GitHub");
                    if !release.page_url.is_empty() && widgets::text_button(ui, on_github, theme::ACENTO).clicked() {
                        Self::open_url(ui, &release.page_url);
                    }
                });
            }
            Dialog::OwnNotes => {
                let Some(release) = &state.own.latest else { return close = true };
                let title = trf("Novedades de SharkTools {}", "What's new in SharkTools {}", &[&release.version]);
                Self::notes_dialog(ui, &title, &release.notes);
                close |= widgets::button(ui, tr("Cerrar", "Close"), ButtonKind::Plain, true).clicked();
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
                ui.label(heading(trf("¿Desinstalar {}?", "Uninstall {}?", &[&app.entry.name])));
                ui.add_space(2.0);
                let detail = tr(
                    "Se quita el programa de este equipo. Tus proyectos y archivos no se borran, y puedes volver a instalarlo cuando quieras.",
                    "The program is removed from this computer. Your projects and files are not deleted, and you can install it again whenever you want.",
                );
                ui.add(egui::Label::new(RichText::new(detail).color(theme::TEXTO_SECUNDARIO)).wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, tr("Desinstalar", "Uninstall"), ButtonKind::Primary, true).clicked() {
                        self.library.uninstall(id);
                        close = true;
                    }
                    close |= widgets::button(ui, tr("Cancelar", "Cancel"), ButtonKind::Plain, true).clicked();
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
                let Some(icon) = self.icons.get_mut(&id) else { continue };
                icon.loading = false;
                // Nothing new (offline, or no icon): what was there stays.
                let Some(bytes) = bytes else { continue };
                if icon.bytes.as_deref() != Some(bytes.as_slice()) {
                    if icon.generation > 0 {
                        ctx.forget_image(&format!("bytes://icono-{id}-{}.png", icon.generation));
                    }
                    icon.bytes = Some(bytes.into());
                    icon.generation += 1;
                }
            }
        }

        if let Some(tray) = &self.tray {
            let state = self.library.snapshot();
            let tooltip = match library::pending(&state).len() {
                0 => "SharkTools".to_string(),
                1 => format!("SharkTools · {}", tr("1 actualización disponible", "1 update available")),
                count => {
                    let text = trf("{} actualizaciones disponibles", "{} updates available", &[&count.to_string()]);
                    format!("SharkTools · {text}")
                }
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
        egui::Panel::top("cabecera")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)))
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("pie")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 8, bottom: 10 }))
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));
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

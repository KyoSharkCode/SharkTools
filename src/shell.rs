//! What SharkTools asks of Windows beyond its window: a single running copy,
//! the icon in the notification area and notifications.
//!
//! Away from Windows these do nothing, so the rest of the program does not
//! need to know where it runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Things asked from outside the window (the tray icon, a second copy of
/// SharkTools). The interface reads and clears them on its next frame.
#[derive(Default)]
pub struct Signals {
    /// Show the window and bring it to the front.
    pub show: AtomicBool,
    /// Close SharkTools for real, not to the background.
    pub quit: AtomicBool,
    /// Look for updates now.
    pub check: AtomicBool,
}

impl Signals {
    pub fn take(flag: &AtomicBool) -> bool {
        flag.swap(false, Ordering::Relaxed)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use eframe::egui;
    use sharktools::i18n::tr;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    /// Identifier Windows knows SharkTools by, for notifications. The shortcut
    /// the installer creates carries the same one.
    const APP_ID: &str = "KyoSumiVT.SharkTools";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    const MUTEX: &str = "Local\\KyoSumiVT.SharkTools.Instancia";
    const SHOW_EVENT: &str = "Local\\KyoSumiVT.SharkTools.Mostrar";

    /// Kept for as long as SharkTools runs: it is what a second copy finds.
    pub struct Instance {
        _mutex: HANDLE,
        show_event: HANDLE,
    }

    /// `None` when SharkTools is already running. In that case the running copy
    /// has been asked to show its window, unless `quiet`.
    pub fn single_instance(quiet: bool) -> Option<Instance> {
        // SAFETY: plain Win32 calls with valid, NUL-terminated names.
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if !quiet {
                    let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
                    if !event.is_null() {
                        // Let the running copy take the foreground.
                        AllowSetForegroundWindow(ASFW_ANY);
                        SetEvent(event);
                    }
                }
                return None;
            }
            let show_event = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW_EVENT).as_ptr());
            Some(Instance { _mutex: mutex, show_event })
        }
    }

    impl Instance {
        /// Listens for other copies asking this one to show its window.
        pub fn listen(&self, signals: Arc<Signals>, ctx: egui::Context) {
            if self.show_event.is_null() {
                return;
            }
            let event = self.show_event as usize;
            std::thread::spawn(move || loop {
                // SAFETY: the event handle lives as long as the process.
                if unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } != 0 {
                    break;
                }
                signals.show.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            });
        }
    }

    /// The icon in the notification area, with its menu.
    pub struct Tray {
        icon: TrayIcon,
        open: MenuItem,
        check: MenuItem,
        quit: MenuItem,
    }

    impl Tray {
        /// Must be created on the thread that runs the window.
        pub fn new(signals: Arc<Signals>, ctx: egui::Context) -> Option<Tray> {
            let image = image::load_from_memory(include_bytes!("../assets/icons/bandeja.png")).ok()?.into_rgba8();
            let (width, height) = image.dimensions();
            let icon = Icon::from_rgba(image.into_raw(), width, height).ok()?;

            let menu = Menu::new();
            let open = MenuItem::new(tr("Abrir SharkTools", "Open SharkTools"), true, None);
            let check = MenuItem::new(tr("Buscar actualizaciones", "Check for updates"), true, None);
            let quit = MenuItem::new(tr("Salir", "Quit"), true, None);
            menu.append_items(&[&open, &check, &PredefinedMenuItem::separator(), &quit]).ok()?;

            let (open_id, check_id, quit_id) = (open.id().clone(), check.id().clone(), quit.id().clone());
            let (menu_signals, menu_ctx) = (signals.clone(), ctx.clone());
            let on_menu: Arc<dyn Fn(MenuEvent) + Send + Sync> = Arc::new(move |event: MenuEvent| {
                let flag = if event.id == open_id {
                    &menu_signals.show
                } else if event.id == check_id {
                    &menu_signals.check
                } else if event.id == quit_id {
                    &menu_signals.quit
                } else {
                    return;
                };
                flag.store(true, Ordering::Relaxed);
                menu_ctx.request_repaint();
            });
            MenuEvent::set_event_handler(Some(on_menu));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let wanted = matches!(
                    event,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                        | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                );
                if wanted {
                    signals.show.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                }
            }));

            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("SharkTools")
                .with_icon(icon)
                .build()
                .ok()?;
            Some(Tray { icon, open, check, quit })
        }

        pub fn set_tooltip(&self, text: &str) {
            let _ = self.icon.set_tooltip(Some(text));
        }

        /// Writes the menu again, after the language changed.
        pub fn refresh_texts(&self) {
            self.open.set_text(tr("Abrir SharkTools", "Open SharkTools"));
            self.check.set_text(tr("Buscar actualizaciones", "Check for updates"));
            self.quit.set_text(tr("Salir", "Quit"));
        }
    }

    /// Tells Windows the name and icon to show on SharkTools' notifications.
    pub fn register_notifications(icon_file: Option<&std::path::Path>) {
        use winreg::enums::HKEY_CURRENT_USER;
        let path = format!("Software\\Classes\\AppUserModelId\\{APP_ID}");
        if let Ok((key, _)) = winreg::RegKey::predef(HKEY_CURRENT_USER).create_subkey(path) {
            let _ = key.set_value("DisplayName", &"SharkTools");
            if let Some(icon) = icon_file.and_then(|file| file.to_str()) {
                let _ = key.set_value("IconUri", &icon);
            }
        }
    }

    pub fn notify(title: &str, text: &str) {
        let _ = tauri_winrt_notification::Toast::new(APP_ID).title(title).text1(text).show();
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use eframe::egui;

    pub struct Instance;

    pub fn single_instance(_quiet: bool) -> Option<Instance> {
        Some(Instance)
    }

    impl Instance {
        pub fn listen(&self, _signals: Arc<Signals>, _ctx: egui::Context) {}
    }

    pub struct Tray;

    impl Tray {
        pub fn new(_signals: Arc<Signals>, _ctx: egui::Context) -> Option<Tray> {
            None
        }

        pub fn set_tooltip(&self, _text: &str) {}

        pub fn refresh_texts(&self) {}
    }

    pub fn register_notifications(_icon_file: Option<&std::path::Path>) {}

    pub fn notify(_title: &str, _text: &str) {}
}

pub use imp::{notify, register_notifications, single_instance, Instance, Tray};

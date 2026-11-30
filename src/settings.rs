//! Preferences kept between sessions, and the folders SharkTools uses.
//!
//! Stored as `clave=valor` lines in `ajustes.txt` inside the user's
//! configuration folder (`%APPDATA%\SharkTools` on Windows).

use std::path::PathBuf;

use crate::i18n::{self, Language};

/// Hours between two automatic searches for updates while SharkTools is open.
pub const CHECK_INTERVAL_HOURS: u64 = 6;

/// The language the user chose for the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LanguageChoice {
    /// The one of the system.
    #[default]
    Auto,
    Spanish,
    English,
}

impl LanguageChoice {
    pub fn language(self) -> Language {
        match self {
            LanguageChoice::Auto => i18n::system_language(),
            LanguageChoice::Spanish => Language::Spanish,
            LanguageChoice::English => Language::English,
        }
    }

    fn code(self) -> &'static str {
        match self {
            LanguageChoice::Auto => "auto",
            LanguageChoice::Spanish => "es",
            LanguageChoice::English => "en",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub language: LanguageChoice,
    /// Closing the window leaves SharkTools in the notification area.
    pub keep_in_background: bool,
    /// Look for updates on opening and every few hours.
    pub auto_check: bool,
    /// Install the updates of the applications as they appear, without asking.
    pub auto_update: bool,
    /// Tell with a Windows notification when an update appears.
    pub notify: bool,
    /// The user has already been told once that closing the window leaves
    /// SharkTools in the notification area.
    pub background_notice_shown: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { language: LanguageChoice::Auto, keep_in_background: true, auto_check: true, auto_update: true, notify: true, background_notice_shown: false }
    }
}

fn base_dir(windows_var: &str, xdg_var: &str, home_fallback: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os(windows_var).map(PathBuf::from)
    } else {
        std::env::var_os(xdg_var)
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(home_fallback)))
    }
}

/// SharkTools' own folder for settings, created on demand.
pub fn config_dir() -> Option<PathBuf> {
    let dir = base_dir("APPDATA", "XDG_CONFIG_HOME", ".config")?.join("SharkTools");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Where the applications keep their data (`%APPDATA%` on Windows): the optional
/// downloads go to the folder each application reads them from.
pub fn data_root() -> Option<PathBuf> {
    base_dir("APPDATA", "XDG_CONFIG_HOME", ".config")
}

/// Folder for things that can be downloaded again: installers, icons, the
/// last catalogue (`%LOCALAPPDATA%\SharkTools` on Windows).
pub fn cache_dir() -> Option<PathBuf> {
    let dir = base_dir("LOCALAPPDATA", "XDG_CACHE_HOME", ".cache")?.join("SharkTools");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn flag(value: &str) -> Option<bool> {
    match value.trim() {
        "1" | "si" | "sí" => Some(true),
        "0" | "no" => Some(false),
        _ => None,
    }
}

impl Settings {
    pub fn to_text(&self) -> String {
        let bit = |on: bool| if on { 1 } else { 0 };
        format!(
            "idioma={}\nsegundo_plano={}\nbuscar_actualizaciones={}\nactualizar_solas={}\nnotificaciones={}\naviso_segundo_plano={}\n",
            self.language.code(),
            bit(self.keep_in_background),
            bit(self.auto_check),
            bit(self.auto_update),
            bit(self.notify),
            bit(self.background_notice_shown)
        )
    }

    /// Reads settings, ignoring lines it does not understand.
    pub fn from_text(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if key.trim() == "idioma" {
                settings.language = match value.trim() {
                    "es" => LanguageChoice::Spanish,
                    "en" => LanguageChoice::English,
                    _ => LanguageChoice::Auto,
                };
                continue;
            }
            let Some(on) = flag(value) else { continue };
            match key.trim() {
                "segundo_plano" => settings.keep_in_background = on,
                "buscar_actualizaciones" => settings.auto_check = on,
                "actualizar_solas" => settings.auto_update = on,
                "notificaciones" => settings.notify = on,
                "aviso_segundo_plano" => settings.background_notice_shown = on,
                _ => {}
            }
        }
        settings
    }

    pub fn load() -> Settings {
        config_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("ajustes.txt")).ok())
            .map(|text| Settings::from_text(&text))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(dir) = config_dir() {
            let _ = std::fs::write(dir.join("ajustes.txt"), self.to_text());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings { language: LanguageChoice::English, keep_in_background: false, auto_check: true, auto_update: false, notify: false, background_notice_shown: true };
        assert_eq!(Settings::from_text(&settings.to_text()), settings);
    }

    #[test]
    fn unknown_lines_keep_the_defaults() {
        let settings = Settings::from_text("otra=1\nsegundo_plano=quizá\nnotificaciones=0\nsin igual");
        assert_eq!(settings, Settings { notify: false, ..Settings::default() });
    }
}

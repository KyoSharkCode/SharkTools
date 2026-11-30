//! Opening SharkTools when the user signs in to Windows.
//!
//! This is the `Run` key of the user in the registry, the same switch Windows
//! shows in Task Manager → Startup apps. SharkTools starts with [`BACKGROUND_ARG`]
//! so it goes straight to the notification area without showing its window.

/// Argument that starts SharkTools without showing the window.
pub const BACKGROUND_ARG: &str = "--segundo-plano";

/// The command Windows runs at sign-in for the program at `executable`.
pub fn command_line(executable: &std::path::Path) -> String {
    format!("\"{}\" {BACKGROUND_ARG}", executable.display())
}

#[cfg(windows)]
mod imp {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    use winreg::RegKey;

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const NAME: &str = "SharkTools";

    pub fn is_enabled() -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN, KEY_READ)
            .and_then(|key| key.get_value::<String, _>(NAME))
            // An entry left by a copy somewhere else does not count.
            .is_ok_and(|value| value.eq_ignore_ascii_case(&super::command_line(&exe)))
    }

    pub fn set_enabled(on: bool) -> Result<(), String> {
        let error = |error: std::io::Error| format!("No se pudo cambiar el inicio con Windows: {error}");
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_SET_VALUE).map_err(error)?;
        if on {
            let exe = std::env::current_exe().map_err(error)?;
            key.set_value(NAME, &super::command_line(&exe)).map_err(error)
        } else {
            match key.delete_value(NAME) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(error(e)),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn is_enabled() -> bool {
        false
    }

    pub fn set_enabled(_on: bool) -> Result<(), String> {
        Err("El inicio con el sistema solo está disponible en Windows.".into())
    }
}

/// Whether this copy of SharkTools opens at sign-in.
pub fn is_enabled() -> bool {
    imp::is_enabled()
}

pub fn set_enabled(on: bool) -> Result<(), String> {
    imp::set_enabled(on)
}

/// Whether this platform can open SharkTools at sign-in at all.
pub fn is_supported() -> bool {
    cfg!(windows)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_command_quotes_the_path() {
        let command = super::command_line(std::path::Path::new("C:/Mis programas/SharkTools.exe"));
        assert_eq!(command, "\"C:/Mis programas/SharkTools.exe\" --segundo-plano");
    }
}

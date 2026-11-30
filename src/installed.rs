//! What is installed on this computer, and running, opening and removing it.
//!
//! The applications are installed by Inno Setup, which records each one in the
//! Windows registry under its `AppId`. That record says which version is
//! installed and where, so SharkTools keeps no list of its own: an application
//! installed or removed by hand is seen just the same.

use crate::i18n::{tr, trf};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    /// Installation folder.
    pub location: PathBuf,
    /// The uninstaller program, when the record names one.
    pub uninstaller: Option<PathBuf>,
    /// Installed for every user of the computer: changing it needs the
    /// permission of an administrator every time.
    pub all_users: bool,
}

/// The program between the quotes of an uninstall command (`"C:\...\unins000.exe"`).
pub fn uninstaller_path(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command,
    };
    (!path.is_empty()).then(|| PathBuf::from(path))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    pub fn find(installer_id: &str) -> Option<Installed> {
        let path = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{installer_id}_is1");
        // For the user first (the default of the installers), then for everybody.
        let places = [
            (HKEY_CURRENT_USER, KEY_READ),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        ];
        for (root, access) in places {
            let Ok(key) = RegKey::predef(root).open_subkey_with_flags(&path, access) else { continue };
            let text = |name: &str| key.get_value::<String, _>(name).ok().filter(|value| !value.trim().is_empty());
            let Some(location) = text("Inno Setup: App Path").or_else(|| text("InstallLocation")) else { continue };
            return Some(Installed {
                version: text("DisplayVersion").unwrap_or_default(),
                location: PathBuf::from(location),
                uninstaller: text("UninstallString").as_deref().and_then(uninstaller_path),
                all_users: root == HKEY_LOCAL_MACHINE,
            });
        }
        None
    }

    /// A running program keeps its file locked against writing.
    pub fn is_running(executable: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        if !executable.exists() {
            return false;
        }
        const ERROR_SHARING_VIOLATION: i32 = 32;
        match std::fs::OpenOptions::new().write(true).share_mode(0).open(executable) {
            Ok(_) => false,
            Err(error) => error.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    /// Away from Windows nothing can be installed. For trying the interface,
    /// `SHARKTOOLS_INSTALADAS` names a file with `{AppId}=versión` lines.
    pub fn find(installer_id: &str) -> Option<Installed> {
        let file = std::env::var_os("SHARKTOOLS_INSTALADAS")?;
        let text = std::fs::read_to_string(file).ok()?;
        text.lines().find_map(|line| {
            let (id, version) = line.split_once('=')?;
            // `versión;todos` stands for an installation for every user.
            let (version, scope) = version.split_once(';').unwrap_or((version, ""));
            (id.trim() == installer_id).then(|| Installed {
                version: version.trim().to_string(),
                location: PathBuf::from("/opt").join(installer_id),
                uninstaller: None,
                all_users: scope.trim() == "todos",
            })
        })
    }

    pub fn is_running(_executable: &Path) -> bool {
        false
    }
}

/// The installation of the application whose installer has this `AppId`.
pub fn find(installer_id: &str) -> Option<Installed> {
    imp::find(installer_id)
}

/// Whether the program at `executable` is open right now.
pub fn is_running(executable: &Path) -> bool {
    imp::is_running(executable)
}

/// Opens a program without waiting for it.
pub fn launch(executable: &Path) -> Result<(), String> {
    if !executable.is_file() {
        return Err(tr("No se encuentra el programa. Prueba a instalarlo de nuevo.", "The program cannot be found. Try installing it again.").into());
    }
    let mut command = std::process::Command::new(executable);
    if let Some(folder) = executable.parent() {
        command.current_dir(folder);
    }
    command.spawn().map(drop).map_err(|error| trf("No se pudo abrir: {}", "Could not open it: {}", &[&error.to_string()]))
}

/// Arguments for an Inno Setup installer: with its progress window, no questions.
pub const INSTALL_ARGS: [&str; 4] = ["/SP-", "/SILENT", "/NOCANCEL", "/NORESTART"];
/// Arguments for an Inno Setup uninstaller: no questions.
pub const UNINSTALL_ARGS: [&str; 2] = ["/SILENT", "/NORESTART"];

/// The arguments that carry the choices of a first installation to the
/// installer, so it has nothing to ask: exactly which of its tasks to do, and
/// whether to install for this user or for everybody. A choice left as `None`
/// is the installer's to make (an update keeps what was chosen the first time).
pub fn choice_args(tasks: Option<&[String]>, all_users: Option<bool>) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(tasks) = tasks {
        args.push(format!("/TASKS={}", tasks.join(",")));
    }
    match all_users {
        Some(true) => args.push("/ALLUSERS".into()),
        Some(false) => args.push("/CURRENTUSER".into()),
        None => {}
    }
    args
}

/// Runs an installer and waits for it to finish, with the choices of
/// [`choice_args`].
pub fn run_installer(installer: &Path, tasks: Option<&[String]>, all_users: Option<bool>) -> Result<(), String> {
    if !cfg!(windows) {
        return Err(tr("Las aplicaciones solo se pueden instalar en Windows.", "Applications can only be installed on Windows.").into());
    }
    let status = std::process::Command::new(installer)
        .args(INSTALL_ARGS)
        .args(choice_args(tasks, all_users))
        .status()
        .map_err(|error| trf("No se pudo abrir el instalador: {}", "Could not start the installer: {}", &[&error.to_string()]))?;
    if status.success() {
        Ok(())
    } else {
        Err(match status.code() {
            Some(code) => trf("La instalación no terminó (código {}).", "The installation did not finish (code {}).", &[&code.to_string()]),
            None => tr("La instalación no terminó.", "The installation did not finish.").into(),
        })
    }
}

/// Starts an installer and returns at once (to update SharkTools itself, which
/// has to close while it is replaced).
pub fn start_installer(installer: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return Err(tr("Las aplicaciones solo se pueden instalar en Windows.", "Applications can only be installed on Windows.").into());
    }
    std::process::Command::new(installer)
        .args(INSTALL_ARGS)
        .spawn()
        .map(drop)
        .map_err(|error| trf("No se pudo abrir el instalador: {}", "Could not start the installer: {}", &[&error.to_string()]))
}

/// Runs the uninstaller and waits until the application is gone.
///
/// The uninstaller hands the work to a copy of itself and ends at once, so the
/// end of the process says nothing: the record in the registry is what is watched.
pub fn uninstall(installer_id: &str, installed: &Installed) -> Result<(), String> {
    let uninstaller = installed
        .uninstaller
        .as_deref()
        .filter(|path| path.is_file())
        .ok_or_else(|| tr("No se encuentra el desinstalador. Usa «Aplicaciones instaladas» de Windows.", "The uninstaller cannot be found. Use “Installed apps” in Windows.").to_string())?;
    std::process::Command::new(uninstaller)
        .args(UNINSTALL_ARGS)
        .status()
        .map_err(|error| trf("No se pudo abrir el desinstalador: {}", "Could not start the uninstaller: {}", &[&error.to_string()]))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    while std::time::Instant::now() < deadline {
        if find(installer_id).is_none() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    Err(tr("La desinstalación no terminó.", "The uninstallation did not finish.").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_of_an_uninstall_command() {
        assert_eq!(
            uninstaller_path(r#""C:\Users\Kyo\AppData\Local\Programs\SharkCut\unins000.exe""#),
            Some(PathBuf::from(r"C:\Users\Kyo\AppData\Local\Programs\SharkCut\unins000.exe"))
        );
        assert_eq!(
            uninstaller_path(r#""C:\Con espacio\unins000.exe" /SILENT"#),
            Some(PathBuf::from(r"C:\Con espacio\unins000.exe"))
        );
        assert_eq!(uninstaller_path(r"C:\x\unins000.exe"), Some(PathBuf::from(r"C:\x\unins000.exe")));
        assert_eq!(uninstaller_path("  "), None);
    }

    #[test]
    fn the_choices_of_an_installation_become_arguments() {
        let tasks = vec!["escritorio".to_string(), "otra".to_string()];
        assert_eq!(choice_args(Some(&tasks), Some(false)), ["/TASKS=escritorio,otra", "/CURRENTUSER"]);
        assert_eq!(choice_args(Some(&[]), Some(true)), ["/TASKS=", "/ALLUSERS"]);
        assert!(choice_args(None, None).is_empty(), "an update leaves everything as it was");
    }

    #[test]
    fn a_missing_program_is_not_running_and_cannot_be_opened() {
        let missing = Path::new("no-existe/Programa.exe");
        assert!(!is_running(missing));
        assert!(launch(missing).is_err());
    }
}

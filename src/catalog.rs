//! The list of applications SharkTools offers.
//!
//! A copy of `catalogo.json` travels inside the executable. The same file on the
//! main branch of the SharkTools repository is read when looking for updates,
//! so a new application appears without a new SharkTools. Every entry is checked:
//! SharkTools only ever installs from repositories of [`OWNER`].

use serde::Deserialize;

use crate::i18n::{language, Language};

/// The GitHub account all applications and their installers come from.
pub const OWNER: &str = "KyoSharkCode";
/// The repository of SharkTools itself.
pub const OWN_REPO: &str = "SharkTools";
/// Latest catalogue format this version understands.
pub const FORMAT: u32 = 1;

const EMBEDDED: &str = include_str!("../catalogo.json");

/// Where the optional downloads may come from, besides the repositories of [`OWNER`].
pub const EXTRA_SOURCES: [&str; 2] =
    ["https://github.com/KyoSharkCode/", "https://huggingface.co/ggerganov/whisper.cpp/resolve/"];
/// Folder, inside the user's application data, that holds the data of the
/// applications (`%APPDATA%\KyoSumiVT`). Optional downloads only go in there.
pub const DATA_FOLDER: &str = "KyoSumiVT";

/// The English text if English is the language and there is one; the Spanish otherwise.
fn pick<'a>(spanish: &'a str, english: &'a str) -> &'a str {
    if language() == Language::English && !english.is_empty() {
        english
    } else {
        spanish
    }
}

/// The name of a category in the current language. The catalogue names them in
/// Spanish; one this version does not know is shown as it comes.
pub fn category_label(category: &str) -> &str {
    let english = match category {
        "Video" => "Video",
        "Dibujo" => "Drawing",
        "Imagen" => "Image",
        "Animación" => "Animation",
        "Streaming" => "Streaming",
        "Audio" => "Audio",
        "Utilidades" => "Utilities",
        _ => "",
    };
    pick(category, english)
}

/// A choice of the installer (an Inno Setup task), offered when installing.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InstallTask {
    /// Name of the task in the installer.
    pub id: String,
    #[serde(rename = "nombre")]
    pub name: String,
    #[serde(rename = "nombre_en", default)]
    pub name_en: String,
    /// Whether it starts ticked.
    #[serde(rename = "marcada", default)]
    pub checked: bool,
}

/// Something big an application would otherwise download on first use (the
/// transcription engine of SharkCut): the user decides whether to fetch it now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Extra {
    pub id: String,
    #[serde(rename = "nombre")]
    pub name: String,
    #[serde(rename = "descripcion", default)]
    pub description: String,
    #[serde(rename = "nombre_en", default)]
    pub name_en: String,
    #[serde(rename = "descripcion_en", default)]
    pub description_en: String,
    pub url: String,
    /// Size in bytes.
    #[serde(rename = "tamano")]
    pub size: u64,
    pub sha256: String,
    /// Where the application expects the file, relative to [`DATA_FOLDER`].
    #[serde(rename = "destino")]
    pub destination: String,
    /// Whether it starts ticked when installing.
    #[serde(rename = "marcado", default)]
    pub checked: bool,
}

impl InstallTask {
    pub fn label(&self) -> &str {
        pick(&self.name, &self.name_en)
    }
}

impl Extra {
    pub fn label(&self) -> &str {
        pick(&self.name, &self.name_en)
    }

    pub fn detail(&self) -> &str {
        pick(&self.description, &self.description_en)
    }

    fn check(&self, app: &str) -> Result<(), String> {
        let bad = |what: &str| Err(format!("{what} no válido en «{}» de «{app}»", self.id));
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
            return bad("identificador");
        }
        if self.name.trim().is_empty() {
            return bad("nombre");
        }
        if !EXTRA_SOURCES.iter().any(|source| self.url.starts_with(source)) {
            return bad("origen");
        }
        if self.size == 0 || self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return bad("tamaño o huella");
        }
        // Data only, in a folder of its own: never something Windows would run.
        let parts: Vec<&str> = self.destination.split(['\\', '/']).collect();
        let plain = |part: &&str| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with(['.', ' '])
                && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c))
        };
        if parts.len() < 2 || !parts.iter().all(plain) || !self.destination.to_ascii_lowercase().ends_with(".bin") {
            return bad("destino");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CatalogEntry {
    /// Stable identifier, used for file names and settings.
    pub id: String,
    #[serde(rename = "nombre")]
    pub name: String,
    #[serde(rename = "lema", default)]
    pub tagline: String,
    #[serde(rename = "descripcion", default)]
    pub description: String,
    #[serde(rename = "lema_en", default)]
    pub tagline_en: String,
    #[serde(rename = "descripcion_en", default)]
    pub description_en: String,
    /// `proximamente` for an application announced but not out yet: it is shown,
    /// and nothing else of it is needed.
    #[serde(rename = "estado", default)]
    pub state: String,
    /// Out, but still in early access: it may change and have rough edges. A field
    /// of its own (not a `estado`) so that older versions simply ignore it.
    #[serde(rename = "acceso_anticipado", default)]
    pub early_access: bool,
    /// What the application is for (`Video`, `Dibujo`…): the filters of the library.
    #[serde(rename = "categorias", default)]
    pub categories: Vec<String>,
    /// Repository name under [`OWNER`]; its releases carry the installer.
    #[serde(default)]
    pub repo: String,
    /// `AppId` of the Inno Setup installer, with braces: how Windows knows the
    /// application once installed.
    #[serde(rename = "id_instalador", default)]
    pub installer_id: String,
    /// The program to open, relative to the installation folder.
    #[serde(rename = "ejecutable", default)]
    pub executable: String,
    #[serde(default)]
    pub web: String,
    /// Accent colour of the card, `#RRGGBB`.
    #[serde(default)]
    pub color: String,
    /// PNG icon, for applications whose icon is not inside SharkTools.
    #[serde(rename = "icono", default)]
    pub icon_url: String,
    /// Choices of the installer offered the first time.
    #[serde(rename = "tareas", default)]
    pub tasks: Vec<InstallTask>,
    /// Optional big downloads.
    #[serde(default)]
    pub extras: Vec<Extra>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Catalog {
    pub version: u32,
    pub apps: Vec<CatalogEntry>,
}

impl CatalogEntry {
    /// The accent colour as RGB, or `None` if it is not `#RRGGBB`.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        let hex = self.color.strip_prefix('#').filter(|hex| hex.len() == 6)?;
        let value = u32::from_str_radix(hex, 16).ok()?;
        Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
    }

    /// Announced, but not out yet.
    pub fn upcoming(&self) -> bool {
        self.state == "proximamente"
    }

    pub fn tagline(&self) -> &str {
        pick(&self.tagline, &self.tagline_en)
    }

    pub fn description(&self) -> &str {
        pick(&self.description, &self.description_en)
    }

    fn check(&self) -> Result<(), String> {
        let plain = |text: &str, extra: &str| {
            !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
        };
        if !plain(&self.id, "-_") {
            return Err(format!("identificador no válido: «{}»", self.id));
        }
        if self.name.trim().is_empty() {
            return Err(format!("«{}» no tiene nombre", self.id));
        }
        if !self.state.is_empty() && !self.upcoming() {
            return Err(format!("estado no válido en «{}»", self.id));
        }
        let category = |name: &String| !name.is_empty() && name.chars().count() <= 24 && name.chars().all(char::is_alphabetic);
        if !self.categories.iter().all(category) {
            return Err(format!("categoría no válida en «{}»", self.id));
        }
        if !self.web.is_empty() && !self.web.starts_with("https://") {
            return Err(format!("página web no válida en «{}»", self.id));
        }
        // Nothing of an upcoming application is installed: the rest does not apply.
        if self.upcoming() {
            return Ok(());
        }
        if !plain(&self.repo, "-_.") || self.repo.starts_with('.') {
            return Err(format!("repositorio no válido en «{}»", self.id));
        }
        // {XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}
        let guid = self.installer_id.strip_prefix('{').and_then(|rest| rest.strip_suffix('}'));
        let guid_ok = guid.is_some_and(|guid| {
            let groups: Vec<&str> = guid.split('-').collect();
            groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
                && groups.iter().all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
        });
        if !guid_ok {
            return Err(format!("identificador de instalador no válido en «{}»", self.id));
        }
        // A relative path to an .exe inside the installation folder.
        let exe = &self.executable;
        let exe_ok = exe.to_ascii_lowercase().ends_with(".exe")
            && !exe.starts_with(['\\', '/'])
            && !exe.contains(':')
            && exe.split(['\\', '/']).all(|part| !part.is_empty() && part != ".." && part != ".");
        if !exe_ok {
            return Err(format!("ejecutable no válido en «{}»", self.id));
        }
        if !self.web.is_empty() && !self.web.starts_with("https://") {
            return Err(format!("página web no válida en «{}»", self.id));
        }
        let icons = format!("https://raw.githubusercontent.com/{OWNER}/");
        if !self.icon_url.is_empty() && !self.icon_url.starts_with(&icons) {
            return Err(format!("icono no válido en «{}»", self.id));
        }
        for task in &self.tasks {
            if !plain(&task.id, "_") || task.name.trim().is_empty() {
                return Err(format!("opción de instalación no válida en «{}»", self.id));
            }
        }
        for (index, extra) in self.extras.iter().enumerate() {
            extra.check(&self.id)?;
            if self.extras[..index].iter().any(|other| other.id == extra.id) {
                return Err(format!("descarga opcional repetida en «{}»", self.id));
            }
        }
        Ok(())
    }
}

/// Reads a catalogue, refusing it whole if any entry is not acceptable.
pub fn parse(text: &str) -> Result<Catalog, String> {
    let catalog: Catalog = serde_json::from_str(text).map_err(|error| format!("catálogo ilegible: {error}"))?;
    if catalog.version == 0 || catalog.version > FORMAT {
        return Err(format!("catálogo de un formato más nuevo ({})", catalog.version));
    }
    for (index, entry) in catalog.apps.iter().enumerate() {
        entry.check()?;
        if catalog.apps[..index].iter().any(|other| other.id == entry.id) {
            return Err(format!("identificador repetido: «{}»", entry.id));
        }
    }
    Ok(catalog)
}

/// The catalogue inside the executable.
pub fn embedded() -> Catalog {
    parse(EMBEDDED).expect("catálogo incrustado válido")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(change: impl FnOnce(&mut serde_json::Value)) -> String {
        let mut value: serde_json::Value = serde_json::from_str(EMBEDDED).unwrap();
        change(&mut value["apps"][0]);
        value.to_string()
    }

    #[test]
    fn embedded_catalog_is_valid() {
        let catalog = embedded();
        assert_eq!(catalog.apps.len(), 9);
        assert_eq!(catalog.apps.iter().filter(|app| app.upcoming()).count(), 4);
        assert_eq!(catalog.apps[0].categories, ["Video"]);
        assert_eq!(catalog.apps[0].id, "sharkcut");
        assert_eq!(catalog.apps[0].rgb(), Some([0x3A, 0x7B, 0xD5]));
        assert_eq!(catalog.apps[1].executable, "SharkPaint.exe");
        let early: Vec<&str> = catalog.apps.iter().filter(|app| app.early_access).map(|app| app.id.as_str()).collect();
        assert_eq!(early, ["sharkpaint", "sharkstream"]);
    }

    #[test]
    fn rejects_entries_that_could_run_something_else() {
        assert!(parse(&entry(|app| app["repo"] = "../otro/repo".into())).is_err());
        assert!(parse(&entry(|app| app["ejecutable"] = "..\\..\\cmd.exe".into())).is_err());
        assert!(parse(&entry(|app| app["ejecutable"] = "C:\\Windows\\cmd.exe".into())).is_err());
        assert!(parse(&entry(|app| app["ejecutable"] = "leeme.txt".into())).is_err());
        assert!(parse(&entry(|app| app["id_instalador"] = "{no-es-un-guid}".into())).is_err());
        assert!(parse(&entry(|app| app["icono"] = "https://example.com/i.png".into())).is_err());
        assert!(parse(&entry(|app| app["web"] = "file:///c:/x".into())).is_err());
        assert!(parse(&entry(|app| app["id"] = "sharkpaint".into())).is_err());
    }

    #[test]
    fn rejects_optional_downloads_that_could_do_harm() {
        let extra = |change: fn(&mut serde_json::Value)| entry(|app| change(&mut app["extras"][0]));
        assert_eq!(embedded().apps[0].extras.len(), 2);
        assert_eq!(embedded().apps[0].tasks[0].id, "escritorio");
        assert!(parse(&extra(|e| e["url"] = "https://example.com/x.bin".into())).is_err());
        assert!(parse(&extra(|e| e["destino"] = "..\\..\\Inicio\\x.bin".into())).is_err());
        assert!(parse(&extra(|e| e["destino"] = "C:\\Windows\\x.bin".into())).is_err());
        assert!(parse(&extra(|e| e["destino"] = "SharkCut\\modelos\\x.exe".into())).is_err());
        assert!(parse(&extra(|e| e["destino"] = "suelto.bin".into())).is_err());
        assert!(parse(&extra(|e| e["sha256"] = "abc".into())).is_err());
        assert!(parse(&extra(|e| e["tamano"] = 0.into())).is_err());
        assert!(parse(&extra(|e| e["id"] = "subtitulos-rapido".into())).is_err());
        assert!(parse(&entry(|app| app["tareas"][0]["id"] = "a\" /DIR=x".into())).is_err());
    }

    #[test]
    fn upcoming_applications_need_only_a_name() {
        let text = r#"{"version":1,"apps":[{"id":"futura","nombre":"Futura","estado":"proximamente","categorias":["Audio"]}]}"#;
        assert!(parse(text).unwrap().apps[0].upcoming());
        assert!(parse(&text.replace("proximamente", "otro")).is_err());
        assert!(parse(&text.replace("Audio", "Aud io!")).is_err());
        // Without that state, an application has to say where it installs from.
        assert!(parse(&text.replace(r#""estado":"proximamente","#, "")).is_err());
    }

    #[test]
    fn texts_follow_the_language() {
        let app = &embedded().apps[1];
        assert_eq!(app.tagline(), "Dibujo y pintura digital");
        assert_eq!(category_label("Dibujo"), "Dibujo");
        assert_eq!(pick("hola", ""), "hola");
    }

    #[test]
    fn rejects_newer_formats() {
        let mut value: serde_json::Value = serde_json::from_str(EMBEDDED).unwrap();
        value["version"] = 2.into();
        assert!(parse(&value.to_string()).is_err());
    }

    #[test]
    fn optional_fields_may_be_missing() {
        let text = r#"{"version":1,"apps":[{"id":"nueva","nombre":"Nueva","repo":"Nueva",
            "id_instalador":"{054B618B-73DB-4F70-8833-4668CEAD79F2}","ejecutable":"Nueva.exe"}]}"#;
        let catalog = parse(text).unwrap();
        assert_eq!(catalog.apps[0].rgb(), None);
        assert!(catalog.apps[0].icon_url.is_empty());
    }
}

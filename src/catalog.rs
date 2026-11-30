//! The list of applications SharkTools offers.
//!
//! A copy of `catalogo.json` travels inside the executable. The same file on the
//! main branch of the SharkTools repository is read when looking for updates,
//! so a new application appears without a new SharkTools. Every entry is checked:
//! SharkTools only ever installs from repositories of [`OWNER`].

use serde::Deserialize;

/// The GitHub account all applications and their installers come from.
pub const OWNER: &str = "KyoSharkCode";
/// The repository of SharkTools itself.
pub const OWN_REPO: &str = "SharkTools";
/// Latest catalogue format this version understands.
pub const FORMAT: u32 = 1;

const EMBEDDED: &str = include_str!("../catalogo.json");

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
    /// Repository name under [`OWNER`]; its releases carry the installer.
    pub repo: String,
    /// `AppId` of the Inno Setup installer, with braces: how Windows knows the
    /// application once installed.
    #[serde(rename = "id_instalador")]
    pub installer_id: String,
    /// The program to open, relative to the installation folder.
    #[serde(rename = "ejecutable")]
    pub executable: String,
    #[serde(default)]
    pub web: String,
    /// Accent colour of the card, `#RRGGBB`.
    #[serde(default)]
    pub color: String,
    /// PNG icon, for applications whose icon is not inside SharkTools.
    #[serde(rename = "icono", default)]
    pub icon_url: String,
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
        assert_eq!(catalog.apps.len(), 2);
        assert_eq!(catalog.apps[0].id, "sharkcut");
        assert_eq!(catalog.apps[0].rgb(), Some([0x3A, 0x7B, 0xD5]));
        assert_eq!(catalog.apps[1].executable, "SharkPaint.exe");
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

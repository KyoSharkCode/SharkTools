//! The latest published version of an application (GitHub Releases).

use crate::i18n::trf;
use serde::Deserialize;

use crate::catalog::OWNER;
use crate::net::{Endpoints, Http, NetError};
use crate::version;

/// The Windows installer attached to a release.
#[derive(Clone, Debug, PartialEq)]
pub struct Installer {
    /// File name, e.g. `SharkCut-0.1.9-Setup.exe`.
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hexadecimal SHA-256, when the release announces one. Nothing is
    /// run without it.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Version without the leading `v`.
    pub version: String,
    /// What is new, in Markdown.
    pub notes: String,
    /// Page of the release, to read it or download by hand.
    pub page_url: String,
    pub installer: Option<Installer>,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// Only letters, digits and `.-_`: the name ends up as a file on disk.
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
}

/// Reads the JSON of a release. The installer is the asset whose name ends in
/// `-Setup.exe`; one from an address `endpoints` does not allow is ignored.
pub fn parse_release(json: &str, endpoints: &Endpoints) -> Result<Release, String> {
    let raw: RawRelease = serde_json::from_str(json).map_err(|error| format!("versión ilegible: {error}"))?;
    if version::parse(&raw.tag_name).is_none() {
        return Err(format!("etiqueta de versión no válida: «{}»", raw.tag_name));
    }
    let installer = raw
        .assets
        .into_iter()
        .find(|asset| {
            asset.name.to_ascii_lowercase().ends_with("-setup.exe")
                && safe_file_name(&asset.name)
                && asset.size > 0
                && endpoints.allows_download(&asset.browser_download_url)
        })
        .map(|asset| Installer {
            sha256: asset
                .digest
                .as_deref()
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .filter(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase),
            name: asset.name,
            url: asset.browser_download_url,
            size: asset.size,
        });
    Ok(Release {
        version: version::display(&raw.tag_name).to_string(),
        notes: raw.body.unwrap_or_default().replace("\r\n", "\n").trim().to_string(),
        page_url: if raw.html_url.starts_with("https://") { raw.html_url } else { String::new() },
        installer,
    })
}

#[derive(Debug, PartialEq)]
pub enum CheckError {
    Net(NetError),
    Invalid(String),
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckError::Net(error) => error.fmt(f),
            CheckError::Invalid(detail) => write!(f, "{}", trf("No se pudo leer la última versión ({}).", "Could not read the latest version ({}).", &[detail])),
        }
    }
}

/// The latest release of `repo`, or `None` if it has not published any yet.
pub fn latest(http: &Http, endpoints: &Endpoints, repo: &str) -> Result<Option<Release>, CheckError> {
    let url = format!("{}/repos/{OWNER}/{repo}/releases/latest", endpoints.api);
    match http.get_text(&url) {
        Ok(json) => parse_release(&json, endpoints).map(Some).map_err(CheckError::Invalid),
        Err(NetError::Status(404)) => Ok(None),
        Err(error) => Err(CheckError::Net(error)),
    }
}

/// Where the release pages of `repo` are, for when there is no direct link.
pub fn releases_page(repo: &str) -> String {
    format!("https://github.com/{OWNER}/{repo}/releases/latest")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r###"{
        "tag_name": "v0.1.9",
        "name": "SharkCut 0.1.9",
        "html_url": "https://github.com/KyoSharkCode/SharkCut/releases/tag/v0.1.9",
        "body": "## Novedades\r\n- Algo nuevo\r\n",
        "assets": [
            {"name": "SharkCut-0.1.9-Windows.zip", "size": 10,
             "browser_download_url": "https://github.com/KyoSharkCode/SharkCut/releases/download/v0.1.9/SharkCut-0.1.9-Windows.zip"},
            {"name": "SharkCut-0.1.9-Setup.exe", "size": 123456,
             "digest": "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
             "browser_download_url": "https://github.com/KyoSharkCode/SharkCut/releases/download/v0.1.9/SharkCut-0.1.9-Setup.exe"}
        ]
    }"###;

    #[test]
    fn reads_a_release() {
        let release = parse_release(SAMPLE, &Endpoints::default()).unwrap();
        assert_eq!(release.version, "0.1.9");
        assert_eq!(release.notes, "## Novedades\n- Algo nuevo");
        let installer = release.installer.unwrap();
        assert_eq!(installer.name, "SharkCut-0.1.9-Setup.exe");
        assert_eq!(installer.size, 123456);
        assert_eq!(
            installer.sha256.as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
    }

    #[test]
    fn ignores_installers_from_elsewhere() {
        let json = SAMPLE.replace("https://github.com/KyoSharkCode/", "https://github.com/Otra/");
        let release = parse_release(&json, &Endpoints::default()).unwrap();
        assert_eq!(release.installer, None);
    }

    #[test]
    fn ignores_unsafe_names_and_bad_digests() {
        let json = SAMPLE.replace("\"SharkCut-0.1.9-Setup.exe\"", "\"..\\\\x-Setup.exe\"");
        assert_eq!(parse_release(&json, &Endpoints::default()).unwrap().installer, None);
        let json = SAMPLE.replace("sha256:ABCDEF", "md5:ABCDEF");
        let installer = parse_release(&json, &Endpoints::default()).unwrap().installer.unwrap();
        assert_eq!(installer.sha256, None);
    }

    #[test]
    fn rejects_tags_that_are_not_versions() {
        let json = SAMPLE.replace("v0.1.9\"", "nightly\"");
        assert!(parse_release(&json, &Endpoints::default()).is_err());
        assert!(parse_release("{}", &Endpoints::default()).is_err());
    }
}

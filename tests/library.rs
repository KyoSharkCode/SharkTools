//! The library against a local server that answers like GitHub.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use sharktools::library::{Activity, Found, Library, Status};
use sharktools::net::{Endpoints, Http, NetError};

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

/// A tiny HTTP server: answers each path with what `routes` says, 404 otherwise.
fn serve(routes: Routes) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let routes = routes.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                if reader.read_line(&mut request).is_err() {
                    return;
                }
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body) =
                    routes.lock().unwrap().get(&path).cloned().unwrap_or((404, b"{\"message\":\"Not Found\"}".to_vec()));
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    address
}

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn release(server: &str, app: &str, version: &str, installer: &[u8], digest: &str) -> Vec<u8> {
    format!(
        r#"{{"tag_name":"v{version}","html_url":"https://github.com/KyoSharkCode/{app}/releases/tag/v{version}",
            "body":"Novedades de {app} {version}",
            "assets":[{{"name":"{app}-{version}-Setup.exe","size":{},"digest":"sha256:{digest}",
            "browser_download_url":"{server}/descargas/{app}-{version}-Setup.exe"}}]}}"#,
        installer.len()
    )
    .into_bytes()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sharktools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Fixture {
    routes: Routes,
    server: String,
    cache: PathBuf,
    wakes: Arc<AtomicUsize>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let routes: Routes = Arc::default();
        let server = serve(routes.clone());
        Fixture { routes, server, cache: temp_dir(name), wakes: Arc::default() }
    }

    fn route(&self, path: &str, status: u16, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(path.to_string(), (status, body));
    }

    fn publish(&self, app: &str, version: &str, installer: &[u8]) {
        let body = release(&self.server, app, version, installer, &sha256(installer));
        self.route(&format!("/repos/KyoSharkCode/{app}/releases/latest"), 200, body);
        self.route(&format!("/descargas/{app}-{version}-Setup.exe"), 200, installer.to_vec());
    }

    fn library(&self, own_version: &str) -> Library {
        let wakes = self.wakes.clone();
        Library::with_version(Endpoints::single_server(&self.server), Some(self.cache.clone()), Some(self.cache.join("datos")), own_version, move || {
            wakes.fetch_add(1, Ordering::Relaxed);
        })
    }
}

#[test]
fn finds_the_latest_versions() {
    let fixture = Fixture::new("versiones");
    fixture.publish("SharkCut", "0.1.9", b"instalador de sharkcut");
    let library = fixture.library("0.1.0");

    assert!(library.check().is_empty(), "nothing is installed, so nothing to update");
    let state = library.snapshot();
    assert!(!state.checking);
    assert_eq!(state.check_error, None);
    assert!(state.last_check.is_some());
    let cut = state.app("sharkcut").unwrap();
    assert_eq!(cut.latest.as_ref().unwrap().version, "0.1.9");
    assert_eq!(cut.status(), Status::NotInstalled);
    // SharkPaint answers 404: no version published yet.
    let paint = state.app("sharkpaint").unwrap();
    assert!(paint.unpublished);
    assert_eq!(paint.latest, None);
    assert_eq!(state.own.latest, None);
    assert!(fixture.wakes.load(Ordering::Relaxed) > 0);
}

#[test]
fn reports_its_own_update_only_once() {
    let fixture = Fixture::new("propia");
    fixture.publish("SharkTools", "0.2.0", b"sharktools nuevo");
    let library = fixture.library("0.1.0");

    assert_eq!(library.check(), vec![Found { name: "SharkTools".into(), version: "0.2.0".into() }]);
    assert_eq!(library.snapshot().own.latest.unwrap().version, "0.2.0");
    assert!(library.check().is_empty(), "already reported");

    // The same release is not an update for a SharkTools that already is 0.2.0.
    let current = fixture.library("0.2.0");
    assert!(current.check().is_empty());
    assert_eq!(current.snapshot().own.latest, None);
}

#[test]
fn a_failed_search_says_why_and_keeps_what_was_known() {
    let fixture = Fixture::new("fallo");
    fixture.publish("SharkCut", "0.1.9", b"x");
    let library = fixture.library("0.1.0");
    library.check();
    fixture.route("/repos/KyoSharkCode/SharkCut/releases/latest", 403, b"{}".to_vec());
    library.check();
    let state = library.snapshot();
    assert!(state.check_error.as_deref().unwrap().contains("GitHub pide esperar"));
    assert_eq!(state.app("sharkcut").unwrap().latest.as_ref().unwrap().version, "0.1.9");
}

#[test]
fn the_catalogue_of_the_repository_adds_applications() {
    let fixture = Fixture::new("catalogo");
    let catalogue = r#"{"version":1,"apps":[
        {"id":"sharkpaint","nombre":"SharkPaint","repo":"SharkPaint",
         "id_instalador":"{054B618B-73DB-4F70-8833-4668CEAD79F2}","ejecutable":"SharkPaint.exe"},
        {"id":"sharksound","nombre":"SharkSound","repo":"SharkSound",
         "id_instalador":"{11111111-2222-3333-4444-555555555555}","ejecutable":"SharkSound.exe"}]}"#;
    fixture.route("/KyoSharkCode/SharkTools/main/catalogo.json", 200, catalogue.as_bytes().to_vec());
    fixture.publish("SharkSound", "1.0.0", b"sonido");
    let library = fixture.library("0.1.0");
    library.check();
    let state = library.snapshot();
    let ids: Vec<&str> = state.apps.iter().map(|app| app.entry.id.as_str()).collect();
    assert_eq!(ids, ["sharkpaint", "sharksound"]);
    assert_eq!(state.app("sharksound").unwrap().latest.as_ref().unwrap().version, "1.0.0");

    // The next start reads the saved catalogue; another version of SharkTools does not.
    let again = fixture.library("0.1.0");
    assert_eq!(again.snapshot().apps.len(), 2);
    assert!(again.snapshot().app("sharksound").is_some());
    let newer = fixture.library("0.2.0");
    assert!(newer.snapshot().app("sharkcut").is_some());

    // A catalogue that points somewhere else is ignored whole.
    let bad = catalogue.replace("\"repo\":\"SharkSound\"", "\"repo\":\"../../otro/repo\"");
    fixture.route("/KyoSharkCode/SharkTools/main/catalogo.json", 200, bad.into_bytes());
    library.check();
    assert_eq!(library.snapshot().apps.len(), 2);
}

#[test]
fn downloads_are_verified() {
    let fixture = Fixture::new("descarga");
    let data: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
    fixture.route("/archivo", 200, data.clone());
    let http = Http::new();
    let cancel = AtomicBool::new(false);
    let file = fixture.cache.join("sub").join("archivo.exe");
    let url = format!("{}/archivo", fixture.server);

    let mut seen = 0;
    http.download(&url, &file, data.len() as u64, &sha256(&data), &cancel, |received| seen = received).unwrap();
    assert_eq!(seen, data.len() as u64);
    assert_eq!(std::fs::read(&file).unwrap(), data);
    assert_eq!(sharktools::net::file_sha256(&file), Some(sha256(&data)));

    // Wrong fingerprint, wrong size, missing file, cancelled: nothing is left behind.
    let other = fixture.cache.join("otro.exe");
    let partial = fixture.cache.join("otro.exe.parcial");
    let wrong = http.download(&url, &other, data.len() as u64, &sha256(b"otra cosa"), &cancel, |_| {});
    assert!(matches!(wrong, Err(NetError::Corrupt(_))));
    let short = http.download(&url, &other, data.len() as u64 + 5, &sha256(&data), &cancel, |_| {});
    assert!(matches!(short, Err(NetError::Corrupt(_))));
    let long = http.download(&url, &other, 1000, &sha256(&data), &cancel, |_| {});
    assert!(matches!(long, Err(NetError::Corrupt(_))));
    let missing = http.download(&format!("{}/nada", fixture.server), &other, 1, &sha256(&data), &cancel, |_| {});
    assert_eq!(missing, Err(NetError::Status(404)));
    cancel.store(true, Ordering::Relaxed);
    let cancelled = http.download(&url, &other, data.len() as u64, &sha256(&data), &cancel, |_| {});
    assert_eq!(cancelled, Err(NetError::Cancelled));
    assert!(!other.exists() && !partial.exists());
}

#[test]
fn installing_downloads_and_checks_the_installer_first() {
    let fixture = Fixture::new("instalar");
    let installer = vec![7u8; 300_000];
    fixture.publish("SharkCut", "0.1.9", &installer);
    let library = fixture.library("0.1.0");
    let cancel = AtomicBool::new(false);

    // Without a search first, installing looks the version up by itself.
    let result = library.install_blocking("sharkcut", &cancel, &Default::default());
    let downloaded = fixture.cache.join("descargas").join("SharkCut-0.1.9-Setup.exe");
    assert_eq!(std::fs::read(&downloaded).unwrap(), installer, "the verified installer is on disk");
    if cfg!(windows) {
        // A file of sevens is not a program: Windows refuses to run it.
        assert!(result.is_err());
    } else {
        assert_eq!(result, Err("Las aplicaciones solo se pueden instalar en Windows.".to_string()));
    }
    assert_eq!(library.snapshot().app("sharkcut").unwrap().latest.as_ref().unwrap().version, "0.1.9");

    // An application without versions, and a release whose installer was tampered with.
    assert!(library.install_blocking("sharkpaint", &cancel, &Default::default()).unwrap_err().contains("todavía no tiene ninguna versión"));
    let body = release(&fixture.server, "SharkPaint", "0.1.6", b"original", &sha256(b"original"));
    fixture.route("/repos/KyoSharkCode/SharkPaint/releases/latest", 200, body);
    fixture.route("/descargas/SharkPaint-0.1.6-Setup.exe", 200, b"cambiado".to_vec());
    assert!(library.install_blocking("sharkpaint", &cancel, &Default::default()).unwrap_err().contains("huella no coincide"));
    assert!(!fixture.cache.join("descargas").join("SharkPaint-0.1.6-Setup.exe").exists());
}

#[test]
fn the_interface_sees_an_installation_start_and_end() {
    let fixture = Fixture::new("hilos");
    fixture.publish("SharkCut", "0.1.9", &vec![1u8; 50_000]);
    let library = fixture.library("0.1.0");
    library.install("sharkcut", Default::default());
    assert!(library.snapshot().app("sharkcut").unwrap().busy());
    for _ in 0..200 {
        if !library.snapshot().app("sharkcut").unwrap().busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let app = library.snapshot().app("sharkcut").unwrap().clone();
    assert_eq!(app.activity, Activity::Idle);
    assert!(app.error.is_some(), "the fake installer cannot be installed");
    library.clear_error("sharkcut");
    assert_eq!(library.snapshot().app("sharkcut").unwrap().error, None);
}

#[test]
fn its_own_update_is_downloaded_before_it_can_start() {
    let fixture = Fixture::new("auto");
    fixture.publish("SharkTools", "0.2.0", &vec![9u8; 80_000]);
    let library = fixture.library("0.1.0");
    assert!(library.start_own_update().is_err(), "nothing downloaded yet");
    library.check();
    library.download_own_update();
    for _ in 0..200 {
        if library.snapshot().own.ready.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let own = library.snapshot().own;
    assert_eq!(own.ready, Some(fixture.cache.join("descargas").join("SharkTools-0.2.0-Setup.exe")));
    assert_eq!(own.downloading, None);
    assert_eq!(own.error, None);
}

#[test]
fn optional_downloads_go_where_the_application_reads_them() {
    let fixture = Fixture::new("extras");
    let model = vec![3u8; 120_000];
    // The catalogue of the repository announces a small "engine" served from here.
    let catalogue = format!(
        r#"{{"version":1,"apps":[{{"id":"sharkcut","nombre":"SharkCut","repo":"SharkCut",
        "id_instalador":"{{8C1F3A52-6B7E-4E44-9B1E-5A2C7D3F9E10}}","ejecutable":"bin\\SharkCut.exe",
        "extras":[{{"id":"motor","nombre":"Motor","url":"https://github.com/KyoSharkCode/x/motor.bin",
        "tamano":{},"sha256":"{}","destino":"SharkCut\\modelos\\motor.bin"}}]}}]}}"#,
        model.len(),
        sha256(&model)
    );
    // The test server stands in for GitHub: same path, other host.
    let catalogue = catalogue.replace("https://github.com/KyoSharkCode/x", &format!("{}/x", fixture.server));
    assert!(sharktools::catalog::parse(&catalogue).is_err(), "only known sources are accepted");

    let data = fixture.cache.join("datos");
    let file = data.join("KyoSumiVT").join("SharkCut").join("modelos").join("ggml-small-q5_1.bin");
    let library = fixture.library("0.1.0");
    let extra = |library: &Library| library.snapshot().app("sharkcut").unwrap().extras[1].clone();
    assert!(!extra(&library).present);

    // SharkCut takes a file of the right size as downloaded; so does SharkTools.
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::File::create(&file).unwrap().set_len(190_085_487).unwrap();
    library.refresh_installed();
    assert!(extra(&library).present);
    library.remove_extra("sharkcut", "subtitulos-rapido");
    assert!(!extra(&library).present);
    assert!(!file.exists());
}

#[test]
fn updates_install_themselves_only_when_there_is_one() {
    let fixture = Fixture::new("solas");
    fixture.publish("SharkCut", "0.1.9", b"x");
    let library = fixture.library("0.1.0");
    library.check();
    assert!(library.auto_update().is_empty(), "nothing installed, nothing to update");
    // An upcoming application is only shown: it is never looked up nor installed.
    let upcoming = library.snapshot().app("sharkvector").unwrap().clone();
    assert!(upcoming.entry.upcoming() && !upcoming.unpublished && upcoming.latest.is_none());
    library.install("sharkvector", Default::default());
    assert!(!library.snapshot().app("sharkvector").unwrap().busy());
    assert!(!library.snapshot().app("sharkcut").unwrap().busy());
}

#[test]
fn icons_are_asked_for_again_when_they_may_have_changed() {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    let fixture = Fixture::new("iconos");
    let icon = |text: &str| [PNG, text.as_bytes()].concat();
    let catalogue = |path: &str| {
        format!(
            r#"{{"version":1,"apps":[{{"id":"sharkfutura","nombre":"SharkFutura","estado":"proximamente",
                "icono":"{}{path}"}}]}}"#,
            fixture.server
        )
    };
    fixture.route("/KyoSharkCode/SharkTools/main/catalogo.json", 200, catalogue("/iconos/a.png").into_bytes());
    fixture.route("/iconos/a.png", 200, icon("primero"));
    let library = fixture.library("0.1.0");
    library.check();
    assert_eq!(library.fetch_icon("sharkfutura"), Some(icon("primero")));

    // Recently downloaded: the saved one is used, even offline.
    fixture.route("/iconos/a.png", 200, icon("segundo"));
    assert_eq!(library.fetch_icon("sharkfutura"), Some(icon("primero")));

    // A day later it is asked for again.
    let folder = fixture.cache.join("iconos");
    let saved = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 60 * 60);
    std::fs::File::options().write(true).open(&saved).unwrap().set_modified(old).unwrap();
    assert_eq!(library.fetch_icon("sharkfutura"), Some(icon("segundo")));

    // Old and unreachable: the saved one is still shown.
    std::fs::File::options().write(true).open(&saved).unwrap().set_modified(old).unwrap();
    fixture.route("/iconos/a.png", 404, Vec::new());
    assert_eq!(library.fetch_icon("sharkfutura"), Some(icon("segundo")));

    // A new address in the catalogue is a new icon straight away, and replaces the old file.
    fixture.route("/KyoSharkCode/SharkTools/main/catalogo.json", 200, catalogue("/iconos/b.png").into_bytes());
    fixture.route("/iconos/b.png", 200, icon("tercero"));
    library.check();
    assert_eq!(library.fetch_icon("sharkfutura"), Some(icon("tercero")));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
}

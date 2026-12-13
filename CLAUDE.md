# SharkTools

La biblioteca de la familia de apps Shark de KyoSumiVT para Windows: instala, abre,
actualiza y desinstala cada aplicación desde una sola ventana. Gratuita y libre
(GPL 3.0). También es la dueña del catálogo de la familia (`catalogo.json`).

Las reglas comunes de la familia están en las skills **sharktools-familia** y
**sharktools-diseno**: mandan sobre este archivo. Si algo de aquí las contradice, se
corrige aquí.

## Stack
- Rust (edición 2021), interfaz con egui/eframe. Un único `SharkTools.exe`, sin navegador
  embebido.
- Conexiones con ureq (HTTPS); comprobación de descargas con sha2.
- Pruebas: `cargo test`. El núcleo se prueba sin ventana y sin internet: `tests/library.rs`
  levanta un servidor local que responde como GitHub (`Endpoints::single_server`).

## Arquitectura (src/)
- El núcleo no dibuja:
  - `catalog.rs`: `catalogo.json` (el que va dentro y el de `main`) y sus comprobaciones.
    Un catálogo con una entrada no válida se descarta entero, así que un campo nuevo que
    las versiones anteriores no entiendan va aparte (como `acceso_anticipado`), nunca como
    un valor nuevo de `estado`.
  - `releases.rs`: `releases/latest` de cada repositorio; el instalador es el
    `…-Setup.exe` de la versión.
  - `net.rs`: HTTPS con límite de tamaño y comprobación SHA-256; solo descarga de
    direcciones de `KyoSharkCode`.
  - `installed.rs`: qué hay instalado (por el `AppId` de Inno Setup), instalar en silencio
    con `/TASKS` y `/CURRENTUSER` o `/ALLUSERS`, desinstalar.
  - `library.rs`: el estado de todo, la búsqueda de versiones, instalaciones, componentes
    opcionales y la actualización de SharkTools. Guarda en caché el catálogo y los
    iconos (los iconos se vuelven a pedir cada día).
  - `settings.rs` (`ajustes.txt`, clave=valor; carpetas de datos y caché),
    `autostart.rs`, `notes.rs` (novedades), `version.rs`, `i18n.rs`.
- La ventana:
  - `main.rs`: una sola copia, mover las carpetas de versiones antiguas, abrir la ventana.
  - `app.rs`: biblioteca, diálogos, ajustes y «Acerca de».
  - `theme.rs` y `widgets.rs`: tema «Marea Profunda» (los valores salen del `Theme.qml`
    de SharkCut). Las demás apps en Rust copian estos dos archivos.
  - `shell.rs`: lo propio de Windows (instancia única, bandeja, notificaciones con el
    AppUserModelID `KyoSumiVT.SharkTools`). Fuera de Windows no hace nada.

## Datos
- Ajustes en `%APPDATA%\KyoSumiVT\SharkTools`; caché (instaladores, iconos, catálogo) en
  `%LOCALAPPDATA%\KyoSumiVT\SharkTools`. Las versiones anteriores a la 0.1.2 usaban
  `%APPDATA%\SharkTools` y `%LOCALAPPDATA%\SharkTools`: `settings::move_old_folders` los
  mueve al arrancar.
- Los componentes opcionales de cada app van en `%APPDATA%\KyoSumiVT\<App>`, donde los lee
  esa app.

## Reparto y web
- `installer/SharkTools.iss` (Inno Setup, por usuario, español e inglés; el `AppId` no
  cambia nunca). El acceso directo va en la carpeta «SharkApps» del menú Inicio.
- `.github/workflows/build.yml`: pruebas en Linux y Windows; con una etiqueta `vX.Y.Z`
  igual a la de `Cargo.toml`, publica la versión con su instalador y su `.zip`, y las
  novedades de `docs/novedades/X.Y.Z.md`. `cargo about` genera
  `licenses/crates-rust.html` (`about.toml`, `tools/licencias/crates.hbs`).
- `web/` (marca Marea Nocturna, español e inglés) se publica con
  `.github/workflows/pages.yml`. `web/privacidad.html` repite `PRIVACIDAD.md`: cambiar los
  dos a la vez.
- Una app nueva o un cambio de ficha: `catalogo.json`, la tabla del README y la sección
  «Las apps» de la web. No hace falta una versión nueva de SharkTools: el catálogo se lee
  desde `main`.

## Reglas
- Textos de la interfaz siempre en los dos idiomas: `tr("…", "…")` o `trf`. Los
  comentarios del código, en inglés.
- Ko-fi solo en SharkTools (app, README y web) y en las webs de descarga; nunca en las
  otras apps.
- No se nombran programas de terceros en textos públicos.
- Los tests no usan internet.

## Comandos
- cargo test
- cargo clippy --all-targets
- cargo run

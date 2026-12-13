# SharkTools

La biblioteca de las aplicaciones Shark para Windows: desde una sola ventana se instalan,
se abren, se actualizan y se desinstalan. Gratuita y de código abierto, escrita en Rust
(sin navegador embebido: se compila a un único `SharkTools.exe`).

**[Descargar SharkTools](https://kyosharkcode.github.io/SharkTools/)** ·
[Todas las versiones](https://github.com/KyoSharkCode/SharkTools/releases) ·
[Reportar un error o proponer una idea](https://github.com/KyoSharkCode/SharkTools/issues)

## Aplicaciones

| Aplicación | Qué es |
| --- | --- |
| [SharkCut](https://github.com/KyoSharkCode/SharkCut) | Editor de video para VODs largos de stream, clips y shorts. |
| [SharkPaint](https://github.com/KyoSharkCode/SharkPaint) | Dibujo y pintura digital (acceso anticipado). |
| [SharkViewer](https://github.com/KyoSharkCode/SharkViewer) | Tu capturadora o cámara en pantalla, con el mínimo retraso y sin programas extra. |
| [SharkStream](https://github.com/KyoSharkCode/SharkStream) | Directos y grabación para VTubers (acceso anticipado). |
| [SharkDown](https://github.com/KyoSharkCode/SharkDown) | Descarga video y audio desde un enlace, sin cuentas ni cookies. |

## Qué hace

- **Biblioteca.** Cada aplicación con su versión instalada y la última publicada, con
  filtros por categoría (Video, Dibujo, Imagen…) y uno de «Instaladas», desde el que
  también se desinstalan. Las que están por llegar aparecen en «Próximamente».
- **En español y en inglés.** Por defecto, el idioma de Windows; se cambia en Ajustes.
- **Instalar y actualizar con un clic.** Descarga el instalador oficial de GitHub Releases,
  comprueba su tamaño y su huella SHA-256 y lo ejecuta. Nada se ejecuta sin comprobar.
- **Actualizaciones.** Las busca al abrirse y cada 6 horas y, si quieres, las instala
  sola (una aplicación abierta se deja para cuando la cierres). Avisa con una
  notificación de Windows.
- **Opciones al instalar.** Antes de instalar se elige si es solo para ti o para todos
  los usuarios del equipo y qué más traer: el acceso directo
  del escritorio o las descargas pesadas que la aplicación pediría después, como el
  motor de subtítulos de SharkCut. Lo que no se descargue entonces queda en «Componentes».
- **Segundo plano, si quieres.** Al cerrar la ventana se queda en el área de notificaciones
  (junto al reloj); desde su icono se abre, se buscan actualizaciones o se cierra del todo.
  También puede abrirse al iniciar Windows. Las dos cosas se eligen en Ajustes.
- **Se actualiza sola**: SharkTools también busca su propia versión nueva.

SharkTools no guarda una lista de lo instalado: lee el registro que deja cada instalador,
así que reconoce igual una aplicación instalada o quitada a mano.

## Requisitos e instalación

Windows 10 u 11 de 64 bits. Descarga `SharkTools-X.Y.Z-Setup.exe` y ejecútalo; no pide
permisos de administrador. Si Windows avisa («Windows protegió tu PC»), pulsa
**Más información → Ejecutar de todas formas**: aún no tiene firma digital.

SharkTools y las apps que instala aparecen en la carpeta **SharkApps** del menú Inicio.

## ¿Quién es KyoSumi?

Soy Kyo Sumi, una tiburoncita VTuber 🦈 que hace directos en Twitch y Kick como KyoSumiVT,
además de videos para YouTube y TikTok. En mis streams hay de todo: League of Legends,
Zenless Zone Zero, partidas multijugador con la comunidad y los lanzamientos del momento.

Fuera de cámara creo videojuegos y herramientas. Casi todas mis apps nacieron de algo que yo
misma necesitaba como creadora de contenido y que no encontraba como quería, así que me puse
a hacerlas. No soy desarrolladora: las ideo, las diseño y las pruebo, y están hechas con
inteligencia artificial, con la ayuda de Zoe (Claude, de Anthropic). Así nació SharkTools,
una familia de apps creadas con cariño para que crear sea más fácil, más rápido y más
divertido.

Cada app se puede descargar por separado o todas juntas en la suite SharkTools. El código es
abierto: puedes revisarlo y, si algo falla, contármelo en un *issue*. Si quieres saludarme,
me encuentras en directo como KyoSumiVT. ¡Bienvenid@ a la manada! 💙

## Apoyar el proyecto

SharkTools y sus aplicaciones son gratis. Si te sirven, puedes apoyar su desarrollo en
[Ko-fi](https://ko-fi.com/kyosumi).

## Privacidad

No recoge datos: no hay cuentas, publicidad ni telemetría. Solo se conecta a GitHub para
leer el catálogo, buscar versiones y descargar instaladores, y a Hugging Face solo si
pides el motor de subtítulos de SharkCut (el mismo archivo que descargaría SharkCut).
Sus ajustes se guardan en `%APPDATA%\KyoSumiVT\SharkTools`. Todos los detalles, en la
[política de privacidad](PRIVACIDAD.md).

¿Has encontrado un error o tienes una idea? Mira cómo contarlo en
[CONTRIBUTING.md](CONTRIBUTING.md).

## Añadir una aplicación

Las aplicaciones están en [`catalogo.json`](catalogo.json). SharkTools lleva una copia
dentro y además lee la de la rama `main` de este repositorio cada vez que busca
actualizaciones, así que **una aplicación nueva aparece sin publicar un SharkTools nuevo**.

```json
{
  "id": "sharkcut",
  "nombre": "SharkCut",
  "lema": "Editor de video para VODs y shorts",
  "descripcion": "Texto de la tarjeta (hasta tres líneas).",
  "repo": "SharkCut",
  "id_instalador": "{8C1F3A52-6B7E-4E44-9B1E-5A2C7D3F9E10}",
  "ejecutable": "bin\\SharkCut.exe",
  "web": "https://kyosharkcode.github.io/SharkCut/",
  "color": "#3A7BD5",
  "categorias": ["Video"],
  "lema_en": "Video editor for VODs and shorts",
  "descripcion_en": "Card text in English.",
  "icono": "https://raw.githubusercontent.com/KyoSharkCode/SharkCut/main/src/app/icons/sharkcut.png"
}
```

Una aplicación anunciada que aún no ha salido solo necesita `id`, `nombre`, `categorias`,
sus textos y `"estado": "proximamente"`. Al publicarla, se quita el estado y se añade el
resto. Los textos `…_en` son la versión en inglés; si faltan, se muestra el español.
Una aplicación que ya se puede instalar pero sigue en desarrollo lleva
`"acceso_anticipado": true`, y SharkTools la marca como «Acceso anticipado» (las versiones
anteriores a la 0.1.1 ignoran el campo).

Las opciones al instalar van en `tareas` (tareas del instalador de Inno Setup) y `extras`
(descargas pesadas opcionales, con su tamaño, su SHA-256 y su destino dentro de
`%APPDATA%\KyoSumiVT`); ver las de SharkCut en `catalogo.json`.

Lo que tiene que cumplir la aplicación:

- Su repositorio está en la cuenta `KyoSharkCode` (SharkTools no instala desde ninguna otra).
- Publica sus versiones en GitHub Releases con la etiqueta `vX.Y.Z` y un instalador de
  Inno Setup llamado `…-Setup.exe`.
- `id_instalador` es el `AppId` de su `.iss` (con llaves) y `ejecutable` la ruta del
  programa dentro de la carpeta de instalación.

## Desarrollo

```bash
cargo test
```

```bash
cargo run
```

- `src/` — el núcleo (`catalog`, `releases`, `net`, `installed`, `library`) no dibuja nada y
  se prueba sin ventana; la interfaz (egui) está en `app.rs`, `widgets.rs` y `theme.rs`, y
  lo propio de Windows (bandeja, instancia única, notificaciones) en `shell.rs`.
- Cada texto se escribe donde se usa, en los dos idiomas: `tr("Abrir", "Open")` (`i18n.rs`).
- La interfaz sigue el tema «Marea Profunda» de SharkCut (`theme.rs` copia los valores de
  su `Theme.qml`).
- `SHARKTOOLS_SERVIDOR=http://…` hace que SharkTools pregunte a otro servidor que responda
  como GitHub, para probar versiones sin publicarlas.
- La página de descarga está en `web/` y se publica sola en GitHub Pages al cambiarla en `main`.
- El icono se genera con `python3 tools/icono/generar_icono.py` (necesita Pillow).

### Publicar una versión

1. Sube la versión en `Cargo.toml` y escribe `docs/novedades/X.Y.Z.md`.
2. Crea la etiqueta `vX.Y.Z`. La integración continua compila, crea el instalador y
   publica la versión en GitHub Releases, con las licencias de los componentes en
   `licenses/` (`cargo about`).

## Licencia

SharkTools es software libre bajo la licencia GPL 3.0 (ver [LICENSE](LICENSE)). El nombre
«SharkTools», el logotipo y el icono **no** están cubiertos por la GPL: ver
[MARCA.md](MARCA.md). Las licencias de los componentes de terceros están en
[`licenses/`](licenses/LEEME.md).

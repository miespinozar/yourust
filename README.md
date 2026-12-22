<p align="center">
  <img src="assets/icono/yourust.svg" width="128" alt="Ícono de yourust: una placa roja oxidada con Ferris al centro">
</p>

<h1 align="center">yourust</h1>

<p align="center">
  Un cliente nativo de YouTube Music para Linux, hecho en Rust con <a href="https://www.gpui.rs">GPUI</a>.<br>
  Sin navegador adentro, sin Electron: solo la música.
</p>

![Ahora suena, con la letra sincronizada](assets/capturas/ahora.png)

## Qué trae

**Escuchar**
- Streaming por bloques: la canción empieza al tiro y adelantar no espera a que baje entera.
- Canciones sin cortes entre una y otra (gapless), crossfade, normalización del volumen y un limitador.
- Con una cuenta **Premium**, audio en la mejor calidad (Opus a ~256 kbps o AAC a 256 kbps) y las canciones solo para Premium.
- Cola, aleatorio, aleatorio inteligente (mete canciones parecidas), repetir, repetir de A a B y radio desde cualquier canción.
- Ecualizador de 10 bandas, velocidad y tono, saltar silencios y temporizador para dormir.
- Podcasts (solo el audio), y retoma los episodios donde los dejaste.

**Tu cuenta**
- "Entrar con Google" abre una ventanita aparte que se cierra sola al terminar. La sesión queda en el llavero del sistema (KWallet / Secret Service).
- Tu inicio, tu biblioteca, las canciones que te gustan, tus playlists, tus podcasts y el historial.
- Lo que escuchas cuenta en tu historial de YouTube Music, como en la web.

**Encontrar**
- Búsqueda de canciones, álbumes, artistas y playlists. También puedes pegar un link de YouTube.
- Explorar: estrenos, listas de éxitos, ánimos y géneros.

**Letras**
- Letras sincronizadas de [LRCLib](https://lrclib.net), en modo karaoke. Clic en una línea para saltar a ese punto.

**Verse bien**
- 31 temas, la mayoría de la comunidad (cada uno con el crédito de su autor), en modo claro u oscuro, o como el sistema.
- Fondo de vidrio: la ventana queda translúcida y KWin desenfoca el escritorio detrás.
- Ventana propia sin marco, zoom y un mini reproductor en su propia ventanita.
- Tema propio con tus colores, a mano o desde [pywal](https://github.com/dylanaraps/pywal) (`scripts/tema-desde-pywal.sh`).

**El escritorio**
- Teclas multimedia y el reproductor del panel de KDE (MPRIS).
- Ícono en la bandeja, cerrar a la bandeja y abrir al iniciar sesión.
- Atajos globales que también funcionan en Wayland (Ctrl+Alt+Espacio, Ctrl+Alt+→/←…).
- Notificaciones cuando cambia la canción y la ventana no está al frente.

## Capturas

| | |
|:-:|:-:|
| ![El inicio de la cuenta](assets/capturas/inicio.png) | ![El panel de ajustes](assets/capturas/ajustes.png) |
| Inicio | Ajustes |
| ![Búsqueda](assets/capturas/busqueda.png) | ![Explorar](assets/capturas/explorar.png) |
| Búsqueda | Explorar |
| ![Ahora suena en modo claro](assets/capturas/ahora-claro.png) | ![Explorar en modo claro](assets/capturas/explorar-claro.png) |
| Modo claro | |
| ![Los temas, en los ajustes](assets/capturas/temas.png) | ![El mini reproductor](assets/capturas/mini.png) |
| Temas | Mini reproductor |

## Instalar

En [Releases](https://github.com/miespinozar/yourust/releases):

- **Linux**: el `.tar.gz` trae el ejecutable, el ícono y `instalar.sh`, que lo deja en `~/.local/bin` con su acceso directo.
- **Windows 10 u 11**: descomprime el `.zip` y abre `yourust.exe`. No se instala nada. La ventanita de "Entrar con Google" usa WebView2, que ya viene con Windows 11 (en Windows 10 se baja de Microsoft si falta). Windows SmartScreen puede avisar que la app no es conocida, porque el `.exe` no va firmado: "Más información" › "Ejecutar de todas formas".

## Compilar

Se necesita Rust (edición 2024, o sea 1.85 o más nuevo) y, en Fedora, estos paquetes:

```sh
sudo dnf install gtk3-devel webkit2gtk4.1-devel libsoup3-devel alsa-lib-devel \
    libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libxcb-devel \
    fontconfig-devel freetype-devel dbus-devel openssl-devel vulkan-loader-devel
```

Después:

```sh
git clone https://github.com/miespinozar/yourust
cd yourust
cargo run
```

La primera vez demora: compila GPUI entero.

Para que yourust aparezca en el menú de KDE, en el panel y en Alt+Tab (usa ImageMagick para el ícono):

```sh
cargo build
./scripts/instalar-icono.sh
```

### Dónde guarda sus cosas

| Qué | Dónde |
|---|---|
| Ajustes, tema propio, dónde quedaste | `~/.config/yourust/` |
| Caché (portadas, canciones, letras) | `~/.cache/yourust/` |
| Tu sesión | El llavero del sistema |

En Windows: los ajustes en `%APPDATA%\mati\yourust\config\`, la caché en `%LOCALAPPDATA%\mati\yourust\cache\` y la sesión en el Administrador de credenciales.

## Pruebas

```sh
cargo fmt --check
cargo clippy --all-targets
cargo test
```

Las pruebas que salen a internet están marcadas con `#[ignore]`. Algunas usan la sesión del llavero; para correr solo las que no la necesitan:

```sh
cargo test -- --ignored --skip con_la_sesion --skip la_cuenta
```

## Créditos

- Íconos de [Lucide](https://lucide.dev) (ISC).
- Ferris, del ícono, es de dominio público ([rustacean.net](https://rustacean.net)).
- El solver [EJS de yt-dlp](https://github.com/yt-dlp/ejs) (Unlicense, con meriyah ISC y astring MIT adentro), corriendo en QuickJS.
- Fuentes Inter, Figtree y DM Sans (SIL Open Font License).
- Los temas de la comunidad, cada uno con el nombre de su autor en Ajustes › Temas.
- Las letras, de [LRCLib](https://lrclib.net).

## Licencia

[GPL-3.0 o posterior](LICENSE): puedes usar, cambiar y compartir yourust, siempre que lo que compartas siga siendo libre y con la misma licencia.

yourust no tiene nada que ver con YouTube ni con Google. Es un proyecto personal hecho por gusto.

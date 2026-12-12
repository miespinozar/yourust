# Changelog

Todos los cambios de yourust quedan anotados aquí.

## [Sin publicar]

### Agregado
- Esqueleto de la app con GPUI 0.3.0: ventana, barra lateral con las páginas Inicio, Explorar y Biblioteca, contenido de ejemplo y barra del reproductor abajo.
- Colores del modo oscuro inspirados en ytm-rs, todos juntos en `src/tema.rs`.
- Fuente Noto Sans en toda la app, porque la fuente por defecto de GPUI no existe en Linux.
- Íconos de Lucide (licencia ISC) metidos dentro del ejecutable: play, anterior, siguiente y volumen en el reproductor, y uno por página en la barra lateral. Reemplazan a los símbolos de texto, que Noto Sans no trae.
- Ventana propia, sin el marco de KDE (como Nimbo): barra de título con el logo, arrastrar para mover, doble clic para maximizar y clic derecho para el menú de la ventana. Botones de minimizar (azul), maximizar o restaurar (amarillo) y cerrar (rojo) que se pintan con un brillito al pasar el mouse.
- Marco de la ventana con esquinas redondeadas, sombra y bordes para cambiar el tamaño con el mouse. Al maximizar o poner en mosaico, el marco desaparece.
- Ícono de la app: una placa de metal roja con el óxido comiéndose los bordes y Ferris al centro (`assets/icono/yourust.svg`; Ferris es de dominio público, el original está en `ferris-original.svg`).
- `scripts/instalar-icono.sh`: genera el ícono en PNG en todos los tamaños e instala el acceso directo (`assets/yourust.desktop`), para que yourust aparezca en el menú de KDE, el panel y Alt+Tab.
- Registro de errores y avisos en la terminal con `env_logger`; se ajusta con `RUST_LOG`.
- Motor de audio (`src/audio.rs`): un hilo propio con un `Player` de rodio. La interfaz le manda órdenes por un canal (reproducir, pausar, seguir, volumen) y lee la fase, la posición y la duración en números atómicos, sin esperar al audio. La tarjeta de sonido se abre recién con la primera canción.
- Streaming (`src/stream.rs`), con el mismo diseño que ytm-rs pero con hilos y `Condvar` en vez de tokio. La canción se pide por rangos HTTP en bloques: el primero de 64 KB, para que suene altiro, y los demás de 256 KB. 4 trabajadores bajan en paralelo, siempre desde donde está leyendo el decodificador, así lo que suena o el punto al que se adelantó llega primero. El decodificador lee los bloques como si fueran un archivo y, si uno no ha llegado, lo espera. Cada bloque se reintenta hasta 6 veces, esperando cada vez un poco más. Los archivos de más de 40 MB (mixes largos) no se guardan enteros: solo 40 bloques hacia adelante y 8 hacia atrás. Al cambiar de canción, los trabajadores paran solos.
- Suena YouTube (`src/innertube.rs`). Igual que ytm-rs, se le pregunta a `/player` como el cliente **visionOS**, que entrega las URLs sin cifrar y sin PO token. El `VISITOR_DATA` sale de la página de music.youtube.com y se guarda un día. Se elige la itag 140 (AAC, ~128 kbps) en el idioma original. Los motivos por los que YouTube no deja tocar algo llegan en español (`hl: es`, `gl: CL`); ytm-rs los pide en inglés.
- Cola de canciones (`src/cola.rs`). Mientras no exista la búsqueda, se le pasa a `YOURUST_VIDEO` **el link tal cual se copia** (`src/enlace.rs`): una canción (`watch?v=…`, `youtu.be/…`), un álbum o playlist (`playlist?list=…`), una canción dentro de un álbum (`watch?v=…&list=…`, que parte por esa canción) o un ID suelto. Sin link suena la Gymnopédie.
- Las canciones de un álbum se le piden a `/next` como el cliente de Android VR, igual que ytm-rs: ese cliente entrega las canciones del álbum, no los videoclips. Vienen con título, artista y duración. De un video suelto, los datos salen de `videoDetails` de `/player`.
- Funcionan los botones anterior y siguiente. "Anterior" vuelve al inicio de la canción si ya pasaron 3 segundos y, si no, va a la de antes. "Siguiente" se apaga en la última canción. Al terminar una canción, pasa sola a la siguiente (el motor cuenta las canciones que terminan solas y la app lo mira).
- En Inicio aparece la cola con el nombre del álbum: número, título, artista y duración de cada canción. La que suena queda en rojo con un parlante, y un clic en cualquiera la hace sonar.
- Debajo del título, el reproductor muestra el error de verdad cuando algo falla (antes decía "ver la terminal") y los avisos de la app ("Cargando el link…").
- El streaming habla con googlevideo: pide los pedazos con `&range=` en la URL (en vez de la cabecera `Range`), con el navegador de visionOS, y usa el tamaño que ya viene en `/player` sin preguntarlo.
- Adelantar un MP4, como en ytm-rs: para adelantar, Symphonia tiene que recorrer el MP4 entero, así que la canción parte con un decodificador que no adelanta y suena altiro. La primera vez que se adelanta, otro hilo abre un segundo decodificador sobre la misma descarga (un lector más), lo pone en el punto pedido y reemplaza al primero sin cortar. Mientras tanto, la barra se queda donde se pidió. Los OGG adelantan barato y parten pudiendo.
- Si la descarga falla a mitad de canción, el reproductor muestra el error en vez de hacer como que la canción terminó.
- Cada canción se abre en su propio hilo (preguntar el tamaño, esperar el primer bloque y preparar el decodificador). Lleva un número de "generación": si mientras tanto se pidió otra canción, la vieja se ignora al llegar y su descarga para.
- Canción de prueba: Gymnopédie No. 1 de Erik Satie (CC0, Wikimedia Commons), en OGG con FLAC adentro.
- El botón de play funciona: reproduce, pausa y sigue. Muestra el ícono de pausa mientras suena o mientras baja la canción.
- La barra del reproductor muestra la canción, "Cargando…" o el error, el tiempo transcurrido, la duración, la barra de progreso y el volumen. Se redibuja 5 veces por segundo mientras suena y cada vez que cambia de fase.
- Barras de progreso y de volumen que se mueven con el mouse: clic para saltar a un punto, o arrastrar (sigue funcionando aunque el mouse se salga de la barra). En el volumen también funciona la ruedita del mouse, de a 5 %. Es un solo deslizador que usan las dos barras.
- Las barras tienen una bolita roja (el color de acento) en la punta, para ver qué se está agarrando.
- Botones para retroceder y avanzar 5 segundos a los lados del play (anterior / -5 / play / +5 / siguiente), con los íconos `rotate-ccw` y `rotate-cw` de Lucide y el número al medio. No pasan del inicio ni del final de la canción.
- Adelantar la canción (`Orden::Adelantar`). Al arrastrar llegan decenas de saltos por segundo, así que el motor los junta y solo aplica el último.
- Pruebas: formato de tiempo (0:00, 3:07, 1:02:45), fases del motor, volumen, en qué punto de la barra cae un clic y adónde llegan los saltos de 5 segundos. Pruebas del streaming sin internet: las cuentas de bloques, a quién le toca cada bloque, la ventana, el lector esperando bloques que llegan de a poco, adelantar, una descarga que falla y la cancelación. InnerTube: sacar el `VISITOR_DATA`, elegir la 140 en el idioma original, el caso sin AAC, leer las canciones de un álbum y los datos de un video, duraciones y textos de YouTube. Links: canción, álbum, canción dentro de un álbum, IDs sueltos y lo que no es link. Cola: avanzar, retroceder, saltar a una y buscar una canción por su ID. Tres pruebas con `#[ignore]` usan internet de verdad (`cargo test -- --ignored`): la Gymnopédie por streaming, YouTube entregando el audio de un video, ese video abriéndose y adelantando con el segundo decodificador, y las 10 canciones del álbum BERSERKERS.

### Arreglado
- El volumen ya no parte a todo dar. La barra usa una curva cúbica, la de PulseAudio y ytm-rs. El oído escucha el volumen en forma logarítmica, así que con la barra lineal casi todo el cambio quedaba en la puntita de abajo y el 70 % con que partía sonaba casi al máximo. Ahora la mitad de la barra son −18 dB y parte en 60 % (unos −13 dB).
- Normalización con el `loudnessDb` de YouTube, como ytm-rs: las canciones más fuertes que el objetivo de YouTube (−14 LUFS) se bajan para que no griten más que el resto. Las más bajitas todavía no se suben: eso necesita un limitador para no saturar los peaks, que ytm-rs sí tiene. La terminal muestra cuánto se bajó cada canción.
- Ya no aparece "audio stream error: Buffer underrun/overrun occurred." en la terminal. En `cargo run`, Symphonia decodificaba sin optimizar y el audio no alcanzaba a llegar a la tarjeta de sonido. Ahora las dependencias se compilan con `opt-level = 2` también en debug, como en ytm-rs. Los errores de la tarjeta de sonido pasan por el registro y los cortes de un instante solo se ven con `RUST_LOG=yourust=debug`.

### Notas
- `gpui_platform` necesita las features `wayland` y `x11`. Sin ellas, la app arranca sin pantalla y nunca abre la ventana.
- En Fedora hacen falta `libxkbcommon-x11-devel` (para compilar) y `alsa-lib-devel` (para el audio).
- Wikimedia responde 429 si el User-Agent no dice dónde encontrar la app; por eso lleva el enlace al repo.

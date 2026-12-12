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

### Notas
- `gpui_platform` necesita las features `wayland` y `x11`. Sin ellas, la app arranca sin pantalla y nunca abre la ventana.
- En Fedora hacen falta `libxkbcommon-x11-devel` (para compilar) y `alsa-lib-devel` (para el audio).

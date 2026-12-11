#!/usr/bin/env bash
# Instala el ícono y el acceso directo de yourust para tu usuario,
# así aparece en el menú de KDE, el panel y Alt+Tab.
#
# KDE dibuja los SVG con Qt, que no soporta los filtros del óxido,
# así que se generan PNG en todos los tamaños con ImageMagick.
#
# Uso: ./scripts/instalar-icono.sh   (desde la carpeta del proyecto)

set -euo pipefail

# ---- Rutas ------------------------------------------------------------------

PROYECTO="$(cd "$(dirname "$0")/.." && pwd)"
SVG="$PROYECTO/assets/icono/yourust.svg"
ICONOS="$HOME/.local/share/icons/hicolor"
APPS="$HOME/.local/share/applications"

# ---- Íconos -----------------------------------------------------------------

for tamano in 16 22 24 32 48 64 128 256 512; do
    carpeta="$ICONOS/${tamano}x${tamano}/apps"
    mkdir -p "$carpeta"
    magick -background none "$SVG" -resize "${tamano}x${tamano}" "$carpeta/yourust.png"
done

# ---- Acceso directo ---------------------------------------------------------

# Por ahora apunta al ejecutable de desarrollo (cargo build)
sed "s|@EJECUTABLE@|$PROYECTO/target/debug/yourust|" \
    "$PROYECTO/assets/yourust.desktop" > "$APPS/yourust.desktop"

# ---- Avisarle a KDE ---------------------------------------------------------

gtk-update-icon-cache -f -t "$ICONOS" 2>/dev/null || true
update-desktop-database "$APPS" 2>/dev/null || true
kbuildsycoca6 2>/dev/null || true

echo "Listo: ícono y acceso directo de yourust instalados"

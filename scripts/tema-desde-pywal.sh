#!/usr/bin/env bash
# Arma el tema propio de yourust (~/.config/yourust/tema.json) con los colores de pywal
# (~/.cache/wal/colors.json), los que saca del fondo de pantalla.
#
# Uso: scripts/tema-desde-pywal.sh   (después de correr `wal -i <imagen>`)
# En yourust: Opciones › Tema › "Tema propio" (al final de la lista).

set -euo pipefail

# ---- Rutas ------------------------------------------------------------------

COLORES="${XDG_CACHE_HOME:-$HOME/.cache}/wal/colors.json"
DESTINO="${XDG_CONFIG_HOME:-$HOME/.config}/yourust/tema.json"

if [ ! -f "$COLORES" ]; then
    echo "No encontré $COLORES: corre pywal primero (wal -i <imagen>)."
    exit 1
fi

mkdir -p "$(dirname "$DESTINO")"

# ---- Pasar los colores --------------------------------------------------------
# De pywal: el fondo y el texto especiales, y el color 4 como acento (el que suele
# quedar más vivo). Es claro si el fondo es claro.

python3 -I - "$COLORES" "$DESTINO" <<'PY'
import json, sys

colores = json.load(open(sys.argv[1]))
fondo = colores["special"]["background"]
texto = colores["special"]["foreground"]
acento = colores["colors"]["color4"]

def luz(hex):
    r, g, b = (int(hex[i:i + 2], 16) / 255 for i in (1, 3, 5))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b

tema = {
    "nombre": "pywal",
    "fondo": fondo,
    "texto": texto,
    "acento": acento,
    "claro": luz(fondo) > 0.5,
    "fondo_ahora_suena": "animado",
}
json.dump(tema, open(sys.argv[2], "w"), indent=2)
print(f"Listo: {sys.argv[2]} (fondo {fondo}, texto {texto}, acento {acento})")
PY

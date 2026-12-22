#!/usr/bin/env bash
# Empaqueta HiveLearn para Linux en un solo archivo AppImage.
# Uso: packaging/linux/appimage.sh [--install] [carpeta-salida]
#   --install  lo copia además a ~/AppImages y lo añade al menú de aplicaciones del usuario.
#
# Las bibliotecas del sistema (Wayland, X11, Vulkan, ALSA, D-Bus, Fontconfig) no se incluyen: se usan las de la
# distribución, para no arrastrar controladores gráficos que no le corresponden.
set -euo pipefail
cd "$(dirname "$0")/../.."
INSTALL=0
if [ "${1:-}" = "--install" ]; then INSTALL=1; shift; fi
OUT="${1:-dist}"
TARGET="${CARGO_TARGET_DIR:-target}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# Versiones fijas y comprobadas de las dos herramientas de AppImage.
TOOL_VERSION=1.9.1
RT_VERSION=20251108
case "$(uname -m)" in
  x86_64) ARCH=x86_64; TOOL_SHA=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0; RT_SHA=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64 | arm64) ARCH=aarch64; TOOL_SHA=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158; RT_SHA=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "Arquitectura no soportada: $(uname -m)" >&2; exit 1 ;;
esac

# fetch <destino> <sha256> <url>
fetch() {
  [ -f "$1" ] && return
  mkdir -p "$(dirname "$1")"
  curl -fsSL --retry 5 --retry-delay 5 --retry-all-errors -o "$1.part" "$3"
  echo "$2  $1.part" | sha256sum -c - >/dev/null || { echo "$1: la suma SHA-256 no coincide" >&2; rm -f "$1.part"; exit 1; }
  chmod +x "$1.part"
  mv "$1.part" "$1"
}
TOOL="$TARGET/tools/appimagetool-$TOOL_VERSION-$ARCH.AppImage"
RUNTIME="$TARGET/tools/runtime-$RT_VERSION-$ARCH"
fetch "$TOOL" "$TOOL_SHA" "https://github.com/AppImage/appimagetool/releases/download/$TOOL_VERSION/appimagetool-$ARCH.AppImage"
fetch "$RUNTIME" "$RT_SHA" "https://github.com/AppImage/type2-runtime/releases/download/$RT_VERSION/runtime-$ARCH"

cargo build --release --locked --bin hivelearn-desktop

APPDIR="$(mktemp -d)"
trap 'rm -rf "$APPDIR"' EXIT
chmod 755 "$APPDIR"
install -Dm755 "$TARGET/release/hivelearn-desktop" "$APPDIR/usr/bin/hivelearn-desktop"
install -Dm644 assets/models/CREDITS.md "$APPDIR/usr/share/doc/hivelearn/CREDITS.md"
install -m644 packaging/linux/hivelearn.svg packaging/linux/hivelearn.desktop "$APPDIR/"
ln -s hivelearn.svg "$APPDIR/.DirIcon"
ln -s usr/bin/hivelearn-desktop "$APPDIR/AppRun"

mkdir -p "$OUT"
FILE="$OUT/hivelearn_${VERSION}_linux-${ARCH}.AppImage"
# Extraer y ejecutar: así no hace falta FUSE para empaquetar.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" "$TOOL" --no-appstream --runtime-file "$RUNTIME" "$APPDIR" "$FILE" >/dev/null
chmod +x "$FILE"
echo "Listo: $FILE"

if [ "$INSTALL" = 1 ]; then
  APP="$HOME/AppImages/hivelearn.appimage"
  ICON="$HOME/AppImages/.icons/hivelearn"
  MENU="${XDG_DATA_HOME:-$HOME/.local/share}/applications/hivelearn.desktop"
  install -Dm644 packaging/linux/hivelearn.svg "$ICON"
  # Se cambia de una vez: si la app está abierta, sigue con el archivo anterior.
  install -m755 "$FILE" "$APP.new"
  mv -f "$APP.new" "$APP"
  mkdir -p "$(dirname "$MENU")"
  sed -e "s|^Exec=.*|Exec=\"$APP\"|" -e "s|^Icon=.*|Icon=$ICON|" packaging/linux/hivelearn.desktop > "$MENU"
  update-desktop-database "$(dirname "$MENU")" 2>/dev/null || true
  echo "Instalado: $APP (menú de aplicaciones: «HiveLearn»)"
fi

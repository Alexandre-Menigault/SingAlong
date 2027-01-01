#!/bin/bash
# Construit SingAlong-x86_64.AppImage (binaire release + lanceur + icône + bibliothèques non système).
#
# Prérequis : toolchain Rust, curl, squashfs-tools. `appimagetool` est téléchargé si absent.
# Les bibliothèques qui doivent venir du système (glibc, ALSA/PipeWire, GPU/Vulkan/GL, X11,
# Wayland, fontconfig…) ne sont PAS embarquées ; elles sont chargées depuis la machine.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
OUT="${OUT:-$ROOT/dist}"
APPDIR="$ROOT/target/AppDir"
ARCH="$(uname -m)"

cargo build --release -p singalong-ui
BIN="$ROOT/target/release/singalong-ui"

rm -rf "$APPDIR"
install -Dm755 "$BIN" "$APPDIR/usr/bin/singalong-ui"
install -Dm644 packaging/singalong.desktop "$APPDIR/usr/share/applications/singalong.desktop"
install -Dm644 packaging/singalong.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/singalong.svg"
install -Dm644 packaging/singalong.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/singalong.png"
# racine de l'AppDir : fichiers attendus par le format AppImage
cp packaging/singalong.desktop "$APPDIR/singalong.desktop"
cp packaging/singalong.png "$APPDIR/singalong.png"
cp packaging/singalong.png "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/singalong-ui" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"

# --- bibliothèques dynamiques à embarquer : uniquement les dépendances DIRECTES du binaire
# qui ne sont pas des bibliothèques « système » (celles-ci, et leurs propres dépendances,
# viennent de la machine).
SYSTEM_RE='^(linux-vdso|ld-linux|libc|libm|libdl|libpthread|librt|libutil|libresolv|libnsl|libgcc_s|libstdc\+\+|libasound|libpipewire|libpulse|libjack|libvulkan|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libdrm|libgbm|libX11|libXau|libXdmcp|libxcb|libXcursor|libXrandr|libXi|libXext|libXrender|libXfixes|libxkbcommon|libwayland|libfontconfig|libfreetype|libexpat|libdbus|libsystemd|libselinux|libcap|libz)\.'
mkdir -p "$APPDIR/usr/lib"
EMBEDDED=0
for name in $(readelf -d "$BIN" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p'); do
  if ! echo "$name" | grep -Eq "$SYSTEM_RE"; then
    path="$(ldd "$BIN" | awk -v n="$name" '$1 == n {print $3}')"
    [ -n "$path" ] && { echo "  + embarque $name"; cp -L "$path" "$APPDIR/usr/lib/"; EMBEDDED=$((EMBEDDED+1)); }
  fi
done
echo "  ($EMBEDDED bibliothèque(s) embarquée(s) ; les autres viennent du système)"

# --- appimagetool
TOOL="${APPIMAGETOOL:-$ROOT/target/appimagetool}"
if [ ! -x "$TOOL" ]; then
  curl -fL -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${ARCH}.AppImage"
  chmod +x "$TOOL"
fi

mkdir -p "$OUT"
ARCH="$ARCH" "$TOOL" --appimage-extract-and-run --no-appstream "$APPDIR" "$OUT/SingAlong-${ARCH}.AppImage"
echo "→ $OUT/SingAlong-${ARCH}.AppImage"

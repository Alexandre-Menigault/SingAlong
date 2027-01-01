#!/bin/sh
# Intègre l'AppImage au bureau : entrée de menu + icône (nécessaire à KDE pour associer la fenêtre
# au lecteur MPRIS : tooltip de la barre des tâches avec pochette et boutons).
# Usage : packaging/integrate-appimage.sh /chemin/vers/SingAlong-x86_64.AppImage
set -e
APPIMAGE="$(readlink -f "${1:?Usage : $0 /chemin/vers/SingAlong-x86_64.AppImage}")"
[ -f "$APPIMAGE" ] || { echo "Fichier introuvable : $APPIMAGE" >&2; exit 1; }
chmod +x "$APPIMAGE"
HERE="$(dirname "$(readlink -f "$0")")"

install -d "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
sed "s|^Exec=.*|Exec=\"$APPIMAGE\"|" "$HERE/singalong.desktop" > "$HOME/.local/share/applications/singalong.desktop"
install -m 644 "$HERE/singalong.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/singalong.svg"

update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
kbuildsycoca6 2>/dev/null || true
echo "Intégré : « SingAlong » apparaît dans le menu des applications."

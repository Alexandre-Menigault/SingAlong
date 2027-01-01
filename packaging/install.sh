#!/bin/sh
# Installe SingAlong pour l'utilisateur courant : binaire, fichier .desktop et icône.
# Le fichier .desktop (identifiant « singalong ») permet à KDE d'associer la fenêtre, son icône
# et le lecteur MPRIS : tooltip de la barre des tâches avec pochette et boutons, touches média.
set -e
cd "$(dirname "$0")/.."

cargo install --path crates/ui --locked

BIN="$HOME/.cargo/bin/singalong-ui"
install -d "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
sed "s|^Exec=.*|Exec=$BIN|" packaging/singalong.desktop > "$HOME/.local/share/applications/singalong.desktop"
install -m 644 packaging/singalong.svg "$HOME/.local/share/icons/hicolor/scalable/apps/singalong.svg"

update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
kbuildsycoca6 2>/dev/null || true
echo "Installé. Lance « SingAlong » depuis le menu des applications (ou singalong-ui)."

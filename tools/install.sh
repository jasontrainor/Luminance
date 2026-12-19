#!/bin/sh
# Builds the desktop app and installs it for the current user:
#   ~/.local/bin/jf_fe, a launcher entry, and the icon.
set -e
cd "$(dirname "$0")/../desktop"
cargo build --release -p app
install -Dm755 target/release/jf_fe "$HOME/.local/bin/jf_fe"
install -Dm644 ../packaging/jf_fe.desktop "$HOME/.local/share/applications/jf_fe.desktop"
install -Dm644 ../packaging/jf_fe.svg "$HOME/.local/share/icons/hicolor/scalable/apps/jf_fe.svg"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
echo "Installed. Start it from the menu or run: jf_fe"

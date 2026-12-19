#!/bin/sh
# Builds the desktop app and installs it for the current user:
#   ~/.local/bin/luminance, a launcher entry, and the icon.
set -e
cd "$(dirname "$0")/../desktop"
cargo build --release -p app
install -Dm755 target/release/luminance "$HOME/.local/bin/luminance"
install -Dm644 ../packaging/luminance.desktop "$HOME/.local/share/applications/luminance.desktop"
install -Dm644 ../packaging/luminance.svg "$HOME/.local/share/icons/hicolor/scalable/apps/luminance.svg"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
echo "Installed. Start it from the menu or run: luminance"

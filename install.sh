#!/usr/bin/env bash
# Builds Wayview and installs it for you alone, under ~/.local. With --default it also becomes
# what opens every kind of picture it knows; what did before is kept in
# ~/.config/wayview/defaults-before.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release -p wayview
data=${XDG_DATA_HOME:-$HOME/.local/share}
install -Dm755 target/release/wayview "$HOME/.local/bin/wayview"
install -Dm644 data/wayview.svg "$data/icons/hicolor/scalable/apps/wayview.svg"
mkdir -p "$data/applications"
# Its whole path: launchers don't always look in ~/.local/bin.
sed "s#^Exec=wayview#Exec=$HOME/.local/bin/wayview#" data/wayview.desktop > "$data/applications/wayview.desktop"
update-desktop-database "$data/applications" 2>/dev/null || true
if [ "${1:-}" = --default ]; then
    types=$(sed -n 's/^MimeType=//p' data/wayview.desktop | tr ';' ' ')
    before=${XDG_CONFIG_HOME:-$HOME/.config}/wayview/defaults-before
    mkdir -p "$(dirname "$before")"
    [ -f "$before" ] || for type in $types; do echo "$type $(xdg-mime query default "$type")"; done > "$before"
    # shellcheck disable=SC2086
    xdg-mime default wayview.desktop $types
fi
echo installed

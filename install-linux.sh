#!/usr/bin/env bash
# Installs ViceLauncher for the current user: a ~/.local/bin/vicelauncher symlink, a desktop entry and an icon.
# Nothing is copied: the launcher keeps running from this folder, so `git pull` here updates it.
#
#   ./install-linux.sh            install
#   ./install-linux.sh --uninstall  remove the symlink, desktop entry and icon (settings and ports stay)
set -euo pipefail

APP_ID="io.github.luckyhead11.ViceLauncher"
HERE="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN="$HOME/.local/bin"
DESKTOP="$DATA/applications/$APP_ID.desktop"
DESKTOP_OLD="$DATA/applications/vicelauncher.desktop"
ICON="$DATA/icons/hicolor/256x256/apps/$APP_ID.png"

# Desktop entries are a command line: a path with a space has to be quoted and escaped.
DESKTOP_EXEC="\"$HERE/vicelauncher\""

if [[ "${1:-}" == "--uninstall" ]]; then
    shift
    PURGE=0
    for arg in "$@"; do
        case "$arg" in
            --purge) PURGE=1 ;;
            *) echo "Unknown option for --uninstall: $arg" >&2; exit 2 ;;
        esac
    done
    [[ -L "$BIN/vicelauncher" ]] && rm -f "$BIN/vicelauncher"
    rm -f "$DESKTOP" "$DESKTOP_OLD" "$ICON"
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$DATA/applications" || true
    if [[ "$PURGE" -eq 1 ]]; then
        # --purge also removes settings, caches and every port this launcher installed.
        "$HERE/vicelauncher" --purge || true
        echo "Removed the launcher entry, settings and ports."
    else
        echo "Removed the launcher entry. Settings and ports are kept; add --purge to remove them too."
    fi
    exit 0
fi

python3 - <<'PY' || { echo "ViceLauncher needs Python 3 with PyGObject and GTK 4:"; \
    echo "  Fedora:        sudo dnf install python3-gobject gtk4"; \
    echo "  Debian/Ubuntu: sudo apt install python3-gi gir1.2-gtk-4.0"; \
    echo "  Arch:          sudo pacman -S python-gobject gtk4"; exit 1; }
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: F401
PY

chmod +x "$HERE/vicelauncher"
mkdir -p "$BIN" "$(dirname "$DESKTOP")" "$(dirname "$ICON")"

if [[ -e "$BIN/vicelauncher" && ! -L "$BIN/vicelauncher" ]]; then
    echo "$BIN/vicelauncher exists and is not a symlink; leaving it alone." >&2
else
    ln -sfn "$HERE/vicelauncher" "$BIN/vicelauncher"
fi

# The tarball keeps logo.png beside this script; a git checkout keeps it in src/.
LOGO="$HERE/logo.png"
[ -f "$LOGO" ] || LOGO="$HERE/src/logo.png"
if [ -f "$LOGO" ]; then
    cp -f "$LOGO" "$ICON"
else
    echo "logo.png not found; the menu entry will use the theme's icon." >&2
fi

cat > "$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=ViceLauncher
GenericName=GTA VI port launcher
Comment=Install and run the public GTA VI PC port projects, with Proton for Windows builds
Exec=$DESKTOP_EXEC
TryExec=$HERE/vicelauncher
# The application id names the desktop entry so desktop shells match the running window and its icon.
Icon=$APP_ID
Terminal=false
Categories=Game;
Keywords=GTA;Proton;Wine;launcher;
StartupNotify=true
StartupWMClass=$APP_ID
EOF
chmod 644 "$DESKTOP"
rm -f "$DESKTOP_OLD"

command -v update-desktop-database >/dev/null && update-desktop-database -q "$DATA/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -f -t "$DATA/icons/hicolor" 2>/dev/null || true

echo "Installed:"
echo "  $BIN/vicelauncher -> $HERE/vicelauncher"
echo "  $DESKTOP"
echo "  $ICON"
case ":$PATH:" in *":$BIN:"*) ;; *) echo "Note: $BIN is not on your PATH; the menu entry still works." ;; esac

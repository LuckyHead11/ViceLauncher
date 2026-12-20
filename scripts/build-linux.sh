#!/usr/bin/env bash
# Build Linux release packages for ViceLauncher:
#   - dist/ViceLauncher-<version>-linux-x86_64.tar.gz   (portable archive)
#   - dist/ViceLauncher-<version>-linux-x86_64.AppImage (single-file AppImage)
#   - dist/ViceLauncher-<version>-linux-x86_64-SHA256SUMS.txt
#
# Usage:
#   ./scripts/build-linux.sh [--version 1.0.3] [--out dist] [--tarball-only] [--fetch-appimagetool]
set -euo pipefail

APP_ID="io.github.luckyhead11.ViceLauncher"
HERE="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.." && pwd)"
OUT_DIR="$HERE/dist"
VERSION=""
TARBALL_ONLY=0
FETCH_APPIMAGETOOL=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version)
            VERSION="${2#v}"
            shift 2
            ;;
        --out)
            OUT_DIR="$2"
            shift 2
            ;;
        --tarball-only)
            TARBALL_ONLY=1
            shift
            ;;
        --fetch-appimagetool)
            FETCH_APPIMAGETOOL=1
            shift
            ;;
        -h|--help)
            sed -n '2,10p' "$0"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

if [[ -z "$VERSION" ]]; then
    VERSION="$(sed -n 's:.*<Version>\([0-9][0-9.]*\)</Version>.*:\1:p' "$HERE/src/ViceLauncher.csproj" | head -n 1)"
    VERSION="${VERSION:-1.0.3}"
fi

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

copy_payload() {
    local dest="$1"
    mkdir -p "$dest/linux" "$dest/Recipes"
    cp -a "$HERE/vicelauncher" "$HERE/install-linux.sh" "$HERE/uninstall-linux.sh" "$HERE/src/logo.png" "$HERE/src/logo-christmas.png" "$HERE/github.svg" "$HERE/LICENSE" "$HERE/README.md" "$dest/"
    # The runner catalogue and the known-build list come from the repository root.
    cp -a "$HERE/runners.json" "$HERE/game-builds.json" "$dest/"
    # Shipped fallbacks (tracker, mods) so the first start and the Mods tab work offline.
    mkdir -p "$dest/Data"
    cp -a "$HERE/Data/." "$dest/Data/"
    cp -a "$HERE/Recipes/"*.json "$dest/Recipes/"
    # Pre-made saves that ship with a port keep the same layout as the repository.
    if [ -d "$HERE/Saves" ]; then
        mkdir -p "$dest/Saves"
        cp -a "$HERE/Saves/." "$dest/Saves/"
    fi
    cp -a "$HERE/linux/vicelauncher" "$dest/linux/"
    find "$dest/linux" -type d -name '__pycache__' -exec rm -rf {} +
    find "$dest/linux" -type f -name '*.py[cod]' -delete
    printf '%s\n' "$VERSION" > "$dest/VERSION"
    chmod +x "$dest/vicelauncher" "$dest/install-linux.sh" "$dest/uninstall-linux.sh"
}

# 1. Portable tarball
PKG_NAME="ViceLauncher-${VERSION}-linux-x86_64"
TAR_STAGE="$STAGE/$PKG_NAME"
copy_payload "$TAR_STAGE"
TAR_OUT="$OUT_DIR/${PKG_NAME}.tar.gz"
tar -C "$STAGE" -czf "$TAR_OUT" "$PKG_NAME"
echo "Built tarball:  $TAR_OUT"

# 2. AppImage
APPIMAGE_OUT="$OUT_DIR/${PKG_NAME}.AppImage"
if [[ "$TARBALL_ONLY" -eq 0 ]]; then
    APPIMAGETOOL="${APPIMAGETOOL:-}"
    if [[ -z "$APPIMAGETOOL" ]]; then
        APPIMAGETOOL="$(command -v appimagetool || true)"
    fi
    if [[ -z "$APPIMAGETOOL" && "$FETCH_APPIMAGETOOL" -eq 1 ]]; then
        APPIMAGETOOL="$STAGE/appimagetool-x86_64.AppImage"
        echo "Downloading appimagetool…"
        curl -fsSL -o "$APPIMAGETOOL" \
            "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
        chmod +x "$APPIMAGETOOL"
    fi

    if [[ -z "$APPIMAGETOOL" ]]; then
        echo "appimagetool not found; pass --fetch-appimagetool, set APPIMAGETOOL, or pass --tarball-only." >&2
        exit 1
    fi

    APPDIR="$STAGE/ViceLauncher.AppDir"
    PAYLOAD="$APPDIR/usr/share/vicelauncher"
    copy_payload "$PAYLOAD"
    rm -f "$PAYLOAD/install-linux.sh" "$PAYLOAD/uninstall-linux.sh"

    cp -f "$HERE/src/logo.png" "$APPDIR/$APP_ID.png"
    ln -sf "$APP_ID.png" "$APPDIR/.DirIcon"

    cat > "$APPDIR/$APP_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViceLauncher
GenericName=GTA VI port launcher
Comment=Install and run the public GTA VI PC port projects, with Proton for Windows builds
Exec=vicelauncher
Icon=$APP_ID
Terminal=false
Categories=Game;
Keywords=GTA;Proton;Wine;launcher;
StartupNotify=true
StartupWMClass=$APP_ID
EOF
    if command -v desktop-file-validate >/dev/null 2>&1; then
        desktop-file-validate "$APPDIR/$APP_ID.desktop"
    fi

    cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "$0")")"
APP="$HERE/usr/share/vicelauncher/vicelauncher"

# Headless CLI flags do not require GTK 4.
for arg in "$@"; do
    case "$arg" in
        --selftest|--purge|--list-protons|--version|--help|-h)
            exec python3 "$APP" "$@"
            ;;
    esac
done

if ! python3 -c 'import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk; assert (Gtk.get_major_version(), Gtk.get_minor_version()) >= (4, 10)' 2>/dev/null; then
    MSG="ViceLauncher needs Python 3 with PyGObject and GTK 4.10+.

Install them for your distribution:
  Fedora:        sudo dnf install python3-gobject gtk4
  Debian/Ubuntu: sudo apt install python3-gi gir1.2-gtk-4.0
  Arch:          sudo pacman -S python-gobject gtk4"
    echo "$MSG" >&2
    if command -v zenity >/dev/null 2>&1; then
        zenity --error --title="ViceLauncher" --text="$MSG" 2>/dev/null || true
    elif command -v kdialog >/dev/null 2>&1; then
        kdialog --error "$MSG" --title "ViceLauncher" 2>/dev/null || true
    fi
    exit 1
fi

# Register this AppImage with the user's menu so desktop shells (Wayland and X11) can match
# the window's application id to a desktop entry with the ViceLauncher icon. Leave an entry
# installed by a package or install-linux.sh alone.
APP_ID="io.github.luckyhead11.ViceLauncher"
ensure_desktop() {
    [[ -n "${APPIMAGE:-}" && -f "$APPIMAGE" ]] || return 0
    local data="${XDG_DATA_HOME:-$HOME/.local/share}"
    local apps="$data/applications"
    local icons="$data/icons/hicolor/256x256/apps"
    local desktop="$apps/$APP_ID.desktop"
    local icon="$icons/$APP_ID.png"
    if [[ -f "$desktop" ]] && ! grep -q '^X-ViceLauncher-AppImage=true$' "$desktop" 2>/dev/null; then
        return 0
    fi
    mkdir -p "$apps" "$icons" 2>/dev/null || return 0
    cp -f "$HERE/$APP_ID.png" "$icon" 2>/dev/null || return 0
    local exec_path="$APPIMAGE"
    exec_path="${exec_path//\\/\\\\}"
    exec_path="${exec_path//\"/\\\"}"
    exec_path="${exec_path//\$/\\\$}"
    exec_path="${exec_path//\`/\\\`}"
    exec_path="${exec_path//%/%%}"
    cat > "$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=ViceLauncher
GenericName=GTA VI port launcher
Comment=Install and run the public GTA VI PC port projects, with Proton for Windows builds
Exec="$exec_path"
Icon=$APP_ID
Terminal=false
Categories=Game;
Keywords=GTA;Proton;Wine;launcher;
StartupNotify=true
StartupWMClass=$APP_ID
X-ViceLauncher-AppImage=true
DESKTOP
    chmod 644 "$desktop" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$apps" >/dev/null 2>&1 || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -f -t "$data/icons/hicolor" >/dev/null 2>&1 || true
}
ensure_desktop

exec python3 "$APP" "$@"
EOF
    chmod +x "$APPDIR/AppRun"

    ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run --no-appstream "$APPDIR" "$APPIMAGE_OUT"
    chmod +x "$APPIMAGE_OUT"
    echo "Built AppImage: $APPIMAGE_OUT"
fi

# 3. Debian package: /opt/vicelauncher plus a /usr/bin entry, the desktop file and the icon.
DEB_OUT="$OUT_DIR/${PKG_NAME}.deb"
if command -v dpkg-deb >/dev/null 2>&1; then
    DEB_ROOT="$STAGE/deb-root"
    mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/opt" "$DEB_ROOT/usr/bin" \
             "$DEB_ROOT/usr/share/applications" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps"
    copy_payload "$DEB_ROOT/opt/vicelauncher"
    ln -sf /opt/vicelauncher/vicelauncher "$DEB_ROOT/usr/bin/vicelauncher"
    cp -f "$HERE/src/logo.png" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
    cat > "$DEB_ROOT/usr/share/applications/$APP_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViceLauncher
GenericName=GTA VI port launcher
Comment=Install and run the public GTA VI PC port projects, with Proton for Windows builds
Exec=/opt/vicelauncher/vicelauncher
TryExec=/opt/vicelauncher/vicelauncher
Icon=$APP_ID
Terminal=false
Categories=Game;
Keywords=GTA;Proton;Wine;launcher;
StartupNotify=true
StartupWMClass=$APP_ID
EOF
    cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: vicelauncher
Version: $VERSION
Section: games
Priority: optional
Architecture: amd64
Depends: python3, python3-gi, gir1.2-gtk-4.0
Maintainer: ViceLauncher maintainers <luckyhead11@users.noreply.github.com>
Homepage: https://luckyhead11.github.io/ViceLauncher/
Description: Launcher for the public GTA VI PC port projects
 Installs the ports you pick into a workspace on the game's drive, links the game instead of
 copying it, and runs Windows builds through Proton. Removes with: sudo apt remove vicelauncher
EOF
    dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_OUT" >/dev/null
    echo "Built Debian:   $DEB_OUT"
else
    echo "dpkg-deb not found; skipping the .deb" >&2
fi

# 4. RPM package, same layout, for Fedora and the other rpm distributions.
RPM_OUT="$OUT_DIR/${PKG_NAME}.rpm"
if command -v rpmbuild >/dev/null 2>&1; then
    RPM_TOP="$STAGE/rpm"
    mkdir -p "$RPM_TOP/SPECS" "$RPM_TOP/SOURCES" "$RPM_TOP/BUILD" "$RPM_TOP/BUILDROOT" "$RPM_TOP/RPMS" "$RPM_TOP/SRPMS"
    copy_payload "$RPM_TOP/SOURCES/payload"
    cp -f "$HERE/src/logo.png" "$RPM_TOP/SOURCES/icon.png"
    cat > "$RPM_TOP/SOURCES/$APP_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=ViceLauncher
GenericName=GTA VI port launcher
Comment=Install and run the public GTA VI PC port projects, with Proton for Windows builds
Exec=/opt/vicelauncher/vicelauncher
TryExec=/opt/vicelauncher/vicelauncher
Icon=$APP_ID
Terminal=false
Categories=Game;
Keywords=GTA;Proton;Wine;launcher;
StartupNotify=true
StartupWMClass=$APP_ID
EOF
    cat > "$RPM_TOP/SPECS/vicelauncher.spec" <<EOF
Name:           vicelauncher
Version:        %{version}
Release:        1%{?dist}
Summary:        Launcher for the public GTA VI PC port projects
License:        MIT
URL:            https://luckyhead11.github.io/ViceLauncher/
Requires:       python3
Requires:       python3-gobject
Requires:       gtk4
BuildArch:      x86_64

%description
Installs the ports you pick into a workspace on the game's drive, links the game instead of
copying it, and runs Windows builds through Proton. Removes with: sudo dnf remove vicelauncher

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}/opt/vicelauncher %{buildroot}/usr/bin \
         %{buildroot}/usr/share/applications %{buildroot}/usr/share/icons/hicolor/256x256/apps
cp -a %{_sourcedir}/payload/. %{buildroot}/opt/vicelauncher/
ln -sf /opt/vicelauncher/vicelauncher %{buildroot}/usr/bin/vicelauncher
install -Dm644 %{_sourcedir}/$APP_ID.desktop %{buildroot}/usr/share/applications/$APP_ID.desktop
install -Dm644 %{_sourcedir}/icon.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/$APP_ID.png

%files
/opt/vicelauncher
/usr/bin/vicelauncher
/usr/share/applications/$APP_ID.desktop
/usr/share/icons/hicolor/256x256/apps/$APP_ID.png

%changelog
EOF
    if rpmbuild -bb --define "_topdir $RPM_TOP" --define "version $VERSION" \
            --define "_build_id_links none" "$RPM_TOP/SPECS/vicelauncher.spec" >/dev/null 2>&1; then
        BUILT_RPM="$(find "$RPM_TOP/RPMS" -name '*.rpm' -type f | head -n 1)"
        if [[ -n "$BUILT_RPM" ]]; then
            cp -f "$BUILT_RPM" "$RPM_OUT"
            echo "Built RPM:      $RPM_OUT"
        fi
    else
        echo "rpmbuild failed; skipping the .rpm" >&2
    fi
else
    echo "rpmbuild not found; skipping the .rpm" >&2
fi

# 5. Portable zip of the tarball tree, for people who prefer one.
ZIP_OUT="$OUT_DIR/${PKG_NAME}.zip"
if command -v zip >/dev/null 2>&1; then
    ( cd "$STAGE" && zip -qr "$ZIP_OUT" "$PKG_NAME" )
    echo "Built zip:      $ZIP_OUT"
else
    echo "zip not found; skipping the .zip" >&2
fi

# 6. Checksums
SUMS="$OUT_DIR/${PKG_NAME}-SHA256SUMS.txt"
(
    cd "$OUT_DIR"
    files=()
    for candidate in "${PKG_NAME}.tar.gz" "${PKG_NAME}.AppImage" "${PKG_NAME}.deb" \
                     "${PKG_NAME}.rpm" "${PKG_NAME}.zip"; do
        [[ -f "$candidate" ]] && files+=("$candidate")
    done
    sha256sum "${files[@]}" > "$SUMS"
)
echo "Wrote checksums: $SUMS"
cat "$SUMS"

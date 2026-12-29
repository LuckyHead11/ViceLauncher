#!/usr/bin/env bash
# Puts ViceLauncher.app together and packs it as dist/ViceLauncher-<version>-macos-arm64.zip.
# Runs on a Mac with Apple silicon.
#
# Build the launcher first:
#   (cd rust && MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --release --locked -p vicelauncher)
#
# Usage:
#   ./scripts/build-macos.sh [--version 3.1.0] [--out dist]
#
# The app is signed without an Apple developer account, so macOS asks once before it opens it.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$HERE/dist"
VERSION=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version) VERSION="${2#v}"; shift 2 ;;
        --out) OUT_DIR="$2"; shift 2 ;;
        -h|--help) sed -n '2,11p' "$0"; exit 0 ;;
        *) echo "Unknown option: $1" >&2; exit 2 ;;
    esac
done

if [[ -z "$VERSION" ]]; then
    VERSION="$(sed -n 's:^version = "\(.*\)"$:\1:p' "$HERE/rust/Cargo.toml" | head -n 1)"
fi

BINARY="$HERE/rust/target/release/vicelauncher"
if [[ ! -x "$BINARY" ]]; then
    echo "Build the launcher first, see the top of this script." >&2
    exit 1
fi

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

APP="$STAGE/ViceLauncher.app"
RES="$APP/Contents/Resources"
mkdir -p "$APP/Contents/MacOS" "$RES"
cp "$BINARY" "$APP/Contents/MacOS/vicelauncher"
chmod 755 "$APP/Contents/MacOS/vicelauncher"
cp -R "$HERE/Recipes" "$HERE/Data" "$RES/"
cp "$HERE/runners-macos.json" "$HERE/runners.json" "$HERE/game-builds.json" "$HERE/src/logo.png" \
    "$HERE/src/logo-christmas.png" "$HERE/LICENSE" "$RES/"

ICONS="$STAGE/AppIcon.iconset"
mkdir -p "$ICONS"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$HERE/src/logo.png" --out "$ICONS/icon_${size}x${size}.png" >/dev/null
    sips -z "$((size * 2))" "$((size * 2))" "$HERE/src/logo.png" \
        --out "$ICONS/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns --output "$RES/AppIcon.icns" "$ICONS"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>ViceLauncher</string>
  <key>CFBundleDisplayName</key><string>ViceLauncher</string>
  <key>CFBundleIdentifier</key><string>io.github.luckyhead11.ViceLauncher</string>
  <key>CFBundleExecutable</key><string>vicelauncher</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>15.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# Finder's leftovers would break the signature.
xattr -cr "$APP"
codesign --force --sign - --identifier io.github.luckyhead11.ViceLauncher "$APP"
codesign --verify --strict "$APP"

NAME="ViceLauncher-$VERSION-macos-arm64"
rm -f "$OUT_DIR/$NAME.zip"
ditto -c -k --norsrc --noextattr --noqtn --keepParent "$APP" "$OUT_DIR/$NAME.zip"
(cd "$OUT_DIR" && shasum -a 256 "$NAME.zip" > "$NAME-SHA256SUMS.txt")
echo "$OUT_DIR/$NAME.zip"

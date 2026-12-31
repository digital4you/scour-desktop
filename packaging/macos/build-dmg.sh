#!/usr/bin/env bash
# Package Scour.app and a compressed .dmg on macOS (Apple Silicon / Intel).
# Expects:
#   target/release/scour-desktop
#   target/scour/scour
set -euo pipefail

VERSION="${1:-0.9.1}"
ARCH="${2:-$(uname -m)}"
APP_DIR="dist/Scour.app"
DMG_PATH="dist/scour-desktop-${VERSION}-macos-${ARCH}.dmg"

rm -rf "$APP_DIR" dist/dmg-stage "$DMG_PATH"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" dist/dmg-stage

install -m 755 target/release/scour-desktop "$APP_DIR/Contents/MacOS/scour-desktop"
install -m 755 target/scour/scour           "$APP_DIR/Contents/MacOS/scour"
sed "s/__VERSION__/${VERSION}/g" packaging/macos/Info.plist > "$APP_DIR/Contents/Info.plist"
install -m 644 assets/macos/ch.digital4you.scour-agent.plist "$APP_DIR/Contents/Resources/ch.digital4you.scour-agent.plist"
cp -R extensions/browser-companion "$APP_DIR/Contents/Resources/browser-companion"

# Generate AppIcon.icns from PNG icons if iconutil + sips are available (macOS)
if command -v iconutil >/dev/null 2>&1 && command -v sips >/dev/null 2>&1; then
  ICONSET="dist/AppIcon.iconset"
  rm -rf "$ICONSET"
  mkdir -p "$ICONSET"
  sips -z 16 16   assets/icons/scour-desktop-48.png  --out "$ICONSET/icon_16x16.png" >/dev/null
  sips -z 32 32   assets/icons/scour-desktop-48.png  --out "$ICONSET/icon_16x16@2x.png" >/dev/null
  sips -z 32 32   assets/icons/scour-desktop-48.png  --out "$ICONSET/icon_32x32.png" >/dev/null
  sips -z 64 64   assets/icons/scour-desktop-64.png  --out "$ICONSET/icon_32x32@2x.png" >/dev/null
  sips -z 128 128 assets/icons/scour-desktop-128.png --out "$ICONSET/icon_128x128.png" >/dev/null
  sips -z 256 256 assets/icons/scour-desktop-256.png --out "$ICONSET/icon_128x128@2x.png" >/dev/null
  sips -z 256 256 assets/icons/scour-desktop-256.png --out "$ICONSET/icon_256x256.png" >/dev/null
  sips -z 512 512 assets/icons/scour-desktop-512.png --out "$ICONSET/icon_256x256@2x.png" >/dev/null
  sips -z 512 512 assets/icons/scour-desktop-512.png --out "$ICONSET/icon_512x512.png" >/dev/null
  iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/AppIcon.icns"
  rm -rf "$ICONSET"
fi

# Ad-hoc sign so Apple Silicon Gatekeeper allows local launch cleanly
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP_DIR" || true
fi

cp -R "$APP_DIR" dist/dmg-stage/Scour.app
ln -s /Applications dist/dmg-stage/Applications
hdiutil create -volname "Scour ${VERSION}" -srcfolder dist/dmg-stage -ov -format UDZO "$DMG_PATH"
rm -rf dist/dmg-stage
echo "Built macOS DMG -> $DMG_PATH"

#!/usr/bin/env bash
# Register Scour's Zero-Cloud Native Messaging host (`scour native-host`) for
# Firefox, Chrome, Chromium, and Brave on Linux and macOS.
# Usage: ./install-native-host.sh [CHROME_EXTENSION_ID]
set -euo pipefail

CHROME_EXT_ID="${1:-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}"
SCOUR_BIN="$(command -v scour || echo /usr/libexec/scour-desktop/scour)"
if [ ! -x "$SCOUR_BIN" ] && [ -x "/Applications/Scour.app/Contents/MacOS/scour" ]; then
  SCOUR_BIN="/Applications/Scour.app/Contents/MacOS/scour"
fi

WRAPPER_DIR="${HOME}/.local/bin"
mkdir -p "$WRAPPER_DIR"
WRAPPER="${WRAPPER_DIR}/scour-native-host"
cat > "$WRAPPER" <<EOF
#!/bin/sh
exec "${SCOUR_BIN}" native-host "\$@"
EOF
chmod 755 "$WRAPPER"

install_firefox() {
  local dir="$1"
  mkdir -p "$dir"
  cat > "${dir}/ch.digital4you.scour.json" <<EOF
{
  "name": "ch.digital4you.scour",
  "description": "Scour local zero-cloud security engine Native Messaging bridge",
  "path": "${WRAPPER}",
  "type": "stdio",
  "allowed_extensions": [
    "scour-companion@digital4you.ch"
  ]
}
EOF
  echo "  [OK] Firefox manifest -> ${dir}/ch.digital4you.scour.json"
}

install_chromium() {
  local dir="$1"
  mkdir -p "$dir"
  cat > "${dir}/ch.digital4you.scour.json" <<EOF
{
  "name": "ch.digital4you.scour",
  "description": "Scour local zero-cloud security engine Native Messaging bridge",
  "path": "${WRAPPER}",
  "type": "stdio",
  "allowed_origins": [
    "chrome-extension://${CHROME_EXT_ID}/"
  ]
}
EOF
  echo "  [OK] Chromium manifest -> ${dir}/ch.digital4you.scour.json"
}

echo "Installing Scour Native Messaging host wrapper -> ${WRAPPER} (engine: ${SCOUR_BIN})"
case "$(uname -s)" in
  Darwin)
    install_firefox  "${HOME}/Library/Application Support/Mozilla/NativeMessagingHosts"
    install_chromium "${HOME}/Library/Application Support/Google/Chrome/NativeMessagingHosts"
    install_chromium "${HOME}/Library/Application Support/Chromium/NativeMessagingHosts"
    install_chromium "${HOME}/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts"
    ;;
  Linux)
    install_firefox  "${HOME}/.mozilla/native-messaging-hosts"
    install_chromium "${HOME}/.config/google-chrome/NativeMessagingHosts"
    install_chromium "${HOME}/.config/chromium/NativeMessagingHosts"
    install_chromium "${HOME}/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts"
    ;;
  *)
    echo "Unsupported OS: $(uname -s)" >&2
    exit 1
    ;;
esac
echo "Done! Load extensions/browser-companion/ in Firefox (about:debugging) or Chrome (chrome://extensions)."

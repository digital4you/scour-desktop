#!/usr/bin/env bash
# Install Scour file-manager context menu actions for KDE Dolphin, GNOME Files (Nautilus),
# Cinnamon Nemo, and print a ready-to-paste Thunar Custom Actions XML snippet.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"

echo "Installing Scour file-manager integrations..."

# 1. KDE Dolphin ServiceMenu (Plasma 6 / KIO)
KIO_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/kio/servicemenus"
mkdir -p "$KIO_DIR"
install -m 644 "$SCRIPT_DIR/scour-dolphin.desktop" "$KIO_DIR/scour-dolphin.desktop"
echo "  [OK] KDE Dolphin ServiceMenu -> $KIO_DIR/scour-dolphin.desktop"

# 2. GNOME Files (Nautilus) scripts
NAUTILUS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/nautilus/scripts/Scour"
mkdir -p "$NAUTILUS_DIR"
install -m 755 "$SCRIPT_DIR/nautilus-scour-scan.sh"     "$NAUTILUS_DIR/Scan with Scour"
install -m 755 "$SCRIPT_DIR/nautilus-scour-sanitize.sh" "$NAUTILUS_DIR/Sanitize Copy (CDR)"
install -m 755 "$SCRIPT_DIR/nautilus-scour-detonate.sh" "$NAUTILUS_DIR/Detonate in Micro-Sandbox"
echo "  [OK] GNOME Files (Nautilus) scripts -> $NAUTILUS_DIR/"

# 3. Cinnamon Nemo scripts (if Nemo config dir exists)
if [ -d "${XDG_DATA_HOME:-$HOME/.local/share}/nemo" ]; then
  NEMO_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/nemo/scripts/Scour"
  mkdir -p "$NEMO_DIR"
  install -m 755 "$SCRIPT_DIR/nautilus-scour-scan.sh"     "$NEMO_DIR/Scan with Scour"
  install -m 755 "$SCRIPT_DIR/nautilus-scour-sanitize.sh" "$NEMO_DIR/Sanitize Copy (CDR)"
  install -m 755 "$SCRIPT_DIR/nautilus-scour-detonate.sh" "$NEMO_DIR/Detonate in Micro-Sandbox"
  echo "  [OK] Cinnamon Nemo scripts -> $NEMO_DIR/"
fi

cat <<'EOF'

For XFCE Thunar (Edit -> Configure custom actions, or ~/.config/Thunar/uca.xml):
  <action>
    <name>Scan with Scour</name>
    <command>scour scan %f</command>
    <patterns>*</patterns>
    <directories/><other-files/><text-files/><image-files/><audio-files/><video-files/>
  </action>
  <action>
    <name>Sanitize Copy with Scour CDR</name>
    <command>scour sanitize %f -o "%d/%n.clean"</command>
    <patterns>*</patterns>
    <other-files/><text-files/><image-files/>
  </action>
EOF

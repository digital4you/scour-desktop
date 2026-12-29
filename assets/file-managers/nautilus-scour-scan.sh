#!/usr/bin/env bash
# GNOME Files (Nautilus) / Nemo script: Scan selected files or folders with Scour
set -euo pipefail
SCOUR="$(command -v scour || echo /usr/libexec/scour-desktop/scour)"
DB="${XDG_DATA_HOME:-$HOME/.local/share}/scour/sigs.scdb"
for target in "$@"; do
  if [ -f "$DB" ]; then
    if out="$("$SCOUR" scan --db "$DB" "$target" 2>&1)"; then
      notify-send -i scour-desktop "Scour — Clean" "$(basename "$target") scanned clean" || true
    else
      notify-send -u critical -i scour-desktop "Scour — Threat Detected" "$(basename "$target"): $(echo "$out" | head -c 220)" || true
    fi
  else
    if out="$("$SCOUR" ci-check "$target" 2>&1)"; then
      notify-send -i scour-desktop "Scour — Clean" "$(basename "$target") scanned clean" || true
    else
      notify-send -u critical -i scour-desktop "Scour — Threat Detected" "$(basename "$target"): $(echo "$out" | head -c 220)" || true
    fi
  fi
done

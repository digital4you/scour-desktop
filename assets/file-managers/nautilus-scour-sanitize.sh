#!/usr/bin/env bash
# GNOME Files (Nautilus) / Nemo script: CDR-sanitize selected files into *_clean.<ext>
set -euo pipefail
SCOUR="$(command -v scour || echo /usr/libexec/scour-desktop/scour)"
for target in "$@"; do
  [ -f "$target" ] || continue
  dir="$(dirname "$target")"
  base="$(basename "$target")"
  ext="${base##*.}"
  stem="${base%.*}"
  dest="${dir}/${stem}_clean.${ext}"
  if "$SCOUR" sanitize "$target" -o "$dest" >/dev/null 2>&1; then
    notify-send -i scour-desktop "Scour CDR" "Disarmed copy saved: $(basename "$dest")" || true
  else
    notify-send -u critical -i scour-desktop "Scour CDR" "Could not sanitize $base" || true
  fi
done

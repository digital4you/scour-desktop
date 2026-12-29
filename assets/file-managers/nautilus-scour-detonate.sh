#!/usr/bin/env bash
# GNOME Files (Nautilus) / Nemo script: Detonate selected binary/script inside Scour Time Chamber
set -euo pipefail
SCOUR="$(command -v scour || echo /usr/libexec/scour-desktop/scour)"
for target in "$@"; do
  [ -f "$target" ] || continue
  out="$("$SCOUR" detonate "$target" --json 2>&1 || true)"
  notify-send -i scour-desktop "Scour Time Chamber" "$(basename "$target"): $(echo "$out" | head -c 240)" || true
done

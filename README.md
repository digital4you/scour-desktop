# scour-desktop

[![CI](https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml)
[![Release](https://github.com/digital4you/scour-desktop/actions/workflows/release.yml/badge.svg)](https://github.com/digital4you/scour-desktop/actions/workflows/release.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

GPU-accelerated desktop security console for [`scour`](https://github.com/digital4you/scour), built with Zed's [GPUI](https://gpui.rs).

![scour-desktop Overview](assets/screenshot.png)

## Architecture

`scour-desktop` is intentionally a **thin, unprivileged UI** split into its own repository so `scour` stays a lean, zero-C-dep scanning engine for servers and `FROM scratch` containers:

```text
scour-desktop (GPUI) ──HTTP/SSE localhost──▶ scour agent (watcher + quarantine) ──POST /scan──▶ scour serve (Landlock sandbox)
```

## Features

- **Real-time posture & live SSE stream**: instant threat alerts, scan progress, and signature reload notifications with zero idle polling overhead.
- **On-demand & drag-and-drop scanning**: drop files or folders anywhere onto the window or use the native file/folder picker.
- **Quarantine vault**: inspect, restore, or permanently delete XOR-masked (`SCQR`) isolated files.
- **Live watch folders & feed controls**: add/remove watched directories and toggle threat-intelligence feeds on the fly.
- **Native desktop integration**: supports Wayland (with full client-side titlebar, resize edges, and GNOME button layout), X11, and Windows.

## Installation

Download the latest package from [GitHub Releases](https://github.com/digital4you/scour-desktop/releases):

- **Ubuntu / Debian (`.deb`, recommended)**:
  ```sh
  sudo apt install ./scour-desktop_*_amd64.deb
  ```
  Installs `/usr/bin/scour-desktop`, the application launcher, and the scalable dock icon automatically.
- **Other Linux distros (`.AppImage`)**:
  ```sh
  chmod +x scour-desktop-*-x86_64.AppImage
  ./scour-desktop-*-x86_64.AppImage
  ```
- **Windows (`.zip`)**: extract `scour-desktop.exe` and run it alongside `scour agent`.

## Quick Start

1. Download signature feeds and start `scour agent` (which automatically spawns a sandboxed `scour serve` worker):
   ```sh
   scour update --feeds clamav,eset,yara-forge --feeds-dir ./feeds -o ./sigs.scdb
   scour agent --db ./sigs.scdb --watch ~/Downloads --listen 127.0.0.1:8081
   ```
2. Launch `scour-desktop` (from your app launcher or terminal):
   ```sh
   scour-desktop
   # Optional: SCOUR_AGENT_URL=http://127.0.0.1:8081 SCOUR_AGENT_API_KEY=...
   ```

### Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `1` – `4` | Switch between Overview, Quarantine, Activity, and Protection |
| `r` | Refresh agent state |
| `Esc` | Dismiss banner or cancel pending delete |
| `Ctrl+W` / `Ctrl+Q` | Close window |

## Building from Source

On Ubuntu / Debian, install the Wayland/X11 & Vulkan development headers:

```sh
sudo apt-get install -y \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev \
  libvulkan-dev pkg-config libfontconfig1-dev
cargo build --release
```

On Windows:

```powershell
cargo build --release --no-default-features
```

## Releases

Pushing a version tag (e.g. `git tag v0.1.0 && git push origin v0.1.0`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds and publishes `.deb`, `.AppImage`, `.tar.gz`, Windows `.zip`, and `SHA256SUMS.txt` to GitHub Releases.

## License

Apache-2.0

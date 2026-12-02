# scour-desktop

[![CI](https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml/badge.svg)](https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml)
[![Release](https://github.com/digital4you/scour-desktop/actions/workflows/release.yml/badge.svg)](https://github.com/digital4you/scour-desktop/actions/workflows/release.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

GPU-accelerated desktop security console for [`scour`](https://github.com/digital4you/scour), built with Zed's [GPUI](https://gpui.rs).

![scour-desktop Overview](assets/screenshot.png)

## Architecture

`scour-desktop` is intentionally a **thin, unprivileged UI** split into its own repository so `scour` stays a lean, zero-C-dep scanning engine for servers and `FROM scratch` containers:

```text
scour-desktop (GPUI) ──HTTP/SSE (UDS on Linux / loopback)──▶ scour agent (watcher + quarantine) ──POST /scan──▶ scour serve (Landlock sandbox)
```

On Linux, `scour-desktop` and `scour agent` communicate by default over a private per-user Unix domain socket (`$XDG_RUNTIME_DIR/scour/agent.sock`, mode `0600`) for kernel-enforced local access control with zero open TCP ports. Loopback HTTP (`http://127.0.0.1:8081`) remains supported for Windows, remote agents, and explicit `SCOUR_AGENT_URL`.

## Features

- **Real-time posture & live SSE stream**: instant threat alerts, scan progress, and signature reload notifications with zero idle polling overhead.
- **On-demand & drag-and-drop scanning**: drop files or folders anywhere onto the window or use the native file/folder picker.
- **Quarantine vault**: inspect, restore, or permanently delete XOR-masked (`SCQR`) isolated files.
- **Live watch folders & feed controls**: add/remove watched directories and toggle threat-intelligence feeds on the fly.
- **Native desktop integration**: supports Wayland (with full client-side titlebar, resize edges, and GNOME button layout), X11, and Windows.

## Installation

Download the latest package from [GitHub Releases](https://github.com/digital4you/scour-desktop/releases):

- **Ubuntu / Debian (`.deb`, recommended — complete all-in-one package)**:
  ```sh
  sudo apt install ./scour-desktop_*_amd64.deb
  ```
  Installs `/usr/bin/scour-desktop`, the bundled scanning engine at `/usr/libexec/scour-desktop/scour` (no conflict with standalone `scour` CLI installs), the `systemd --user` background service (`scour-agent.service`), the application launcher, and the scalable dock icon. On first launch, `scour agent` automatically downloads initial signature feeds into `~/.local/share/scour/`.
- **Other Linux distros (`.AppImage`, complete bundle)**:
  ```sh
  chmod +x scour-desktop-*-x86_64.AppImage
  ./scour-desktop-*-x86_64.AppImage
  ```
  Bundles `scour` alongside `scour-desktop` and automatically attaches to a running agent or starts a local background agent on first launch.
- **Windows (`.zip`, complete bundle)**: extract `scour-desktop.exe` and `scour.exe` together and run `scour-desktop.exe`.

## Quick Start

After installing the `.deb` (or running the `.AppImage` / Windows `.zip`), just launch **Scour** from your app launcher or terminal:

```sh
scour-desktop
```

- If a `scour agent` is **already running** (on `$XDG_RUNTIME_DIR/scour/agent.sock` or `127.0.0.1:8081`), `scour-desktop` attaches to it automatically without spawning a duplicate.
- If no agent is running, `scour-desktop` starts the `scour-agent` user service (or the bundled `scour` binary), initializes `~/.local/share/scour/sigs.scdb`, and downloads initial signature feeds in the background.
- To connect to a custom or remote agent (disables local auto-start):
  ```sh
  SCOUR_AGENT_URL=http://127.0.0.1:8081 SCOUR_AGENT_API_KEY=... scour-desktop
  # Or disable auto-start explicitly: SCOUR_NO_AUTOSTART=1 scour-desktop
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

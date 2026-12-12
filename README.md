<p align="center">
  <img src="assets/scour-desktop.svg" width="96" height="96" alt="scour-desktop logo" />
</p>

<h1 align="center">scour-desktop</h1>

<p align="center">
  GPU-accelerated desktop security console for <a href="https://github.com/digital4you/scour"><code>scour</code></a>, built with Zed's <a href="https://gpui.rs">GPUI</a>.
</p>

<p align="center">
  <a href="https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml"><img src="https://github.com/digital4you/scour-desktop/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/digital4you/scour-desktop/actions/workflows/release.yml"><img src="https://github.com/digital4you/scour-desktop/actions/workflows/release.yml/badge.svg" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License" /></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshot-light.png" />
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshot.png" />
    <img src="assets/screenshot.png" alt="scour-desktop Overview" width="920" />
  </picture>
</p>

<details>
<summary>More screenshots (Dark, Light &amp; Protection / Appearance settings)</summary>

| Elevated Slate (Default Dark) | Daylight Light |
| :---: | :---: |
| ![Overview Dark](assets/screenshot.png) | ![Overview Light](assets/screenshot-light.png) |

**Protection, Appearance & Verified Threat-Intelligence Feeds:**

![Protection & Settings](assets/screenshot-protection.png)

</details>

## Architecture

`scour-desktop` is intentionally a **thin, unprivileged UI** split into its own repository so `scour` stays a lean, zero-C-dep scanning engine for servers and `FROM scratch` containers:

```text
scour-desktop (GPUI) ──HTTP/SSE (UDS on Linux / loopback)──▶ scour agent (watcher + quarantine) ──POST /scan──▶ scour serve (Landlock sandbox)
```

On Linux, `scour-desktop` and `scour agent` communicate by default over a private per-user Unix domain socket (`$XDG_RUNTIME_DIR/scour/agent.sock`, mode `0600`) for kernel-enforced local access control with zero open TCP ports. Loopback HTTP (`http://127.0.0.1:8081`) remains supported for Windows, remote agents, and explicit `SCOUR_AGENT_URL`.

## Features

- **Real-time posture & live SSE stream**: instant threat alerts, desktop quarantine notifications (with one-click jump to Quarantine even when the console is closed), scan progress, and signature reload updates with zero idle polling overhead.
- **Quad-Family Zero-Day AI (`Scour-ML v3` + Embedded `MalConv-Nano` Byte-CNN)**: 100% pure-Rust static ML combining `LightGBM`, branchless `CatBoost` oblivious trees, Int8 Residual Tabular MLP, native `PdfStruct` / `ApkStruct` co-specialists, embedded `Scour-Script v3`, embedded `71.3 KiB` **`MalConv-Nano` Int8 Byte-CNN** (`0/1,464` FP on Ubuntu ELFs), and a zero-OS-execution x86\_64 micro-emulator for packed/crypter OOD binaries.
- **7-Layer Autonomous Linux Immune System (`Immune & EDR` tab)**:
  - **Behavioral EDR & RAM scanning**: live `/proc` lineage auditing, memory scanning for unpacked payloads, and safe process `Freeze` / `Resume` / `Kill`.
  - **Ransomware Canaries & Time Machine**: decoy honey-files + atomic shadow-copy rollback on ransomware bursts.
  - **Micro-Sandbox Detonation**: ephemeral networkless `bubblewrap` + `strace` glass-box analysis with drop re-scanning.
  - **Proactive CVE Posture & Auto-YARA Vaccines**: OSV.dev package audits, Landlock virtual-patch drop-ins, and zero-FP YARA vaccine synthesis.
  - **Offline SOC Threat Dossiers**: instant MITRE ATT&CK incident briefings, plus an **Optional On-Device AI Threat Analyst** (opt-in 1-click download for `LFM2.5-1.2B` EN/DE or `Qwen2.5-Coder-1.5B` Apache-2.0 — strictly grounded on deterministic verdicts).
- **Proactive Landlock Vault Shield**: 1-click per-app kernel Landlock isolation (Chrome, Firefox, LibreOffice, PDF viewers, etc.) that lets apps run normally while physically blocking kernel reads/writes to 26 Credential Vault (`~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.kube`, keyrings) and Persistence (`~/.config/autostart`, `~/.config/systemd`, `~/.local/bin`, `~/.bashrc`) targets.
- **Live Process ↔ Network Attack Graph & Outbound Guard**: unprivileged Process ↔ Socket ↔ Destination correlation enabled by default in `Monitor` mode (works on `.deb`, `.AppImage`, and Flatpak) with live eBPF/BTF/BPF-LSM sensor readiness, per-app `Allow` / `Block` controls, and a 1-click `Enforce` toggle.
- **On-demand & drag-and-drop scanning + Quarantine vault**: drop files/folders anywhere, inspect or restore XOR-masked (`SCQR`) isolated files, and verify upstream SHA-256 / git-SHA / CVD feed integrity.
- **Expanded watch folders & three themes**: watches `~/Downloads`, `~/Desktop`, `~/.config/autostart`, `~/.config/systemd/user`, `~/.local/bin`, and `/tmp` (`O_NOFOLLOW` + UID filtering); **Elevated Slate** (default dark), **Native Graphite**, and **Daylight Light** with Wayland CSD, X11, and Windows support.

## Installation

### Ubuntu / Debian via Signed APT Repository (Recommended — Automatic Updates)

```sh
curl -fsSL https://digital4you.github.io/scour-desktop/scour-archive-keyring.gpg \
  | sudo tee /usr/share/keyrings/scour-archive-keyring.gpg >/dev/null

cat <<'EOF' | sudo tee /etc/apt/sources.list.d/scour.sources >/dev/null
Types: deb
URIs: https://digital4you.github.io/scour-desktop
Suites: stable
Components: main
Architectures: amd64
Signed-By: /usr/share/keyrings/scour-archive-keyring.gpg
EOF

sudo apt update && sudo apt install scour-desktop
```

Or download packages directly from [GitHub Releases](https://github.com/digital4you/scour-desktop/releases):

- **Ubuntu / Debian (`.deb` — complete all-in-one package)**:
  ```sh
  sudo apt install ./scour-desktop_*_amd64.deb
  ```
  Installs `/usr/bin/scour-desktop`, the bundled scanning engine at `/usr/libexec/scour-desktop/scour` (no conflict with standalone `scour` CLI installs), the hardened `systemd --user` background service (`scour-agent.service`), the application launcher, scalable SVG + hicolor PNG icons, and recommends `clamav-freshclam`. On first launch, `scour agent` automatically downloads and verifies initial signature feeds into `~/.local/share/scour/`.
- **Flatpak (`.flatpak` bundle — `ch.digital4you.Scour`, includes built-in `freshclam`)**:
  ```sh
  flatpak install --user ./scour-desktop-*-x86_64.flatpak
  flatpak run ch.digital4you.Scour
  ```
  Bundles `scour`, `scour-desktop`, and `freshclam` inside the sandbox (also reuses host `/var/lib/clamav` read-only if present) and requests background autostart via the XDG Background Portal. See [packaging/flatpak/README.md](packaging/flatpak/README.md) for Flathub source builds.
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
- To connect to a custom or remote agent (disables local auto-start) or override the theme:
  ```sh
  SCOUR_AGENT_URL=http://127.0.0.1:8081 SCOUR_AGENT_API_KEY=... scour-desktop
  # Disable auto-start: SCOUR_NO_AUTOSTART=1 scour-desktop
  # Override theme:     SCOUR_DESKTOP_THEME=slate|graphite|light|system scour-desktop
  ```

### Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `1` – `5` | Switch between Overview, Quarantine, Activity, Protection, and Immune & EDR |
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

Pushing a version tag (e.g. `git tag v0.8.0 && git push origin v0.8.0`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds and publishes `.deb`, `.AppImage`, `.flatpak` (with built-in `freshclam`), `.tar.gz`, Windows `.zip`, `SHA256SUMS.txt` to GitHub Releases, and updates the signed GitHub Pages APT repository.

## License

Apache-2.0

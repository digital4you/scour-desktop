<p align="center">
  <img src="assets/scour-desktop.svg" width="96" height="96" alt="scour-desktop logo" />
</p>

<h1 align="center">scour-desktop</h1>

<p align="center">
  <strong>Open-source Linux &amp; macOS antivirus &amp; ClamAV / ClamTk alternative</strong> — GPU-accelerated desktop security console for <a href="https://github.com/digital4you/scour"><code>scour</code></a> (~6 MiB idle engine RAM, zero cloud telemetry), built with Zed's <a href="https://gpui.rs">GPUI</a>.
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

- **Real-time posture, Pause/Resume & live SSE stream**: instant threat alerts, desktop quarantine notifications (Linux D-Bus + macOS Notification Center), Quick/Home/custom cancellable scans, USB removable-media auto-scan, system tray integration, and zero-polling signature reloads.
- **Security Tools Tab (All 100% Offline)**:
  - **CDR File Sanitizer**: one-click disarm & reconstruction of untrusted PNG/JPEG/PDF/DOCX/XLSX/PPTX/ODT/ODS/ODP/SVG/recursive ZIP files.
  - **Offline URL & SafeLinks Inspector**: unwraps Outlook SafeLinks/Proofpoint/Google redirects locally and checks `.scurl` blocklists + phishing heuristics (zero cloud lookups).
  - **AI Prompt-Injection & Stego Firewall**: inspects text/files for hidden Unicode Tag ASCII smuggling, BiDi Trojan Source overrides, and jailbreak payloads.
  - **Persistence Baseline & Lockfile CVE Scanner**: tracks cron/systemd/autostart/LaunchAgent/SSH drift and audits `Cargo.lock`, `package-lock.json`, `requirements.txt`, and `go.sum` against OSV.dev.
  - **Incident Report Export**: one-click Markdown & JSON posture/incident dossiers.
- **Forensic Quarantine Inspector**: inspect quarantined `SCQR` artifacts (SHA-256, BLAKE3, TLSH/ssdeep, Byte-CNN score, Prompt Shield report) with **Disarm & Restore (CDR)**, **Restore & Trust** (BLAKE3 allowlist), **Restore**, and **Delete**.
- **Quad-Family Zero-Day AI (`Scour-ML v3` + Embedded `MalConv-Nano` Byte-CNN)**: 100% pure-Rust static ML with AVX2, SSE4.1, and Apple Silicon **ARM64 NEON** SIMD, plus zero-OS-execution x86\_64 micro-emulation.
- **Autonomous Endpoint Immune System (`Immune & EDR` tab)**: behavioral EDR & RAM scanning (Linux `/proc` + macOS `ps`), ransomware canaries & Time Machine rollback, micro-sandbox detonation (`bwrap` / macOS `sandbox-exec`), OSV CVE posture + 1-click systemd hardening drop-ins, auto-YARA vaccines, and warm loopback `llama-server` support for opt-in local AI analyst briefings (`LFM2.5-1.2B` / `Qwen2.5-Coder-1.5B`).
- **Proactive Kernel Vault Shield (Linux Landlock & macOS Seatbelt)**: discovers installed apps across system, Snap, Flatpak, and macOS `/Applications` with custom vault deny folders and `dev-agent` isolation.
- **Live Process ↔ Network Attack Graph & Active Outbound Guard**: correlates live sockets against local `.scurl` C2 IPs with persistent per-app `Allow`/`Block` policies and active `Enforce` (`SIGSTOP`) mode.
- **OS & Browser Integrations**: KDE Dolphin ServiceMenu, GNOME Files (Nautilus) / Nemo scripts, Thunar actions ([`assets/file-managers/`](assets/file-managers/)), a Zero-Cloud Firefox/Chrome WebExtension ([`extensions/browser-companion/`](extensions/browser-companion/)), and Multi-Host remote agent switcher.
- **Exclusions, Audit Sinks & Themes**: persistent exclusion globs, trusted BLAKE3 hashes, JSONL/Syslog CEF/Webhook audit sinks, and three WCAG-AA themes (**Elevated Slate**, **Native Graphite**, **Daylight Light**) on Linux Wayland/X11, macOS Metal, and Windows.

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
- **macOS Apple Silicon (`.dmg` — `Scour.app` complete bundle)**:
  Open `scour-desktop-*-macos-arm64.dmg`, drag **Scour.app** into `/Applications`, and launch. Bundles native Metal GPUI UI + ARM64 NEON `scour` engine + LaunchAgent plist (`assets/macos/ch.digital4you.scour-agent.plist`).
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
| `1` – `6` | Switch between Overview, Quarantine, Activity, Protection, Immune & EDR, and Security Tools |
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

Pushing a version tag (e.g. `git tag v0.9.1 && git push origin v0.9.1`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds and publishes Linux `.deb`, `.AppImage`, `.flatpak` (with built-in `freshclam`), `.tar.gz`, macOS Apple Silicon `.dmg`, Windows `.zip`, `SHA256SUMS.txt` to GitHub Releases, and updates the signed GitHub Pages APT repository.

## License

Apache-2.0

# Flatpak Packaging (`ch.digital4you.Scour`)

This directory contains two manifests:

- `ch.digital4you.Scour.yml` — used by [`.github/workflows/release.yml`](../../.github/workflows/release.yml) to build and publish a standalone `.flatpak` bundle (`scour-desktop-<version>-x86_64.flatpak`) on GitHub Releases, with `freshclam` bundled inside `/app/bin/freshclam` so ClamAV signatures work out of the box with zero host installation.
- `ch.digital4you.Scour.flathub.yml` — offline source-build manifest prepared for submission to [Flathub](https://github.com/flathub/flathub).

## Local `.flatpak` Build (from prebuilt release binaries)

```sh
flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y flathub \
  org.freedesktop.Platform//24.08 \
  org.freedesktop.Sdk//24.08 \
  org.freedesktop.Sdk.Extension.rust-stable//24.08

flatpak-builder --user --force-clean --repo=flatpak-repo build-flatpak \
  packaging/flatpak/ch.digital4you.Scour.yml
flatpak build-bundle flatpak-repo dist/scour-desktop-x86_64.flatpak ch.digital4you.Scour
```

## Submitting to Flathub

Flathub builds offline from source, so generate Cargo source manifests from `Cargo.lock`:

```sh
# Using https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo
python3 flatpak-cargo-generator.py /path/to/scour/Cargo.lock -o cargo-sources-scour.json
python3 flatpak-cargo-generator.py /path/to/scour-desktop/Cargo.lock -o cargo-sources-desktop.json
```

Place `ch.digital4you.Scour.flathub.yml` (renamed to `ch.digital4you.Scour.yml`), `cargo-sources-scour.json`, and `cargo-sources-desktop.json` into a PR against `flathub/flathub` (`new-pr` branch), pinning the exact git `commit:` hashes for both repositories.

Note: `scour-desktop` uses `--filesystem=home` (standard for antivirus/malware scanners), `--filesystem=/var/lib/clamav:ro` (reuses host ClamAV DBs if already present), `--filesystem=xdg-run/scour:create`, and `org.freedesktop.portal.Background` for login autostart and background monitoring.

# scour-desktop

GPU-accelerated desktop security console for [`scour`](https://github.com/digital4you/scour), built with Zed's [GPUI](https://gpui.rs).

## Architecture

`scour-desktop` is intentionally a **thin, unprivileged UI** split into its own repository so `scour` stays a lean, zero-C-dep scanning engine for servers and `FROM scratch` containers:

```text
scour-desktop (GPUI) ──HTTP/localhost──▶ scour agent (watcher + quarantine) ──POST /scan──▶ scour serve (Landlock sandbox)
```

## Quick Start

1. Download signature feeds and start `scour agent` (which automatically spawns a sandboxed `scour serve` worker):
   ```sh
   scour update --feeds clamav,eset,yara-forge --feeds-dir ./feeds -o ./sigs.scdb
   scour agent --db ./sigs.scdb --watch ~/Downloads --listen 127.0.0.1:8081
   ```
2. Launch the GPUI desktop console:
   ```sh
   cargo run --release
   # Optional: SCOUR_AGENT_URL=http://127.0.0.1:8081 SCOUR_AGENT_API_KEY=...
   ```

## License

Apache-2.0

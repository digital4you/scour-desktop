#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod icons;
mod theme;

use api::{
    ActiveScanProgress, AgentClient, AgentEvent, AgentSnapshot, DetonationReport, FEED_CATALOG,
    MemScanResponse, QuarantineEntry, SocDossier, VaccineArtifact, format_bytes, format_count,
    format_relative_time, format_uptime,
};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, Corners, CursorStyle, Decorations, ExternalPaths,
    FocusHandle, Focusable, FontWeight, HitboxBehavior, Hsla, IntoElement, KeyDownEvent,
    MAX_BUTTONS_PER_SIDE, MouseButton, ParentElement, PathPromptOptions, Pixels, Point, Render,
    ResizeEdge, SharedString, Size, Styled, Tiling, TitlebarOptions, Window, WindowBounds,
    WindowButton, WindowButtonLayout, WindowControlArea, WindowOptions, canvas, div, point,
    prelude::*, px, rgb, size, transparent_black,
};
use icons::icon;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};
use theme::{ColorMode, DarkVariant, DesktopPrefs, Theme};

const CSD_SHADOW: Pixels = px(10.0);
const CSD_ROUNDING: Pixels = px(10.0);
const CSD_BORDER: Pixels = px(1.0);
const TITLEBAR_HEIGHT: Pixels = px(34.0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Immune,
    Quarantine,
    Activity,
    Protection,
}

impl Tab {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "overview" => Some(Self::Overview),
            "immune" | "edr" | "defense" => Some(Self::Immune),
            "quarantine" => Some(Self::Quarantine),
            "activity" => Some(Self::Activity),
            "protection" | "feeds" => Some(Self::Protection),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivityFilter {
    All,
    Threats,
    Scans,
    Updates,
}

/// Zero-allocation async notification primitive so background threads wake the UI immediately
/// with zero idle polling timer overhead.
struct WakeSignal {
    notified: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl WakeSignal {
    fn new() -> Self {
        Self {
            notified: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn notify(&self) {
        self.notified.store(true, Ordering::Release);
        if let Some(w) = self.waker.lock().ok().and_then(|mut g| g.take()) {
            w.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if self.notified.swap(false, Ordering::AcqRel) {
                return Poll::Ready(());
            }
            if let Ok(mut g) = self.waker.lock() {
                *g = Some(cx.waker().clone());
            }
            if self.notified.swap(false, Ordering::AcqRel) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

struct SharedState {
    snapshot: Mutex<Arc<AgentSnapshot>>,
    banner: Mutex<Option<(bool, String)>>,
    detonation: Mutex<Option<DetonationReport>>,
    soc_dossier: Mutex<Option<(String, SocDossier)>>,
    vaccine: Mutex<Option<VaccineArtifact>>,
    memscan: Mutex<Option<MemScanResponse>>,
    last_progress_wake: Mutex<Option<Instant>>,
    notifications_enabled: AtomicBool,
    wake: WakeSignal,
}

impl SharedState {
    fn snapshot(&self) -> Arc<AgentSnapshot> {
        self.snapshot
            .lock()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(AgentSnapshot::default()))
    }

    fn banner(&self) -> Option<(bool, String)> {
        self.banner.lock().ok().and_then(|g| g.clone())
    }

    fn set_banner(&self, ok: bool, msg: String) {
        if let Ok(mut b) = self.banner.lock() {
            *b = Some((ok, msg));
        }
        self.wake.notify();
    }

    fn clear_banner(&self) {
        if let Ok(mut b) = self.banner.lock() {
            *b = None;
        }
    }

    fn set_detonation(&self, rep: DetonationReport) {
        if let Ok(mut g) = self.detonation.lock() {
            *g = Some(rep);
        }
        self.wake.notify();
    }

    fn set_soc_dossier(&self, label: String, d: SocDossier) {
        if let Ok(mut g) = self.soc_dossier.lock() {
            *g = Some((label, d));
        }
        self.wake.notify();
    }

    fn set_vaccine(&self, v: VaccineArtifact) {
        if let Ok(mut g) = self.vaccine.lock() {
            *g = Some(v);
        }
        self.wake.notify();
    }

    fn set_memscan(&self, m: MemScanResponse) {
        if let Ok(mut g) = self.memscan.lock() {
            *g = Some(m);
        }
        self.wake.notify();
    }

    fn update_scan_progress(&self, prog: ActiveScanProgress) {
        if let Ok(mut g) = self.snapshot.lock() {
            let mut next = (**g).clone();
            next.active_scan = Some(prog);
            *g = Arc::new(next);
        }
        // Coalesce high-frequency progress events to ~20fps so large scans stay silky smooth.
        let should_wake = self
            .last_progress_wake
            .lock()
            .map(|mut last| {
                let now = Instant::now();
                if last.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(50)) {
                    *last = Some(now);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(true);
        if should_wake {
            self.wake.notify();
        }
    }

    fn clear_active_scan(&self) {
        if let Ok(mut g) = self.snapshot.lock()
            && g.active_scan.is_some()
        {
            let mut next = (**g).clone();
            next.active_scan = None;
            *g = Arc::new(next);
        }
        if let Ok(mut last) = self.last_progress_wake.lock() {
            *last = None;
        }
    }

    fn mutate_optimistic(&self, f: impl FnOnce(&mut AgentSnapshot)) -> Arc<AgentSnapshot> {
        if let Ok(mut g) = self.snapshot.lock() {
            let mut next = (**g).clone();
            f(&mut next);
            let arc = Arc::new(next);
            *g = Arc::clone(&arc);
            return arc;
        }
        self.snapshot()
    }

    fn refresh(&self, client: &AgentClient) {
        let prev = self.snapshot();
        let next = client.fetch_snapshot(prev.active_scan.clone());
        let changed = !prev.visibly_eq(&next);
        if let Ok(mut g) = self.snapshot.lock() {
            *g = Arc::new(next);
        }
        if changed {
            self.wake.notify();
        }
    }

    fn light_sync(&self, client: &AgentClient) -> bool {
        let prev = self.snapshot();
        let next = client.fetch_light_sync(&prev);
        let connected = next.connected;
        let changed = !prev.visibly_eq(&next);
        if let Ok(mut g) = self.snapshot.lock() {
            *g = Arc::new(next);
        }
        if changed {
            self.wake.notify();
        }
        connected
    }
}

struct ScourApp {
    client: AgentClient,
    shared: Arc<SharedState>,
    snap: Arc<AgentSnapshot>,
    banner: Option<(bool, String)>,
    detonation: Option<DetonationReport>,
    soc_dossier: Option<(String, SocDossier)>,
    vaccine: Option<VaccineArtifact>,
    memscan: Option<MemScanResponse>,
    show_all_traps: bool,
    prefs: DesktopPrefs,
    tab: Tab,
    activity_filter: ActivityFilter,
    pending_delete: Option<String>,
    focus_handle: FocusHandle,
    should_move: bool,
    resize_edge: Option<ResizeEdge>,
}

impl Focusable for ScourApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ScourApp {
    fn new(
        client: AgentClient,
        allow_autostart: bool,
        initial_tab: Tab,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = DesktopPrefs::load();
        let init_snap = Arc::new(AgentSnapshot::default());
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(Arc::clone(&init_snap)),
            banner: Mutex::new(None),
            detonation: Mutex::new(None),
            soc_dossier: Mutex::new(None),
            vaccine: Mutex::new(None),
            memscan: Mutex::new(None),
            last_progress_wake: Mutex::new(None),
            notifications_enabled: AtomicBool::new(prefs.notifications),
            wake: WakeSignal::new(),
        });

        // Initial snapshot off the UI thread; if unreachable and local, start the local agent
        // automatically (never spawning a second instance if an agent is already running).
        {
            let init_client = client.clone();
            let init_shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                api::request_flatpak_background_autostart();
                init_shared.refresh(&init_client);
                if !init_shared.snapshot().connected
                    && allow_autostart
                    && init_client.endpoint().is_local()
                {
                    if let Ok(msg) = api::start_local_agent(init_client.endpoint()) {
                        init_shared.set_banner(true, msg);
                        for _ in 0..20 {
                            std::thread::sleep(Duration::from_millis(300));
                            init_shared.refresh(&init_client);
                            if init_shared.snapshot().connected {
                                init_shared.clear_banner();
                                init_shared.wake.notify();
                                break;
                            }
                        }
                    }
                }
            });
        }

        // Background SSE listener for instant detections, progress, and updates
        {
            let sse_client = client.clone();
            let sse_shared = Arc::clone(&shared);
            std::thread::spawn(move || loop {
                let res = sse_client.stream_events_once(|ev| match ev.kind.as_str() {
                    "scan_progress" => {
                        sse_shared.update_scan_progress(ActiveScanProgress {
                            job_id: ev.job_id.clone().unwrap_or_default(),
                            scanned: ev.scanned.unwrap_or(0),
                            found: ev.found.unwrap_or(0),
                            current: ev.current.clone().unwrap_or_default(),
                        });
                    }
                    "scan_complete" => {
                        sse_shared.clear_active_scan();
                        let found = ev.found.unwrap_or(0);
                        let scanned = ev.scanned.unwrap_or(0);
                        let msg = if found == 0 {
                            format!(
                                "Scan finished — {} files clean",
                                format_count(scanned)
                            )
                        } else {
                            format!(
                                "Scan finished — {} scanned, {} threat{} found",
                                format_count(scanned),
                                found,
                                if found == 1 { "" } else { "s" }
                            )
                        };
                        sse_shared.set_banner(found == 0, msg);
                        sse_shared.refresh(&sse_client);
                    }
                    "detection" => {
                        let label = if ev.matches.is_empty() {
                            "threat".to_string()
                        } else {
                            ev.matches.join(", ")
                        };
                        let quarantined = ev.quarantine_id.is_some();
                        let action = if quarantined {
                            "Quarantined"
                        } else {
                            "Detected"
                        };
                        let path_str = ev.path.as_deref().unwrap_or("file");
                        if sse_shared.notifications_enabled.load(Ordering::Relaxed)
                            && !sse_shared.snapshot().status.desktop_notifications
                        {
                            let title = if quarantined {
                                "Scour — Threat quarantined"
                            } else {
                                "Scour — Threat detected"
                            };
                            api::send_desktop_notification(
                                title,
                                &format!("{label} in {path_str}"),
                                true,
                            );
                        }
                        sse_shared.set_banner(
                            false,
                            format!("{action} {label} in {path_str}"),
                        );
                        sse_shared.refresh(&sse_client);
                    }
                    "canary_trip" => {
                        let p = ev.path.as_deref().unwrap_or("trap");
                        sse_shared.set_banner(
                            false,
                            format!("IMMUNE TRAP TRIPPED at {p} — offending process frozen"),
                        );
                        sse_shared.refresh(&sse_client);
                    }
                    "ransomware_burst" => {
                        sse_shared.set_banner(
                            false,
                            "Ransomware mass-encryption burst detected — Time-Machine active".into(),
                        );
                        sse_shared.refresh(&sse_client);
                    }
                    "edr_alert" => {
                        let pid = ev.pid.unwrap_or(0);
                        let comm = ev.comm.as_deref().unwrap_or("process");
                        let sc = ev.score.unwrap_or(0);
                        sse_shared.set_banner(
                            false,
                            format!("EDR Alert: PID {pid} ({comm}) behavioral score {sc}"),
                        );
                        sse_shared.refresh(&sse_client);
                    }
                    "update_complete" => {
                        if ev.ok.unwrap_or(false) {
                            sse_shared.set_banner(
                                true,
                                "Signature feeds updated and reloaded".into(),
                            );
                        } else {
                            sse_shared.set_banner(
                                false,
                                format!(
                                    "Feed update failed: {}",
                                    ev.error.as_deref().unwrap_or("error")
                                ),
                            );
                        }
                        sse_shared.refresh(&sse_client);
                    }
                    _ => {
                        sse_shared.refresh(&sse_client);
                    }
                });
                if res.is_err() {
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }

        // Low-overhead differential sync (10s when connected, 3s when reconnecting)
        {
            let poll_client = client.clone();
            let poll_shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                let mut connected = true;
                loop {
                    std::thread::sleep(Duration::from_secs(if connected { 10 } else { 3 }));
                    connected = poll_shared.light_sync(&poll_client);
                }
            });
        }

        // Event-driven UI wakeup (zero idle timer wakeups, <1ms reaction to SSE/actions)
        let ui_shared = Arc::clone(&shared);
        cx.spawn(async move |this, cx| loop {
            ui_shared.wake.wait().await;
            let next_snap = ui_shared.snapshot();
            let next_banner = ui_shared.banner();
            let next_det = ui_shared.detonation.lock().ok().and_then(|g| g.clone());
            let next_soc = ui_shared.soc_dossier.lock().ok().and_then(|g| g.clone());
            let next_vac = ui_shared.vaccine.lock().ok().and_then(|g| g.clone());
            let next_mem = ui_shared.memscan.lock().ok().and_then(|g| g.clone());
            if this
                .update(cx, |this, cx| {
                    this.snap = next_snap;
                    this.banner = next_banner;
                    this.detonation = next_det;
                    this.soc_dossier = next_soc;
                    this.vaccine = next_vac;
                    this.memscan = next_mem;
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        })
        .detach();

        Self {
            client,
            shared,
            snap: init_snap,
            banner: None,
            detonation: None,
            soc_dossier: None,
            vaccine: None,
            memscan: None,
            show_all_traps: false,
            prefs,
            tab: initial_tab,
            activity_filter: ActivityFilter::All,
            pending_delete: None,
            focus_handle: cx.focus_handle(),
            should_move: false,
            resize_edge: None,
        }
    }

    fn set_color_mode(&mut self, mode: ColorMode, cx: &mut Context<Self>) {
        if self.prefs.color_mode != mode {
            self.prefs.color_mode = mode;
            self.prefs.save();
            cx.notify();
        }
    }

    fn set_dark_variant(&mut self, variant: DarkVariant, cx: &mut Context<Self>) {
        if self.prefs.dark_variant != variant {
            self.prefs.dark_variant = variant;
            self.prefs.save();
            cx.notify();
        }
    }

    fn toggle_desktop_notifications(&mut self, cx: &mut Context<Self>) {
        let next = !self.prefs.notifications;
        self.prefs.notifications = next;
        self.shared
            .notifications_enabled
            .store(next, Ordering::Relaxed);
        self.prefs.save();
        if self.snap.connected {
            self.apply_optimistic(
                |s| {
                    s.config.desktop_notifications = next;
                    s.status.desktop_notifications = next;
                },
                cx,
            );
            let client = self.client.clone();
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                let _ = client.patch_notifications(next);
                shared.refresh(&client);
            });
        } else {
            cx.notify();
        }
    }

    fn dismiss_banner(&mut self, cx: &mut Context<Self>) {
        self.shared.clear_banner();
        self.banner = None;
        cx.notify();
    }

    fn apply_optimistic(&mut self, f: impl FnOnce(&mut AgentSnapshot), cx: &mut Context<Self>) {
        self.snap = self.shared.mutate_optimistic(f);
        cx.notify();
    }

    fn spawn_bg_action<F>(&self, ok_msg: String, op: F)
    where
        F: FnOnce(&AgentClient) -> anyhow::Result<()> + Send + 'static,
    {
        let client = self.client.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            match op(&client) {
                Ok(()) => shared.set_banner(true, ok_msg),
                Err(e) => shared.set_banner(false, format!("{e:#}")),
            }
            shared.refresh(&client);
        });
    }

    fn open_scan_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Select files or folders to scan with scour".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let count = paths.len();
                let first = paths[0].to_string_lossy().into_owned();
                let list: Vec<String> = paths
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                std::thread::spawn(move || {
                    for p in &list {
                        if let Err(e) = client.trigger_scan_path(p, false) {
                            shared.set_banner(false, format!("Scan failed: {e:#}"));
                            shared.refresh(&client);
                            return;
                        }
                    }
                    let msg = if count == 1 {
                        format!("Scanning {first}")
                    } else {
                        format!("Scanning {count} selected paths")
                    };
                    shared.set_banner(true, msg);
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn open_detonate_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select a file to detonate inside Scour's 500ms networkless micro-sandbox".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first()
            {
                let p = first.to_string_lossy().into_owned();
                shared.set_banner(true, format!("Detonating {p} in networkless micro-sandbox..."));
                std::thread::spawn(move || {
                    match client.detonate_path(&p, 500) {
                        Ok(rep) => {
                            let ok = rep.verdict == "clean";
                            let msg = format!(
                                "Micro-sandbox verdict: {} (score {}, {} ms)",
                                rep.verdict.to_uppercase(),
                                rep.score,
                                rep.elapsed_ms
                            );
                            shared.set_detonation(rep);
                            shared.set_banner(ok, msg);
                        }
                        Err(e) => shared.set_banner(false, format!("Detonation failed: {e:#}")),
                    }
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |this, cx| {
                    this.tab = Tab::Immune;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn open_watch_folder_picker(&mut self, current_paths: Vec<String>, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Add folder to real-time protection".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let mut next = current_paths;
                let mut added = 0usize;
                for p in paths {
                    let s = p.to_string_lossy().into_owned();
                    if !next.iter().any(|existing| existing == &s) {
                        next.push(s);
                        added += 1;
                    }
                }
                if added == 0 {
                    return;
                }
                std::thread::spawn(move || {
                    match client.patch_watch_paths(&next) {
                        Ok(()) => shared.set_banner(
                            true,
                            format!(
                                "Added {} folder{} to real-time watch",
                                added,
                                if added == 1 { "" } else { "s" }
                            ),
                        ),
                        Err(e) => shared.set_banner(false, format!("Could not add folder: {e:#}")),
                    }
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn handle_dropped_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let list: Vec<String> = paths
            .0
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if list.is_empty() {
            return;
        }
        let msg = if list.len() == 1 {
            format!("Scanning dropped item: {}", list[0])
        } else {
            format!("Scanning {} dropped items", list.len())
        };
        self.spawn_bg_action(msg, move |c| {
            for p in &list {
                c.trigger_scan_path(p, false)?;
            }
            Ok(())
        });
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.shift
            && matches!(ev.keystroke.key.as_str(), "q" | "w")
        {
            window.remove_window();
            return;
        }
        if ev.keystroke.modifiers.control
            || ev.keystroke.modifiers.alt
            || ev.keystroke.modifiers.platform
        {
            return;
        }
        match ev.keystroke.key.as_str() {
            "1" => {
                self.tab = Tab::Overview;
                self.pending_delete = None;
                cx.notify();
            }
            "2" => {
                self.tab = Tab::Immune;
                self.pending_delete = None;
                cx.notify();
            }
            "3" => {
                self.tab = Tab::Quarantine;
                cx.notify();
            }
            "4" => {
                self.tab = Tab::Activity;
                self.pending_delete = None;
                cx.notify();
            }
            "5" => {
                self.tab = Tab::Protection;
                self.pending_delete = None;
                cx.notify();
            }
            "r" => {
                let client = self.client.clone();
                let shared = self.shared.clone();
                std::thread::spawn(move || shared.refresh(&client));
            }
            "escape" => {
                if self.pending_delete.is_some() {
                    self.pending_delete = None;
                    cx.notify();
                } else if self.banner.is_some() {
                    self.dismiss_banner(cx);
                }
            }
            _ => {}
        }
    }

    /// Pill toggle switch (`36x20px` track + `12x12px` sliding thumb).
    fn toggle_switch(
        id: impl Into<SharedString>,
        on: bool,
        t: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        let track_bg = if on { t.accent_safe } else { t.toggle_off_bg };
        let track_border = if on { t.accent_safe } else { t.border_strong };
        let thumb_bg = if on {
            t.ink_on_safe
        } else {
            t.toggle_off_thumb
        };
        let track = div()
            .id(id.into())
            .flex_shrink_0()
            .w(px(36.))
            .h(px(20.))
            .px(px(3.))
            .rounded(px(10.))
            .cursor_pointer()
            .flex()
            .items_center()
            .bg(rgb(track_bg))
            .border_1()
            .border_color(rgb(track_border));

        let track = if on {
            track.justify_end()
        } else {
            track.justify_start()
        };

        track.child(
            div()
                .w(px(12.))
                .h(px(12.))
                .rounded(px(6.))
                .bg(rgb(thumb_bg)),
        )
    }

    fn nav_button(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &str,
        shortcut: &'static str,
        badge: Option<usize>,
        tab: Tab,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tab == tab;
        let icon_color = if active {
            t.nav_active_icon
        } else {
            t.text_muted
        };
        let text_color = if active {
            t.text_primary
        } else {
            t.text_secondary
        };
        let bg_hover = t.bg_surface;
        let fg_hover = t.text_primary;

        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(6.))
            .cursor_pointer()
            .bg(rgb(if active { t.bg_raised } else { t.bg_rail }))
            .border_1()
            .border_color(rgb(if active {
                t.nav_active_border
            } else {
                t.bg_rail
            }))
            .text_color(rgb(text_color))
            .hover(move |s| s.bg(rgb(bg_hover)).text_color(rgb(fg_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                this.pending_delete = None;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(icon(icon_path, 15., icon_color))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(label.to_string()),
                    ),
            );

        if let Some(n) = badge
            && n > 0
        {
            row = row.child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(9.))
                    .bg(rgb(t.accent_alert_btn))
                    .text_color(rgb(t.ink_on_alert))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(n.to_string()),
            );
        } else {
            row = row.child(
                div()
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(rgb(t.shortcut_bg))
                    .border_1()
                    .border_color(rgb(t.shortcut_border))
                    .text_xs()
                    .text_color(rgb(t.shortcut_fg))
                    .child(shortcut),
            );
        }
        row
    }

    fn render_sidebar(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (status_color, status_text) = if !snap.connected {
            (t.accent_warn, "Agent offline")
        } else if snap.status.quarantine_count > 0 {
            (t.accent_alert, "Attention needed")
        } else if snap.status.scanner_healthy {
            (t.accent_safe, "Protected")
        } else {
            (t.accent_warn, "Worker offline")
        };

        let env_badge = if snap.status.sandbox.starts_with("landlock") {
            "Landlock"
        } else if snap.connected {
            "Isolated"
        } else {
            "Offline"
        };

        let side_scan_hover = t.side_scan_hover;
        let bg_raised = t.bg_raised;
        let border_strong = t.border_strong;

        div()
            .w(px(216.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(t.bg_rail))
            .border_r_1()
            .border_color(rgb(t.border_subtle))
            .px(px(12.))
            .py(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(
                        // Brand header + live status
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .px(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(9.))
                                            .child(
                                                div()
                                                    .w(px(28.))
                                                    .h(px(28.))
                                                    .rounded(px(7.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .bg(rgb(t.brand_tile_bg))
                                                    .border_1()
                                                    .border_color(rgb(t.brand_tile_border))
                                                    .child(icon(
                                                        icons::BRAND_MARK,
                                                        18.,
                                                        t.brand_tile_fg,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(t.text_primary))
                                                    .child("scour"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(t.text_muted))
                                            .child(if snap.status.version.is_empty() {
                                                String::new()
                                            } else {
                                                format!("v{}", snap.status.version)
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(
                                        div()
                                            .w(px(7.))
                                            .h(px(7.))
                                            .rounded(px(4.))
                                            .bg(rgb(status_color)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(t.text_secondary))
                                            .child(status_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(self.nav_button(
                                "nav-overview",
                                icons::SHIELD_CHECK,
                                "Overview",
                                "1",
                                None,
                                Tab::Overview,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-immune",
                                icons::RADAR,
                                "Immune & EDR",
                                "2",
                                {
                                    let n = snap.status.edr_alerts
                                        + snap.status.timemachine_endangered
                                        + snap.immune.traps.tripped;
                                    (n > 0).then_some(n)
                                },
                                Tab::Immune,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-quarantine",
                                icons::VAULT,
                                "Quarantine",
                                "3",
                                Some(snap.quarantine.len()),
                                Tab::Quarantine,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-activity",
                                icons::ACTIVITY,
                                "Activity",
                                "4",
                                None,
                                Tab::Activity,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-protection",
                                icons::SLIDERS,
                                "Protection",
                                "5",
                                None,
                                Tab::Protection,
                                t,
                                cx,
                            )),
                    ),
            )
            .child(
                // Bottom actions + quiet connection footer
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .id("btn-pick-scan")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(t.side_scan_bg))
                            .border_1()
                            .border_color(rgb(t.side_scan_border))
                            .hover(move |s| s.bg(rgb(side_scan_hover)))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.side_scan_fg))
                            .on_click(cx.listener(|this, _, _, cx| this.open_scan_picker(cx)))
                            .child(icon(icons::SCAN, 14., t.side_scan_fg))
                            .child("Scan files..."),
                    )
                    .child(
                        div()
                            .id("btn-update-feeds")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_surface))
                            .border_1()
                            .border_color(rgb(t.btn_sec_border))
                            .hover(move |s| s.bg(rgb(bg_raised)).border_color(rgb(border_strong)))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.spawn_bg_action(
                                    "Started multi-feed signature update".into(),
                                    |c| c.trigger_update(),
                                );
                            }))
                            .child(icon(icons::REFRESH, 13., t.text_secondary))
                            .child(if snap.status.updating {
                                "Updating feeds..."
                            } else {
                                "Update feeds"
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .pt(px(4.))
                            .px(px(2.))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(self.client.short_label()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(rgb(t.bg_surface))
                                    .border_1()
                                    .border_color(rgb(t.border_subtle))
                                    .text_xs()
                                    .text_color(rgb(if snap.status.sandbox.starts_with("landlock") {
                                        t.accent_safe
                                    } else {
                                        t.text_muted
                                    }))
                                    .child(env_badge),
                            ),
                    ),
            )
    }

    fn telemetry_cell(label: &str, value: String, accent: u32, t: &Theme) -> impl IntoElement {
        div()
            .flex_1()
            .min_w(px(115.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(14.))
            .py(px(12.))
            .bg(rgb(t.bg_surface))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(accent))
                    .child(value),
            )
    }

    fn render_overview(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bg_raised = t.bg_raised;
        let bg_hover = t.bg_hover;
        let bg_alert_tint = t.bg_alert_tint;
        let accent_safe = t.accent_safe;
        let accent_safe_hover = t.accent_safe_hover;
        let accent_alert_btn_hover = t.accent_alert_btn_hover;

        if !snap.connected {
            let listen_hint = self.client.endpoint().listen_arg();
            let can_start_local =
                self.client.endpoint().is_local() && api::find_local_scour_binary().is_some();
            let mut actions = div().flex().items_center().gap(px(10.));
            if can_start_local {
                actions = actions.child(
                    div()
                        .id("btn-start-local-agent")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .px(px(14.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(t.accent_safe))
                        .hover(move |s| s.bg(rgb(accent_safe_hover)))
                        .text_color(rgb(t.ink_on_safe))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(|this, _, _, _| {
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            std::thread::spawn(move || {
                                match api::start_local_agent(client.endpoint()) {
                                    Ok(msg) => {
                                        shared.set_banner(true, msg);
                                        for _ in 0..20 {
                                            std::thread::sleep(Duration::from_millis(300));
                                            shared.refresh(&client);
                                            if shared.snapshot().connected {
                                                shared.clear_banner();
                                                shared.wake.notify();
                                                break;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        shared.set_banner(
                                            false,
                                            format!("Could not start local agent: {e:#}"),
                                        );
                                    }
                                }
                            });
                        }))
                        .child(icon(icons::PLAY, 13., t.ink_on_safe))
                        .child("Start Local Agent"),
                );
            }
            let retry_hover = if can_start_local {
                bg_hover
            } else {
                accent_safe_hover
            };
            actions = actions.child(
                div()
                    .id("btn-retry")
                    .w(px(124.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(rgb(if can_start_local {
                        t.bg_raised
                    } else {
                        t.accent_safe
                    }))
                    .hover(move |s| s.bg(rgb(retry_hover)))
                    .border_1()
                    .border_color(rgb(if can_start_local {
                        t.border_strong
                    } else {
                        t.accent_safe
                    }))
                    .text_color(rgb(if can_start_local {
                        t.text_primary
                    } else {
                        t.ink_on_safe
                    }))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(cx.listener(|this, _, _, _| {
                        let client = this.client.clone();
                        let shared = this.shared.clone();
                        std::thread::spawn(move || shared.refresh(&client));
                    }))
                    .child(icon(
                        icons::REFRESH,
                        13.,
                        if can_start_local {
                            t.text_primary
                        } else {
                            t.ink_on_safe
                        },
                    ))
                    .child("Reconnect"),
            );

            return div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(20.))
                .rounded(px(8.))
                .bg(rgb(t.bg_warn_tint))
                .border_1()
                .border_color(rgb(t.border_warn))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon(icons::SHIELD_ALERT, 18., t.accent_warn))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.text_primary))
                                .child("scour agent is not reachable"),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_secondary))
                        .child(snap.error.clone().unwrap_or_default()),
                )
                .child(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(px(6.))
                        .bg(rgb(t.bg_rail))
                        .border_1()
                        .border_color(rgb(t.border_subtle))
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .child(format!(
                            "scour agent --db ~/.local/share/scour/sigs.scdb --watch ~/Downloads --listen {listen_hint}"
                        )),
                )
                .child(actions);
        }

        let has_q = snap.status.quarantine_count > 0;
        let bootstrapping = snap.status.updating && snap.status.signatures == 0;
        let (posture_bg, posture_border, posture_accent, posture_icon) = if has_q {
            (
                t.bg_alert_tint,
                t.border_alert,
                t.accent_alert,
                icons::SHIELD_ALERT,
            )
        } else if bootstrapping {
            (t.bg_warn_tint, t.border_warn, t.accent_warn, icons::REFRESH)
        } else {
            (
                t.bg_safe_tint,
                t.border_safe,
                t.accent_safe,
                icons::SHIELD_CHECK,
            )
        };

        let posture_title = if has_q {
            match snap.status.quarantine_count {
                1 => "1 threat isolated in quarantine".to_string(),
                n => format!("{n} threats isolated in quarantine"),
            }
        } else if bootstrapping {
            "Downloading initial signature feeds...".to_string()
        } else {
            "Real-time protection active".to_string()
        };

        let sandbox_part = if snap.status.sandbox.starts_with("landlock") {
            "Landlock sandbox".to_string()
        } else if snap.status.sandbox == "off" || snap.status.sandbox.is_empty() {
            "Isolated worker".to_string()
        } else {
            snap.status.sandbox.clone()
        };

        let sig_part = if snap.status.signatures > 0 {
            if snap.status.rule_count > 0 && snap.status.hash_count > 0 {
                format!(
                    "{} signatures ({} rules · {} hashes)",
                    format_count(snap.status.signatures),
                    format_count(snap.status.rule_count),
                    format_count(snap.status.hash_count)
                )
            } else {
                format!("{} signatures", format_count(snap.status.signatures))
            }
        } else if bootstrapping {
            "Building initial signature database in background".to_string()
        } else if !snap.status.db_version.is_empty() && snap.status.db_version != "0" {
            format!("DB v{}", snap.status.db_version)
        } else if !snap.config.feeds.is_empty() {
            format!("{} feeds active", snap.config.feeds.len())
        } else {
            "Database loaded".to_string()
        };

        let hero_btn_bg = if has_q {
            t.accent_alert_btn
        } else {
            t.accent_safe
        };
        let hero_btn_hover = if has_q {
            accent_alert_btn_hover
        } else {
            accent_safe_hover
        };
        let hero_btn_fg = if has_q {
            t.ink_on_alert
        } else {
            t.ink_on_safe
        };

        let mut col = div().flex().flex_col().gap(px(18.));

        // 1. Quiet, authoritative Posture Strip
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(14.))
                .px(px(18.))
                .py(px(16.))
                .rounded(px(8.))
                .bg(rgb(posture_bg))
                .border_1()
                .border_color(rgb(posture_border))
                .child(
                    div()
                        .min_w(px(230.))
                        .flex_1()
                        .flex()
                        .items_start()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .mt(px(2.))
                                .child(icon(posture_icon, 20., posture_accent)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child(posture_title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_secondary))
                                        .child(format!(
                                            "{sig_part}  ·  {sandbox_part}  ·  Uptime {}",
                                            format_uptime(snap.status.uptime_s)
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("btn-hero-action")
                        .flex_shrink_0()
                        .px(px(13.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(hero_btn_bg))
                        .hover(move |s| s.bg(rgb(hero_btn_hover)))
                        .text_color(rgb(hero_btn_fg))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if has_q {
                                this.tab = Tab::Quarantine;
                                cx.notify();
                            } else {
                                this.open_scan_picker(cx);
                            }
                        }))
                        .child(if has_q {
                            "Review quarantine"
                        } else {
                            "Scan file or folder"
                        }),
                ),
        );

        // Live async scan progress bar (if active)
        if let Some(prog) = &snap.active_scan {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(t.bg_safe_tint))
                    .border_1()
                    .border_color(rgb(t.border_safe))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.accent_safe))
                                    .child(format!(
                                        "Scanning — {} files checked, {} found",
                                        format_count(prog.scanned),
                                        prog.found
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(prog.current.clone()),
                            ),
                    ),
            );
        }

        // 2. Unified hairline-divided Telemetry Strip (no chunky duplicate cards)
        let sig_metric = if snap.status.signatures > 0 {
            format_count(snap.status.signatures)
        } else {
            format!("{} feeds", snap.config.feeds.len())
        };
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(1.))
                .overflow_hidden()
                .rounded(px(8.))
                .bg(rgb(t.border_subtle))
                .border_1()
                .border_color(rgb(t.border_subtle))
                .child(Self::telemetry_cell(
                    "Files scanned",
                    format_count(snap.status.files_scanned),
                    t.text_primary,
                    t,
                ))
                .child(Self::telemetry_cell(
                    "Threats detected",
                    format_count(snap.status.threats_detected),
                    if snap.status.threats_detected > 0 {
                        t.accent_alert
                    } else {
                        t.accent_safe
                    },
                    t,
                ))
                .child(Self::telemetry_cell(
                    "Quarantined",
                    snap.status.quarantine_count.to_string(),
                    if snap.status.quarantine_count > 0 {
                        t.accent_alert
                    } else {
                        t.text_primary
                    },
                    t,
                ))
                .child(Self::telemetry_cell(
                    "Signatures",
                    sig_metric,
                    t.text_primary,
                    t,
                ))
                .child(Self::telemetry_cell(
                    "AI zero-day",
                    if !snap.config.ml_enabled {
                        "Off".to_string()
                    } else if snap.status.ml_loaded {
                        format!("{} models", snap.status.ml_models.len())
                    } else if !snap.status.ml_models.is_empty() {
                        format!("{} built-in", snap.status.ml_models.len())
                    } else {
                        "Pending".to_string()
                    },
                    if !snap.config.ml_enabled {
                        t.text_muted
                    } else if snap.status.ml_loaded || !snap.status.ml_models.is_empty() {
                        t.accent_safe
                    } else {
                        t.accent_warn
                    },
                    t,
                )),
        );

        // 2b. 7-Layer Autonomous Immune Status Strip (compact clickable shortcut to Immune & EDR)
        let traps_tripped = snap.immune.traps.tripped > 0;
        let tm_endangered = snap.status.timemachine_endangered > 0;
        let edr_hot = snap.status.edr_alerts > 0;
        let posture_cves = snap
            .immune
            .last_posture
            .as_ref()
            .map(|p| p.vulnerable_count);
        col = col.child(
            div()
                .id("overview-immune-strip")
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .px(px(16.))
                .py(px(11.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(if traps_tripped || tm_endangered {
                    t.bg_alert_tint
                } else {
                    t.bg_surface
                }))
                .border_1()
                .border_color(rgb(if traps_tripped || tm_endangered {
                    t.border_alert
                } else {
                    t.border_subtle
                }))
                .hover(move |s| s.bg(rgb(bg_raised)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tab = Tab::Immune;
                    cx.notify();
                }))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .child(icon(
                                    icons::RADAR,
                                    15.,
                                    if traps_tripped || tm_endangered {
                                        t.accent_alert
                                    } else {
                                        t.accent_safe
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.text_primary))
                                        .child("Immune"),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if traps_tripped {
                                    t.accent_alert
                                } else {
                                    t.text_secondary
                                }))
                                .child(if traps_tripped {
                                    format!("{} tripped", snap.immune.traps.tripped)
                                } else {
                                    format!("{} canaries", snap.status.traps_armed)
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if tm_endangered {
                                    t.accent_alert
                                } else {
                                    t.text_secondary
                                }))
                                .child(if tm_endangered {
                                    format!("{} endangered", snap.status.timemachine_endangered)
                                } else {
                                    format!("{} snapshots", snap.status.timemachine_snapshots)
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if edr_hot {
                                    t.accent_warn
                                } else {
                                    t.text_secondary
                                }))
                                .child(if edr_hot {
                                    format!("{} EDR alerts", snap.status.edr_alerts)
                                } else {
                                    "EDR clean".to_string()
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .child(format!(
                                    "{} vaccine{}",
                                    snap.status.vaccines_count,
                                    if snap.status.vaccines_count == 1 { "" } else { "s" }
                                )),
                        )
                        .when_some(posture_cves, |el, cves| {
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if cves > 0 {
                                        t.accent_warn
                                    } else {
                                        t.accent_safe
                                    }))
                                    .child(format!("{cves} CVEs")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(t.accent_safe))
                        .child("Command Center →"),
                ),
        );

        // 3. Tactile Drag-and-Drop Scan Strip
        col = col.child(
            div()
                .id("drop-scan-strip")
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(rgb(t.bg_surface))
                .border_1()
                .border_color(rgb(t.border_strong))
                .hover(move |s| s.bg(rgb(bg_raised)).border_color(rgb(accent_safe)))
                .on_click(cx.listener(|this, _, _, cx| this.open_scan_picker(cx)))
                .child(
                    div()
                        .min_w(px(200.))
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon(icons::SCAN, 16., t.accent_safe))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.text_primary))
                                        .child("On-demand scan"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child("Drop files or folders anywhere onto this window, or click to browse"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(10.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child("Browse..."),
                ),
        );

        // 4. Watched Folders Table (clean section header + hairline-divided rows, live Add/Remove)
        let watched = &snap.status.watching;
        let mut table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        if watched.is_empty() {
            table = table.child(
                div()
                    .px(px(16.))
                    .py(px(18.))
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child("No watched folders yet. Add a directory like Downloads to scan new files automatically."),
            );
        } else {
            for (idx, path) in watched.iter().enumerate() {
                let p_scan = path.clone();
                let p_remove = path.clone();
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .hover(move |s| s.bg(rgb(bg_raised)));
                if idx > 0 {
                    row = row.border_t_1().border_color(rgb(t.border_subtle));
                }
                table = table.child(
                    row.child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .child(icon(icons::FOLDER, 15., t.text_muted))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .child(path.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(SharedString::from(format!("scan-watch-{idx}")))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .px(px(9.))
                                    .py(px(4.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_raised))
                                    .border_1()
                                    .border_color(rgb(t.border_strong))
                                    .hover(move |s| s.bg(rgb(bg_hover)))
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        let target = p_scan.clone();
                                        this.spawn_bg_action(
                                            format!("Started scan of {target}"),
                                            move |c| c.trigger_scan_path(&target, false),
                                        );
                                    }))
                                    .child(icon(icons::PLAY, 10., t.accent_safe))
                                    .child("Scan"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("rm-watch-{idx}")))
                                    .w(px(26.))
                                    .h(px(24.))
                                    .rounded(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgb(bg_alert_tint)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut next = this.snap.status.watching.clone();
                                        next.retain(|x| x != &p_remove);
                                        let removed = p_remove.clone();
                                        let optimistic = next.clone();
                                        this.apply_optimistic(
                                            |s| {
                                                s.status.watching = optimistic.clone();
                                                s.config.watch_paths = optimistic;
                                            },
                                            cx,
                                        );
                                        this.spawn_bg_action(
                                            format!("Stopped watching {removed}"),
                                            move |c| c.patch_watch_paths(&next),
                                        );
                                    }))
                                    .child(icon(icons::CLOSE, 13., t.text_muted)),
                            ),
                    ),
                );
            }
        }

        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.text_primary))
                                        .child("Watched folders"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(format!("{}", watched.len())),
                                ),
                        )
                        .child(
                            div()
                                .id("btn-add-watch")
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .bg(rgb(t.bg_surface))
                                .border_1()
                                .border_color(rgb(t.btn_sec_border))
                                .hover(move |s| s.bg(rgb(bg_raised)))
                                .text_xs()
                                .text_color(rgb(t.text_primary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let current = this.snap.status.watching.clone();
                                    this.open_watch_folder_picker(current, cx);
                                }))
                                .child(icon(icons::FOLDER_PLUS, 13., t.accent_safe))
                                .child("Add folder"),
                        ),
                )
                .child(table),
        );

        col
    }

    fn render_immune(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bg_raised = t.bg_raised;
        let bg_hover = t.bg_hover;
        let accent_alert_btn = t.accent_alert_btn;
        let accent_alert_btn_hover = t.accent_alert_btn_hover;
        let ink_on_alert = t.ink_on_alert;
        let traps = &snap.immune.traps;
        let tm = &snap.immune.timemachine;
        let findings = &snap.immune.edr_findings;

        let mut col = div().flex().flex_col().gap(px(18.));

        // Section 1: Active Immune Traps (Layer 3) + Ransomware Time-Machine (Layer 4)
        let traps_section = {
            let mut tbl = div()
                .flex()
                .flex_col()
                .rounded(px(8.))
                .bg(rgb(t.bg_surface))
                .border_1()
                .border_color(rgb(if traps.tripped > 0 || tm.endangered > 0 {
                    t.border_alert
                } else {
                    t.border_subtle
                }));

            // Top summary + action bar
            tbl = tbl.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        div()
                            .min_w(px(220.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Active Canaries & Ransomware Time-Machine"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(format!(
                                        "{}/{} traps intact ({} tripped)  ·  {} clean snapshots ({}, {} endangered)",
                                        traps.intact,
                                        traps.armed,
                                        traps.tripped,
                                        tm.snapshots,
                                        format_bytes(tm.vault_bytes),
                                        tm.endangered
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("btn-arm-traps")
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_raised))
                                    .border_1()
                                    .border_color(rgb(t.border_strong))
                                    .hover(move |s| s.bg(rgb(bg_hover)))
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.spawn_bg_action(
                                            "Re-armed ransomware canaries & honey-credentials".into(),
                                            |c| {
                                                c.arm_immune_traps()?;
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .child("Re-arm traps"),
                            )
                            .child(
                                div()
                                    .id("btn-verify-traps")
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_raised))
                                    .border_1()
                                    .border_color(rgb(t.border_strong))
                                    .hover(move |s| s.bg(rgb(bg_hover)))
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let client = this.client.clone();
                                        let shared = this.shared.clone();
                                        std::thread::spawn(move || {
                                            match client.verify_immune_traps() {
                                                Ok(true) => shared.set_banner(
                                                    true,
                                                    "All planted canaries and honey-credentials verified intact".into(),
                                                ),
                                                Ok(false) => shared.set_banner(
                                                    false,
                                                    "ALERT: One or more immune traps were modified or deleted!".into(),
                                                ),
                                                Err(e) => shared.set_banner(false, format!("{e:#}")),
                                            }
                                            shared.refresh(&client);
                                        });
                                    }))
                                    .child("Verify"),
                            )
                            .child(
                                div()
                                    .id("btn-tm-rollback")
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(if tm.endangered > 0 {
                                        accent_alert_btn
                                    } else {
                                        t.bg_raised
                                    }))
                                    .border_1()
                                    .border_color(rgb(if tm.endangered > 0 {
                                        accent_alert_btn
                                    } else {
                                        t.border_strong
                                    }))
                                    .hover(move |s| {
                                        s.bg(rgb(if tm.endangered > 0 {
                                            accent_alert_btn_hover
                                        } else {
                                            bg_hover
                                        }))
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if tm.endangered > 0 {
                                        ink_on_alert
                                    } else {
                                        t.text_primary
                                    }))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let client = this.client.clone();
                                        let shared = this.shared.clone();
                                        std::thread::spawn(move || {
                                            match client.rollback_timemachine(true) {
                                                Ok(r) => shared.set_banner(
                                                    r.failed == 0,
                                                    format!(
                                                        "Time-Machine rollback: {} file{} restored, {} failed",
                                                        r.restored,
                                                        if r.restored == 1 { "" } else { "s" },
                                                        r.failed
                                                    ),
                                                ),
                                                Err(e) => shared.set_banner(false, format!("Rollback failed: {e:#}")),
                                            }
                                            shared.refresh(&client);
                                        });
                                    }))
                                    .child(icon(
                                        icons::ROTATE_CCW,
                                        12.,
                                        if tm.endangered > 0 {
                                            ink_on_alert
                                        } else {
                                            t.accent_safe
                                        },
                                    ))
                                    .child("Time-Machine Rollback"),
                            ),
                    ),
            );

            let trap_limit = if self.show_all_traps {
                traps.traps.len()
            } else {
                3.min(traps.traps.len())
            };
            for trap in traps.traps.iter().take(trap_limit) {
                let kind_label = match trap.kind.as_str() {
                    "ransomware_canary" => "Canary".to_string(),
                    "honey_credential" => "Honey-Cred".to_string(),
                    other => other.to_string(),
                };
                tbl = tbl.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(16.))
                        .py(px(7.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .child(trap.path.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(rgb(t.chip_bg))
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(kind_label),
                                )
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(rgb(if trap.intact {
                                            t.bg_safe_tint
                                        } else {
                                            t.bg_alert_tint
                                        }))
                                        .text_xs()
                                        .text_color(rgb(if trap.intact {
                                            t.accent_safe
                                        } else {
                                            t.accent_alert
                                        }))
                                        .child(if trap.intact { "Intact" } else { "TRIPPED" }),
                                ),
                        ),
                );
            }
            if traps.traps.len() > 3 {
                let extra = traps.traps.len() - 3;
                let expanded = self.show_all_traps;
                tbl = tbl.child(
                    div()
                        .id("btn-toggle-traps-list")
                        .px(px(16.))
                        .py(px(7.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_all_traps = !this.show_all_traps;
                            cx.notify();
                        }))
                        .child(if expanded {
                            "Collapse trap list".to_string()
                        } else {
                            format!("Show all {} traps (+{extra} more intact)", traps.traps.len())
                        }),
                );
            }
            tbl
        };
        col = col.child(traps_section);

        // Section 2: Behavioral EDR Process Monitor (Layer 2)
        let mut edr_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(13.))
                    .child(
                        div()
                            .min_w(px(220.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Behavioral EDR Process Monitor"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Scores live /proc process lineages, fileless memfd executions, /tmp interpreters, and reverse shells."),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-edr-scan")
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_raised))
                            .border_1()
                            .border_color(rgb(t.border_strong))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.spawn_bg_action(
                                    "Audited live process tree".into(),
                                    |c| {
                                        let _ = c.scan_edr_processes()?;
                                        Ok(())
                                    },
                                );
                            }))
                            .child("Scan processes"),
                    ),
            );

        if findings.is_empty() {
            edr_box = edr_box.child(
                div()
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .text_xs()
                    .text_color(rgb(t.accent_safe))
                    .child("0 suspicious process lineages detected."),
            );
        } else {
            for (idx, f) in findings.iter().take(12).enumerate() {
                let pid = f.pid;
                let is_frozen = f.frozen || f.state == "T" || f.state == "t";
                let next_act = if is_frozen { "resume" } else { "freeze" };
                let act_label = if is_frozen { "Resume" } else { "Freeze" };
                edr_box = edr_box.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(16.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
                        .child(
                            div()
                                .min_w(px(220.))
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(if f.score >= 70 {
                                            t.accent_alert
                                        } else {
                                            t.accent_warn
                                        }))
                                        .child(format!(
                                            "PID {} ({} ← {})  ·  score {}  ·  state {}",
                                            f.pid, f.comm, f.parent_comm, f.score, f.state
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_primary))
                                        .child(f.signals.join(" · ")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(f.cmdline.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("edr-freeze-{idx}")))
                                        .px(px(8.))
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .bg(rgb(t.bg_raised))
                                        .border_1()
                                        .border_color(rgb(t.border_strong))
                                        .hover(move |s| s.bg(rgb(bg_hover)))
                                        .text_xs()
                                        .text_color(rgb(t.text_primary))
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            this.spawn_bg_action(
                                                format!("Sent {next_act} to PID {pid}"),
                                                move |c| {
                                                    let _ = c.control_edr_process(pid, next_act)?;
                                                    Ok(())
                                                },
                                            );
                                        }))
                                        .child(act_label),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("edr-mem-{idx}")))
                                        .px(px(8.))
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .bg(rgb(t.bg_raised))
                                        .border_1()
                                        .border_color(rgb(t.border_strong))
                                        .hover(move |s| s.bg(rgb(bg_hover)))
                                        .text_xs()
                                        .text_color(rgb(t.text_primary))
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            let client = this.client.clone();
                                            let shared = this.shared.clone();
                                            std::thread::spawn(move || {
                                                match client.memscan_process(pid) {
                                                    Ok(r) => {
                                                        let n = r.hits.len();
                                                        shared.set_memscan(r);
                                                        shared.set_banner(
                                                            n == 0,
                                                            format!(
                                                                "RAM scan PID {pid}: {n} hit{}",
                                                                if n == 1 { "" } else { "s" }
                                                            ),
                                                        );
                                                    }
                                                    Err(e) => shared.set_banner(
                                                        false,
                                                        format!("RAM scan failed: {e:#}"),
                                                    ),
                                                }
                                            });
                                        }))
                                        .child("Scan RAM"),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("edr-kill-{idx}")))
                                        .px(px(8.))
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .bg(rgb(t.bg_alert_tint))
                                        .border_1()
                                        .border_color(rgb(t.border_alert))
                                        .text_xs()
                                        .text_color(rgb(t.accent_alert))
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            this.spawn_bg_action(
                                                format!("Terminated PID {pid}"),
                                                move |c| {
                                                    let _ = c.control_edr_process(pid, "kill")?;
                                                    Ok(())
                                                },
                                            );
                                        }))
                                        .child("Kill"),
                                ),
                        ),
                );
            }
        }
        if let Some(ms) = &self.memscan {
            edr_box = edr_box.child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .bg(rgb(t.bg_raised))
                    .text_xs()
                    .text_color(rgb(if ms.hits.is_empty() {
                        t.accent_safe
                    } else {
                        t.accent_alert
                    }))
                    .child(if ms.hits.is_empty() {
                        format!("RAM Scan PID {}: Clean (no unpacked malicious segments).", ms.pid)
                    } else {
                        format!(
                            "RAM Scan PID {}: {} hit(s) — {}",
                            ms.pid,
                            ms.hits.len(),
                            ms.hits
                                .iter()
                                .map(|h| format!("{} {:?}", h.region, h.matches))
                                .collect::<Vec<_>>()
                                .join("; ")
                        )
                    }),
            );
        }
        col = col.child(edr_box);

        // Section 3: 60ms Ephemeral Micro-Sandbox Detonator (Layer 5)
        let mut det_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(13.))
                    .child(
                        div()
                            .min_w(px(220.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(icon(icons::CPU, 15., t.accent_safe))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t.text_primary))
                                            .child("Micro-Sandbox Detonator"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Execute untrusted scripts/binaries inside an ephemeral networkless bubblewrap + strace glass box with decoy honey-files."),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-detonate-pick")
                            .flex_shrink_0()
                            .px(px(11.))
                            .py(px(6.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.side_scan_bg))
                            .border_1()
                            .border_color(rgb(t.side_scan_border))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.side_scan_fg))
                            .on_click(cx.listener(|this, _, _, cx| this.open_detonate_picker(cx)))
                            .child("Detonate file..."),
                    ),
            );
        if let Some(det) = &self.detonation {
            let v_color = match det.verdict.as_str() {
                "malicious" => t.accent_alert,
                "suspicious" => t.accent_warn,
                _ => t.accent_safe,
            };
            let mut body = div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .px(px(16.))
                .py(px(12.))
                .border_t_1()
                .border_color(rgb(t.border_subtle))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(v_color))
                        .child(format!(
                            "Verdict: {} (score {})  ·  {} ms  ·  backend: {}  ·  {}",
                            det.verdict.to_uppercase(),
                            det.score,
                            det.elapsed_ms,
                            det.sandbox_backend,
                            det.path
                        )),
                );
            if !det.honey_touched.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_alert))
                        .child(format!("Honey files touched: {}", det.honey_touched.join(", "))),
                );
            }
            if !det.network_attempts.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_warn))
                        .child(format!("Blocked network calls: {}", det.network_attempts.join(", "))),
                );
            }
            if !det.dropped_files.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_secondary))
                        .child(format!("Dropped files: {}", det.dropped_files.join(", "))),
                );
            }
            if !det.signals.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(det.signals.join(" · ")),
                );
            }
            det_box = det_box.child(body);
        }
        col = col.child(det_box);

        // Section 4: Proactive CVE Posture & Landlock Virtual Patching (Layer 6) + Vaccines (Layer 7A)
        let mut posture_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(13.))
                    .child(
                        div()
                            .min_w(px(220.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Proactive CVE Posture, Virtual Patching & Vaccines"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(format!(
                                        "Audits installed packages against OSV.dev, ports & host hygiene · {} verified Auto-YARA vaccine{}",
                                        snap.immune.vaccines_count,
                                        if snap.immune.vaccines_count == 1 { "" } else { "s" }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-posture-audit")
                            .flex_shrink_0()
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_raised))
                            .border_1()
                            .border_color(rgb(t.border_strong))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, _| {
                                let client = this.client.clone();
                                let shared = this.shared.clone();
                                shared.set_banner(true, "Running OSV.dev CVE & system hygiene audit...".into());
                                std::thread::spawn(move || {
                                    match client.audit_posture(false) {
                                        Ok(rep) => shared.set_banner(
                                            rep.vulnerable_count == 0,
                                            format!(
                                                "Posture audit complete: {} pkgs checked, {} vulnerable, {} hygiene issue(s)",
                                                rep.scanned_packages,
                                                rep.vulnerable_count,
                                                rep.hygiene_issues.len()
                                            ),
                                        ),
                                        Err(e) => shared.set_banner(false, format!("Posture audit failed: {e:#}")),
                                    }
                                    shared.refresh(&client);
                                });
                            }))
                            .child("Run OSV & Posture Audit"),
                    ),
            );

        if let Some(p) = &snap.immune.last_posture {
            let mut pb = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(16.))
                .py(px(12.))
                .border_t_1()
                .border_color(rgb(t.border_subtle))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_secondary))
                        .child(format!(
                            "Inspected {} packages (OSV={})  ·  {} vulnerable  ·  {} listening ports  ·  {} hygiene issues",
                            p.scanned_packages,
                            if p.osv_checked { "checked" } else { "offline" },
                            p.vulnerable_count,
                            p.listening_ports.len(),
                            p.hygiene_issues.len()
                        )),
                );
            for v in p.vulnerable_packages.iter().take(6) {
                pb = pb.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_warn))
                        .child(format!(
                            "CVE: {} {} ({})  →  {}",
                            v.package,
                            v.version,
                            v.vuln_ids.iter().take(3).cloned().collect::<Vec<_>>().join(", "),
                            v.patch_cmd
                        )),
                );
            }
            for h in p.hygiene_issues.iter().take(5) {
                pb = pb.child(
                    div()
                        .text_xs()
                        .text_color(rgb(if h.severity == "high" {
                            t.accent_alert
                        } else {
                            t.accent_warn
                        }))
                        .child(format!("[{}] {} — {}", h.severity.to_uppercase(), h.title, h.detail)),
                );
            }
            for vp in p.virtual_patches.iter().take(4) {
                pb = pb.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .child(format!("Virtual patch: {vp}")),
                );
            }
            posture_box = posture_box.child(pb);
        }
        if !snap.immune.vaccines.is_empty() {
            posture_box = posture_box.child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .text_xs()
                    .text_color(rgb(t.accent_safe))
                    .child(format!(
                        "Active Auto-YARA vaccines: {}",
                        snap.immune.vaccines.join(", ")
                    )),
            );
        }
        col = col.child(posture_box);

        // Section 4: Proactive Landlock Vault Shield (Per-App Kernel Isolation)
        let mut shield_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Landlock Vault Shield (Proactive Zero-Day Isolation)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(format!(
                                        "Kernel Landlock v{}  ·  {} protected credential & persistence rules (~/.ssh, ~/.aws, ~/.gnupg, autostart)",
                                        snap.shield.landlock_abi, snap.shield.vault_rules
                                    )),
                            ),
                    ),
            );
        if snap.shield.apps.is_empty() {
            shield_box = shield_box.child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child("No known high-risk desktop launchers detected (use `scour shield --profile vault -- <cmd>` in terminal)."),
            );
        } else {
            for (idx, app) in snap.shield.apps.iter().enumerate() {
                let app_id = app.id.clone();
                let app_name = app.name.clone();
                let next_state = !app.shielded;
                shield_box = shield_box.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(16.))
                        .py(px(9.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.text_primary))
                                        .child(format!("{}  ·  {}", app.name, app.category)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(app.desktop_id.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id(("btn-shield-app", idx))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .bg(rgb(t.bg_raised))
                                .border_1()
                                .border_color(rgb(if app.shielded { t.accent_safe } else { t.border_strong }))
                                .hover(move |s| s.bg(rgb(bg_hover)))
                                .text_xs()
                                .text_color(rgb(if app.shielded { t.accent_safe } else { t.text_primary }))
                                .on_click(cx.listener(move |this, _, _, _| {
                                    let id_c = app_id.clone();
                                    let msg = if next_state {
                                        format!("Enabled Landlock Vault Shield for {app_name}")
                                    } else {
                                        format!("Disabled Landlock Vault Shield for {app_name}")
                                    };
                                    this.spawn_bg_action(msg, move |c| c.set_app_shield(&id_c, next_state));
                                }))
                                .child(if app.shielded { "Shielded ✓" } else { "Enable Shield" }),
                        ),
                );
            }
        }
        col = col.child(shield_box);

        // Section 5: Live Process <-> Network Attack Graph & Outbound Guard (eBPF/BTF Telemetry)
        let ng = &snap.netgraph;
        let is_enforcing = ng.enforcement_mode == "enforce";
        let mut net_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(if ng.flagged_connections > 0 { t.border_alert } else { t.border_subtle }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Live Process ↔ Network Attack Graph & Outbound Guard"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(format!(
                                        "{} active outbound sockets ({} flagged)  ·  sensor={}  ·  BTF={}  BPF-LSM={}",
                                        ng.total_connections,
                                        ng.flagged_connections,
                                        if ng.ebpf.active_sensor.is_empty() { "proc_net" } else { &ng.ebpf.active_sensor },
                                        if ng.ebpf.btf_available { "ready" } else { "off" },
                                        if ng.ebpf.bpf_lsm_enabled { "on" } else { "off" }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-net-mode")
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(if is_enforcing { t.accent_alert_btn } else { t.bg_raised }))
                            .border_1()
                            .border_color(rgb(if is_enforcing { t.accent_alert } else { t.border_strong }))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(if is_enforcing { ink_on_alert } else { t.text_primary }))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let next_mode = if is_enforcing { "monitor" } else { "enforce" };
                                this.spawn_bg_action(
                                    format!("Switched Outbound Guard to {next_mode} mode"),
                                    move |c| c.set_netgraph_policy(Some(next_mode), None, None),
                                );
                            }))
                            .child(if is_enforcing { "Mode: Enforce" } else { "Mode: Monitor" }),
                    ),
            );
        for (idx, conn) in ng.connections.iter().take(8).enumerate() {
            let comm_allow = conn.comm.clone();
            let comm_block = conn.comm.clone();
            net_box = net_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(if conn.risk_score >= 50 { t.accent_alert } else { t.text_primary }))
                            .child(format!(
                                "{}({}) ← {}({})  {} → {}:{}  [risk {} · {}]",
                                conn.comm,
                                conn.pid,
                                conn.parent_comm,
                                conn.ppid,
                                conn.proto,
                                conn.remote_addr,
                                conn.remote_port,
                                conn.risk_score,
                                conn.policy_action
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(("btn-net-allow", idx))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_raised))
                                    .border_1()
                                    .border_color(rgb(t.border_subtle))
                                    .hover(move |s| s.bg(rgb(bg_hover)))
                                    .text_xs()
                                    .text_color(rgb(t.accent_safe))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        let app = comm_allow.clone();
                                        this.spawn_bg_action(format!("Allowed outbound for {app}"), move |c| {
                                            c.set_netgraph_policy(None, Some(&app), Some("allow"))
                                        });
                                    }))
                                    .child("Allow"),
                            )
                            .child(
                                div()
                                    .id(("btn-net-block", idx))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_raised))
                                    .border_1()
                                    .border_color(rgb(t.border_subtle))
                                    .hover(move |s| s.bg(rgb(bg_hover)))
                                    .text_xs()
                                    .text_color(rgb(t.accent_alert))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        let app = comm_block.clone();
                                        this.spawn_bg_action(format!("Blocked outbound policy for {app}"), move |c| {
                                            c.set_netgraph_policy(None, Some(&app), Some("block"))
                                        });
                                    }))
                                    .child("Block"),
                            ),
                    ),
            );
        }
        col = col.child(net_box);

        // Section 6: Optional Local On-Device AI Threat Analyst Models (LFM2.5 / Qwen2.5-Coder)
        let mut ai_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .child("Optional On-Device AI Threat Analyst (Opt-In Offline GGUF)"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_secondary))
                            .child(format!(
                                "Explains confirmed detections in English/German (deterministic engines always own verdicts -> 0% FP)  ·  llama-cli={}",
                                if snap.ai_models.llama_cli_available { "detected" } else { "optional (or use Ollama)" }
                            )),
                    ),
            );
        for (idx, m) in snap.ai_models.models.iter().enumerate() {
            let mid = m.id.clone();
            let mname = m.name.clone();
            let installed = m.installed;
            ai_box = ai_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(9.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child(format!("{}  ({} MB · {})", m.name, m.size_mb, m.cpu_tok_s)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child(format!("{}  ·  {}  ·  {}", m.languages, m.license, m.summary)),
                            ),
                    )
                    .child(
                        div()
                            .id(("btn-ai-model", idx))
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_raised))
                            .border_1()
                            .border_color(rgb(if installed { t.accent_safe } else { t.border_strong }))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(if installed { t.accent_alert } else { t.text_primary }))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let id_c = mid.clone();
                                let action = if installed { "remove" } else { "download" };
                                let msg = if installed {
                                    format!("Removed optional AI model {mname}")
                                } else {
                                    format!("Started background download of {mname}...")
                                };
                                this.spawn_bg_action(msg, move |c| c.manage_ai_model(&id_c, action));
                            }))
                            .child(if installed { "Remove" } else { "Download (Optional)" }),
                    ),
            );
        }
        col = col.child(ai_box);

        let _ = bg_raised;
        col
    }

    fn render_quarantine(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total_bytes: u64 = snap.quarantine.iter().map(|q| q.size).sum();
        let mut col = div().flex().flex_col().gap(px(14.));

        // Summary line
        col = col.child(
            div()
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(if snap.quarantine.is_empty() {
                    "Isolated files are XOR-masked (SCQR format) inside a 0700 vault so they cannot execute.".to_string()
                } else {
                    format!(
                        "{} isolated item{}  ·  {} stored inert (XOR-masked SCQR)",
                        snap.quarantine.len(),
                        if snap.quarantine.len() == 1 { "" } else { "s" },
                        format_bytes(total_bytes)
                    )
                }),
        );

        // Layer 7B AI SOC Dossier panel (if requested for a quarantined item)
        if let Some((label, dossier)) = &self.soc_dossier {
            let sev_col = if dossier.severity == "high" {
                t.accent_alert
            } else {
                t.accent_warn
            };
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(16.))
                .py(px(13.))
                .rounded(px(8.))
                .bg(rgb(t.bg_surface))
                .border_1()
                .border_color(rgb(t.border_strong))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .child(icon(icons::SPARKLES, 15., sev_col))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text_primary))
                                        .child(format!(
                                            "AI SOC Threat Dossier — {label} [{}]",
                                            dossier.severity.to_uppercase()
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .id("btn-close-soc")
                                .cursor_pointer()
                                .px(px(6.))
                                .py(px(2.))
                                .text_xs()
                                .text_color(rgb(t.text_muted))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Ok(mut g) = this.shared.soc_dossier.lock() {
                                        *g = None;
                                    }
                                    this.soc_dossier = None;
                                    cx.notify();
                                }))
                                .child("Close"),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(dossier.summary.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_warn))
                        .child(format!("MITRE ATT&CK: {}", dossier.mitre_tactics.join(" · "))),
                );
            for rec in &dossier.recommendations {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_secondary))
                        .child(format!("• {rec}")),
                );
            }
            if let Some(llm) = &dossier.llm_analysis {
                panel = panel.child(
                    div()
                        .mt(px(4.))
                        .p(px(10.))
                        .rounded(px(6.))
                        .bg(rgb(t.bg_raised))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(format!(
                            "Local AI ({}): {llm}",
                            dossier.llm_model.as_deref().unwrap_or("LLM")
                        )),
                );
            }
            col = col.child(panel);
        }

        // Layer 7A Auto-YARA Vaccine synthesis receipt (if generated)
        if let Some(vac) = &self.vaccine {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(if vac.verified_zero_fp {
                        t.bg_safe_tint
                    } else {
                        t.bg_warn_tint
                    }))
                    .border_1()
                    .border_color(rgb(if vac.verified_zero_fp {
                        t.border_safe
                    } else {
                        t.border_warn
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t.text_primary))
                                    .child(format!(
                                        "Auto-YARA Vaccine {}  ·  {} rare anchors  ·  Zero-FP Gate: {} ({} clean binaries checked)",
                                        vac.rule_name,
                                        vac.anchors,
                                        if vac.verified_zero_fp { "PASSED" } else { "FAILED" },
                                        vac.clean_corpus_checked
                                    )),
                            )
                            .child(
                                div()
                                    .id("btn-close-vac")
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Ok(mut g) = this.shared.vaccine.lock() {
                                            *g = None;
                                        }
                                        this.vaccine = None;
                                        cx.notify();
                                    }))
                                    .child("Dismiss"),
                            ),
                    )
                    .when_some(vac.saved_path.clone(), |el, sp| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .child(format!("Saved & compiling into engine: {sp}")),
                        )
                    }),
            );
        }

        if snap.quarantine.is_empty() {
            return col.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .py(px(36.))
                    .px(px(20.))
                    .rounded(px(8.))
                    .bg(rgb(t.bg_surface))
                    .border_1()
                    .border_color(rgb(t.border_subtle))
                    .child(icon(icons::CHECK_CIRCLE, 24., t.accent_safe))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .child("Quarantine vault is empty"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .child("Any threat caught by real-time watch or on-demand scans will be isolated here."),
                    ),
            );
        }

        let mut list = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        for (idx, q) in snap.quarantine.iter().enumerate() {
            list = list.child(self.render_quarantine_row(idx, q, t, cx));
        }

        col.child(list)
    }

    fn render_quarantine_row(
        &self,
        idx: usize,
        q: &QuarantineEntry,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id_restore = q.id.clone();
        let id_confirm = q.id.clone();
        let id_arm = q.id.clone();
        let id_soc = q.id.clone();
        let id_vac = q.id.clone();
        let id_det = q.id.clone();
        let fname_soc = q.filename.clone();
        let confirming = self.pending_delete.as_deref() == Some(q.id.as_str());
        let sigs = if q.matches.is_empty() {
            q.verdict.clone()
        } else {
            q.matches.join(", ")
        };
        let bg_hover = t.bg_hover;
        let accent_alert_btn = t.accent_alert_btn;
        let accent_alert_btn_hover = t.accent_alert_btn_hover;
        let ink_on_alert = t.ink_on_alert;

        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(16.))
            .py(px(14.));
        if idx > 0 {
            row = row.border_t_1().border_color(rgb(t.border_subtle));
        }

        let actions = if confirming {
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id(SharedString::from(format!("confirm-del-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(accent_alert_btn))
                        .hover(move |s| s.bg(rgb(accent_alert_btn_hover)))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(ink_on_alert))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id_confirm.clone();
                            this.pending_delete = None;
                            this.spawn_bg_action(
                                "Permanently deleted quarantined file".into(),
                                move |c| c.delete_quarantine(&id),
                            );
                            cx.notify();
                        }))
                        .child(icon(icons::TRASH, 12., ink_on_alert))
                        .child("Confirm delete"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("cancel-del-{idx}")))
                        .px(px(9.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_secondary))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending_delete = None;
                            cx.notify();
                        }))
                        .child("Cancel"),
                )
        } else {
            div()
                .flex_shrink_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id(SharedString::from(format!("soc-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_soc.clone();
                            let label = fname_soc.clone();
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            std::thread::spawn(move || match client.analyze_soc_quarantine(&id) {
                                Ok(d) => shared.set_soc_dossier(label, d),
                                Err(e) => shared.set_banner(false, format!("SOC dossier failed: {e:#}")),
                            });
                        }))
                        .child(icon(icons::SPARKLES, 12., t.accent_safe))
                        .child("AI SOC"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("vac-{idx}")))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_vac.clone();
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            shared.set_banner(true, "Synthesizing & Zero-FP verifying Auto-YARA vaccine...".into());
                            std::thread::spawn(move || {
                                match client.synthesize_vaccine_quarantine(&id) {
                                    Ok(v) => {
                                        let ok = v.verified_zero_fp;
                                        let name = v.rule_name.clone();
                                        shared.set_vaccine(v);
                                        shared.set_banner(
                                            ok,
                                            if ok {
                                                format!("Created verified Zero-FP vaccine {name}")
                                            } else {
                                                format!("Vaccine {name} rejected by Zero-FP gate")
                                            },
                                        );
                                    }
                                    Err(e) => shared.set_banner(false, format!("Vaccination failed: {e:#}")),
                                }
                                shared.refresh(&client);
                            });
                        }))
                        .child("Vaccinate"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("detq-{idx}")))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id_det.clone();
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            shared.set_banner(true, "Detonating quarantined sample inside networkless micro-sandbox...".into());
                            std::thread::spawn(move || {
                                match client.detonate_quarantine(&id, 500) {
                                    Ok(rep) => {
                                        let ok = rep.verdict == "clean";
                                        let msg = format!(
                                            "Detonation verdict: {} (score {}, {} ms)",
                                            rep.verdict.to_uppercase(),
                                            rep.score,
                                            rep.elapsed_ms
                                        );
                                        shared.set_detonation(rep);
                                        shared.set_banner(ok, msg);
                                    }
                                    Err(e) => shared.set_banner(false, format!("Detonation failed: {e:#}")),
                                }
                                shared.refresh(&client);
                            });
                            this.tab = Tab::Immune;
                            cx.notify();
                        }))
                        .child("Detonate"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("restore-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_restore.clone();
                            this.spawn_bg_action(
                                "Restored file from quarantine".into(),
                                move |c| c.restore_quarantine(&id),
                            );
                        }))
                        .child(icon(icons::ROTATE_CCW, 12., t.text_secondary))
                        .child("Restore"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("delete-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_alert_tint))
                        .border_1()
                        .border_color(rgb(t.border_alert))
                        .hover(move |s| {
                            s.bg(rgb(accent_alert_btn)).text_color(rgb(ink_on_alert))
                        })
                        .text_xs()
                        .text_color(rgb(t.accent_alert))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pending_delete = Some(id_arm.clone());
                            cx.notify();
                        }))
                        .child(icon(icons::TRASH, 12., t.accent_alert))
                        .child("Delete"),
                )
        };

        row.child(
            div()
                .min_w(px(230.))
                .flex_1()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    div()
                        .flex_shrink_0()
                        .mt(px(2.))
                        .child(icon(icons::SHIELD_ALERT, 16., t.accent_alert)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.accent_alert))
                                        .child(sigs),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(t.text_muted))
                                        .child(format_relative_time(q.quarantined_at)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_primary))
                                .child(q.original_path.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_muted))
                                .child(format!(
                                    "{}  ·  {}  ·  blake3 {}",
                                    q.detected_type,
                                    format_bytes(q.size),
                                    &q.blake3[..q.blake3.len().min(16)]
                                )),
                        ),
                ),
        )
        .child(actions)
    }

    fn event_matches_filter(ev: &AgentEvent, f: ActivityFilter) -> bool {
        match f {
            ActivityFilter::All => true,
            ActivityFilter::Threats => matches!(
                ev.kind.as_str(),
                "detection" | "restored" | "canary_trip" | "ransomware_burst" | "edr_alert" | "detonation"
            ),
            ActivityFilter::Scans => matches!(ev.kind.as_str(), "scan_complete" | "scan_progress"),
            ActivityFilter::Updates => matches!(ev.kind.as_str(), "update_complete" | "vaccine_created" | "timemachine_rollback"),
        }
    }

    fn filter_pill(
        &self,
        id: &'static str,
        label: &str,
        count: usize,
        filter: ActivityFilter,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.activity_filter == filter;
        let bg_surface = t.bg_surface;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(5.))
            .cursor_pointer()
            .bg(rgb(if active { t.bg_raised } else { t.bg_canvas }))
            .border_1()
            .border_color(rgb(if active {
                t.border_strong
            } else {
                t.border_subtle
            }))
            .hover(move |s| s.bg(rgb(bg_surface)))
            .text_xs()
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(rgb(if active {
                t.text_primary
            } else {
                t.text_secondary
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.activity_filter = filter;
                cx.notify();
            }))
            .child(label.to_string())
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child(count.to_string()),
            )
    }

    fn render_activity(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let n_all = snap.events.len();
        let n_threats = snap
            .events
            .iter()
            .filter(|e| Self::event_matches_filter(e, ActivityFilter::Threats))
            .count();
        let n_scans = snap
            .events
            .iter()
            .filter(|e| Self::event_matches_filter(e, ActivityFilter::Scans))
            .count();
        let n_updates = snap
            .events
            .iter()
            .filter(|e| Self::event_matches_filter(e, ActivityFilter::Updates))
            .count();

        let filtered: Vec<&AgentEvent> = snap
            .events
            .iter()
            .filter(|e| Self::event_matches_filter(e, self.activity_filter))
            .take(80)
            .collect();

        let col = div().flex().flex_col().gap(px(12.)).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(self.filter_pill("flt-all", "All", n_all, ActivityFilter::All, t, cx))
                .child(self.filter_pill(
                    "flt-threats",
                    "Threats",
                    n_threats,
                    ActivityFilter::Threats,
                    t,
                    cx,
                ))
                .child(self.filter_pill(
                    "flt-scans",
                    "Scans",
                    n_scans,
                    ActivityFilter::Scans,
                    t,
                    cx,
                ))
                .child(self.filter_pill(
                    "flt-updates",
                    "Updates",
                    n_updates,
                    ActivityFilter::Updates,
                    t,
                    cx,
                )),
        );

        if filtered.is_empty() {
            return col.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .py(px(36.))
                    .px(px(20.))
                    .rounded(px(8.))
                    .bg(rgb(t.bg_surface))
                    .border_1()
                    .border_color(rgb(t.border_subtle))
                    .child(icon(icons::ACTIVITY, 22., t.text_muted))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .child("No matching events"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .child("Detections, completed scans, and signature reloads stream here in real time."),
                    ),
            );
        }

        let mut list = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        for (idx, ev) in filtered.into_iter().enumerate() {
            list = list.child(Self::render_event_row(idx, ev, t));
        }
        col.child(list)
    }

    fn render_event_row(idx: usize, ev: &AgentEvent, t: &Theme) -> impl IntoElement {
        let (svg_data, color, summary, tag) = match ev.kind.as_str() {
            "detection" => {
                let verb = if ev.quarantine_id.is_some() {
                    "Quarantined"
                } else {
                    "Detected"
                };
                let ml_note = match (&ev.ml_model, ev.ml_score) {
                    (Some(m), Some(sc)) => format!(" (AI {:.1}% {m})", sc * 100.0),
                    _ => String::new(),
                };
                (
                    icons::SHIELD_ALERT,
                    t.accent_alert,
                    format!(
                        "{verb} {}{ml_note} in {}",
                        ev.matches.join(", "),
                        ev.path.as_deref().unwrap_or("unknown")
                    ),
                    ev.source.as_deref().unwrap_or("realtime"),
                )
            }
            "restored" => (
                icons::ROTATE_CCW,
                t.accent_warn,
                format!("Restored {}", ev.path.as_deref().unwrap_or("")),
                "vault",
            ),
            "scan_complete" => {
                let n = ev.scanned.unwrap_or(0);
                (
                    icons::CHECK_CIRCLE,
                    t.accent_safe,
                    format!(
                        "Scanned {} file{}, {} found ({})",
                        format_count(n),
                        if n == 1 { "" } else { "s" },
                        ev.found.unwrap_or(0),
                        ev.path.as_deref().unwrap_or("")
                    ),
                    "scan",
                )
            }
            "update_complete" => {
                let ok = ev.ok.unwrap_or(false);
                (
                    icons::REFRESH,
                    if ok { t.accent_safe } else { t.accent_alert },
                    if ok {
                        "Signature feeds updated and reloaded".to_string()
                    } else {
                        format!(
                            "Feed update failed: {}",
                            ev.error.as_deref().unwrap_or("")
                        )
                    },
                    "feeds",
                )
            }
            "canary_trip" => (
                icons::SHIELD_ALERT,
                t.accent_alert,
                format!(
                    "IMMUNE TRAP TRIPPED at {}",
                    ev.path.as_deref().unwrap_or("trap")
                ),
                "canary",
            ),
            "ransomware_burst" => (
                icons::SHIELD_ALERT,
                t.accent_alert,
                "Ransomware mass high-entropy overwrite burst detected".to_string(),
                "timemachine",
            ),
            "timemachine_rollback" => (
                icons::ROTATE_CCW,
                t.accent_safe,
                format!(
                    "Time-Machine restored {} clean file(s)",
                    ev.restored.unwrap_or(0)
                ),
                "timemachine",
            ),
            "edr_alert" => (
                icons::RADAR,
                t.accent_warn,
                format!(
                    "EDR PID {} ({}) score {}: {}",
                    ev.pid.unwrap_or(0),
                    ev.comm.as_deref().unwrap_or("proc"),
                    ev.score.unwrap_or(0),
                    ev.signals.join(", ")
                ),
                "edr",
            ),
            "detonation" => (
                icons::CPU,
                if ev.verdict.as_deref() == Some("clean") {
                    t.accent_safe
                } else {
                    t.accent_alert
                },
                format!(
                    "Micro-sandbox {}: {} (score {})",
                    ev.verdict.as_deref().unwrap_or("done"),
                    ev.path.as_deref().unwrap_or(""),
                    ev.score.unwrap_or(0)
                ),
                "sandbox",
            ),
            "vaccine_created" => (
                icons::SPARKLES,
                t.accent_safe,
                format!(
                    "Synthesized Auto-YARA vaccine {}",
                    ev.rule_name.as_deref().unwrap_or("")
                ),
                "vaccine",
            ),
            other => (
                icons::ACTIVITY,
                t.text_muted,
                format!("Event: {other}"),
                other,
            ),
        };

        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.));
        if idx > 0 {
            row = row.border_t_1().border_color(rgb(t.border_subtle));
        }

        row.child(
            div()
                .min_w(px(220.))
                .flex_1()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(div().flex_shrink_0().mt(px(2.)).child(icon(svg_data, 15., color)))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(summary),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(rgb(t.bg_raised))
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(tag.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(format_relative_time(ev.timestamp)),
                ),
        )
    }

    fn mode_segment_button(
        &self,
        id: &'static str,
        label: &'static str,
        mode: ColorMode,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.prefs.color_mode == mode;
        let bg_hover = t.bg_hover;
        div()
            .id(id)
            .px(px(11.))
            .py(px(5.))
            .rounded(px(5.))
            .cursor_pointer()
            .bg(rgb(if active { t.bg_raised } else { t.chip_bg }))
            .border_1()
            .border_color(rgb(if active {
                t.accent_safe
            } else {
                t.border_subtle
            }))
            .hover(move |s| s.bg(rgb(bg_hover)))
            .text_xs()
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(rgb(if active {
                t.text_primary
            } else {
                t.text_secondary
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.set_color_mode(mode, cx)))
            .child(label)
    }

    fn dark_variant_button(
        &self,
        id: &'static str,
        label: &'static str,
        swatch_hex: u32,
        variant: DarkVariant,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.prefs.dark_variant == variant;
        let bg_hover = t.bg_hover;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(5.))
            .cursor_pointer()
            .bg(rgb(if active { t.bg_raised } else { t.chip_bg }))
            .border_1()
            .border_color(rgb(if active {
                t.accent_safe
            } else {
                t.border_subtle
            }))
            .hover(move |s| s.bg(rgb(bg_hover)))
            .text_xs()
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(rgb(if active {
                t.text_primary
            } else {
                t.text_secondary
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.set_dark_variant(variant, cx)))
            .child(
                div()
                    .w(px(10.))
                    .h(px(10.))
                    .rounded(px(5.))
                    .bg(rgb(swatch_hex))
                    .border_1()
                    .border_color(rgb(t.border_strong)),
            )
            .child(label)
    }

    fn render_protection(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur_auto_q = snap.config.auto_quarantine;
        let cur_strict = snap.config.policy_strict;
        let cur_ml = snap.config.ml_enabled;
        let cur_traps = snap.config.immune_traps_enabled;
        let cur_tm = snap.config.timemachine_enabled;
        let cur_edr = snap.config.edr_enabled;
        let ml_loaded = snap.status.ml_loaded;
        let ml_model_count = snap.status.ml_models.len();
        let cur_feeds = &snap.config.feeds;
        let active_feed_count = FEED_CATALOG
            .iter()
            .filter(|item| cur_feeds.iter().any(|f| f.eq_ignore_ascii_case(item.id)))
            .count();
        let bg_raised = t.bg_raised;

        // Section 1: Engine Policy & Alerts (single clean hairline-divided table)
        let policy_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Automatic quarantine"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Isolate detected threats immediately as inert XOR-masked blobs."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-auto-q", cur_auto_q, t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let next_auto = !cur_auto_q;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.auto_quarantine = next_auto;
                                        s.status.auto_quarantine = next_auto;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    "Updated automatic quarantine setting".into(),
                                    move |c| c.patch_policy(next_auto, cur_strict),
                                );
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Strict content policy"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Flag VBA macros, PDF JavaScript, suspicious .lnk shortcuts, SVG scripts, and polyglots."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-strict", cur_strict, t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let next_strict = !cur_strict;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.policy_strict = next_strict;
                                        s.status.policy_strict = next_strict;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    "Updated strict content policy".into(),
                                    move |c| c.patch_policy(cur_auto_q, next_strict),
                                );
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Desktop notifications"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Show desktop alerts when a threat is detected or quarantined (even when the console is closed)."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-desktop-notif", self.prefs.notifications, t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_desktop_notifications(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t.text_primary))
                                            .child("AI zero-day detection"),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.))
                                            .py(px(1.))
                                            .rounded(px(4.))
                                            .bg(rgb(if ml_loaded && cur_ml {
                                                t.bg_safe_tint
                                            } else {
                                                t.chip_bg
                                            }))
                                            .border_1()
                                            .border_color(rgb(if ml_loaded && cur_ml {
                                                t.border_safe
                                            } else {
                                                t.border_subtle
                                            }))
                                            .text_xs()
                                            .text_color(rgb(if ml_loaded && cur_ml {
                                                t.accent_safe
                                            } else {
                                                t.text_muted
                                            }))
                                            .child(if !cur_ml {
                                                "Off".to_string()
                                            } else if ml_loaded {
                                                format!("{ml_model_count} specialists active")
                                            } else {
                                                "Run feed update to download".to_string()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("7-specialist pure-Rust GBDT engine (Win32, Win64, .NET, ELF, PDF, APK + built-in Script ML) with Recursive Unpack-Then-Score & Stage-2 Gray-Zone."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-ml-zeroday", cur_ml, t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let next_ml = !cur_ml;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.ml_enabled = next_ml;
                                        s.status.ml_enabled = next_ml;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    if next_ml {
                                        "Enabled AI zero-day detection".into()
                                    } else {
                                        "Disabled AI zero-day detection".into()
                                    },
                                    move |c| c.patch_ml_enabled(next_ml),
                                );
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Active Immune Traps (Canaries & Honey-Credentials)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Plant zero-FP ransomware canaries and decoy SSH/AWS/wallet credentials with instant SIGSTOP freeze."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-immune-traps", cur_traps, t).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let next = !cur_traps;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.immune_traps_enabled = next;
                                        s.status.immune_traps_enabled = next;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    "Updated Active Immune Traps setting".into(),
                                    move |c| c.patch_immune_toggles(next, cur_tm, cur_edr),
                                );
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Ransomware Time-Machine"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Bounded BLAKE3 clean document ring buffer with mass-encryption detection & instant atomic rollback."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-timemachine", cur_tm, t).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let next = !cur_tm;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.timemachine_enabled = next;
                                        s.status.timemachine_enabled = next;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    "Updated Ransomware Time-Machine setting".into(),
                                    move |c| c.patch_immune_toggles(cur_traps, next, cur_edr),
                                );
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Behavioral EDR Monitor"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Continuously audits /proc process trees for fileless memfd payloads, reverse shells, and credential theft."),
                            ),
                    )
                    .child(
                        Self::toggle_switch("toggle-edr", cur_edr, t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let next = !cur_edr;
                                this.apply_optimistic(
                                    |s| {
                                        s.config.edr_enabled = next;
                                        s.status.edr_enabled = next;
                                    },
                                    cx,
                                );
                                this.spawn_bg_action(
                                    "Updated Behavioral EDR Monitor setting".into(),
                                    move |c| c.patch_immune_toggles(cur_traps, cur_tm, next),
                                );
                            },
                        )),
                    ),
            );

        // Section 2: Appearance (Color mode + Dark palette toggle)
        let appearance_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(13.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Color mode"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Choose Dark, Daylight Light, or follow your desktop appearance."),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(self.mode_segment_button(
                                "mode-dark",
                                "Dark",
                                ColorMode::Dark,
                                t,
                                cx,
                            ))
                            .child(self.mode_segment_button(
                                "mode-light",
                                "Light",
                                ColorMode::Light,
                                t,
                                cx,
                            ))
                            .child(self.mode_segment_button(
                                "mode-system",
                                "System",
                                ColorMode::System,
                                t,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(13.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.text_primary))
                                    .child("Dark theme"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Elevated Slate (default) or neutral Native Graphite matching GNOME/KDE dark."),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(self.dark_variant_button(
                                "dark-slate",
                                "Elevated Slate",
                                theme::SLATE.bg_surface,
                                DarkVariant::Slate,
                                t,
                                cx,
                            ))
                            .child(self.dark_variant_button(
                                "dark-graphite",
                                "Native Graphite",
                                theme::GRAPHITE.bg_surface,
                                DarkVariant::Graphite,
                                t,
                                cx,
                            )),
                    ),
            );

        // Section 3: Threat-Intelligence Feeds (hairline-divided table — zero nested cards)
        let mut feeds_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        for (idx, item) in FEED_CATALOG.iter().enumerate() {
            let enabled = cur_feeds.iter().any(|f| f.eq_ignore_ascii_case(item.id));
            let feed_id = item.id;
            let feed_name = item.name;
            let live_status = snap
                .status
                .feed_status
                .iter()
                .find(|fs| fs.id.eq_ignore_ascii_case(item.id));

            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .hover(move |s| s.bg(rgb(bg_raised)));
            if idx > 0 {
                row = row.border_t_1().border_color(rgb(t.border_subtle));
            }

            let mut title_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(t.text_primary))
                        .child(item.name),
                )
                .child(
                    div()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(rgb(t.chip_bg))
                        .border_1()
                        .border_color(rgb(t.border_subtle))
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(item.license),
                );

            if let Some(fs) = live_status {
                if fs.verified {
                    let vlabel = fs
                        .verification
                        .as_deref()
                        .map(|v| format!("{} verified", v.to_ascii_uppercase()))
                        .unwrap_or_else(|| "Verified".into());
                    title_row = title_row.child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(rgb(t.bg_safe_tint))
                            .border_1()
                            .border_color(rgb(t.border_safe))
                            .text_xs()
                            .text_color(rgb(t.accent_safe))
                            .child(vlabel),
                    );
                } else if matches!(fs.status.as_str(), "missing_dependency" | "error") {
                    let wlabel = fs
                        .detail
                        .clone()
                        .unwrap_or_else(|| fs.status.replace('_', " "));
                    title_row = title_row.child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(rgb(t.bg_warn_tint))
                            .border_1()
                            .border_color(rgb(t.border_warn))
                            .text_xs()
                            .text_color(rgb(t.accent_warn))
                            .child(wlabel),
                    );
                }
            }

            feeds_table = feeds_table.child(
                row.child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(title_row)
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_muted))
                                .child(item.summary),
                        ),
                )
                .child(
                    Self::toggle_switch(format!("toggle-feed-{idx}"), enabled, t).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let mut next = this.snap.config.feeds.clone();
                            if enabled {
                                next.retain(|f| !f.eq_ignore_ascii_case(feed_id));
                            } else {
                                next.push(feed_id.to_string());
                            }
                            let optimistic = next.clone();
                            this.apply_optimistic(|s| s.config.feeds = optimistic, cx);
                            let action = if enabled { "Disabled" } else { "Enabled" };
                            this.spawn_bg_action(
                                format!("{action} {feed_name} — click Update now to recompile"),
                                move |c| c.patch_feeds(&next),
                            );
                        }),
                    ),
                ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .child("Engine policy"),
                    )
                    .child(policy_table),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .child("Appearance"),
                    )
                    .child(appearance_table),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t.text_primary))
                                            .child("Threat-intelligence feeds"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(t.text_muted))
                                            .child(format!(
                                                "{active_feed_count} of {} active",
                                                FEED_CATALOG.len()
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-feeds-update-inline")
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.bg_surface))
                                    .border_1()
                                    .border_color(rgb(t.btn_sec_border))
                                    .hover(move |s| s.bg(rgb(bg_raised)))
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.spawn_bg_action(
                                            "Started signature feed update & recompile".into(),
                                            |c| c.trigger_update(),
                                        );
                                    }))
                                    .child(icon(icons::REFRESH, 12., t.accent_safe))
                                    .child(if snap.status.updating {
                                        "Updating..."
                                    } else {
                                        "Update now"
                                    }),
                            ),
                    )
                    .child(feeds_table),
            )
    }
}

fn default_button_layout() -> WindowButtonLayout {
    WindowButtonLayout {
        left: [None; MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

fn resize_edge(
    pos: Point<Pixels>,
    shadow_size: Pixels,
    window_size: Size<Pixels>,
    tiling: Tiling,
) -> Option<ResizeEdge> {
    let bounds = Bounds::new(Point::default(), window_size).inset(shadow_size * 1.5);
    if bounds.contains(&pos) {
        return None;
    }

    let corner_size = size(shadow_size * 1.5, shadow_size * 1.5);
    let top_left = Bounds::new(point(px(0.), px(0.)), corner_size);
    if !tiling.top && !tiling.left && top_left.contains(&pos) {
        return Some(ResizeEdge::TopLeft);
    }

    let top_right = Bounds::new(
        point(window_size.width - corner_size.width, px(0.)),
        corner_size,
    );
    if !tiling.top && !tiling.right && top_right.contains(&pos) {
        return Some(ResizeEdge::TopRight);
    }

    let bottom_left = Bounds::new(
        point(px(0.), window_size.height - corner_size.height),
        corner_size,
    );
    if !tiling.bottom && !tiling.left && bottom_left.contains(&pos) {
        return Some(ResizeEdge::BottomLeft);
    }

    let bottom_right = Bounds::new(
        point(
            window_size.width - corner_size.width,
            window_size.height - corner_size.height,
        ),
        corner_size,
    );
    if !tiling.bottom && !tiling.right && bottom_right.contains(&pos) {
        return Some(ResizeEdge::BottomRight);
    }

    if !tiling.top && pos.y < shadow_size {
        Some(ResizeEdge::Top)
    } else if !tiling.bottom && pos.y > window_size.height - shadow_size {
        Some(ResizeEdge::Bottom)
    } else if !tiling.left && pos.x < shadow_size {
        Some(ResizeEdge::Left)
    } else if !tiling.right && pos.x > window_size.width - shadow_size {
        Some(ResizeEdge::Right)
    } else {
        None
    }
}

fn render_window_controls(
    side_id: &'static str,
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    window: &Window,
    t: &Theme,
) -> AnyElement {
    let supported = window.window_controls();
    let is_maximized = window.is_maximized();
    let is_minimizable = window.is_minimizable();
    let is_resizable = window.is_resizable();
    let bg_close_hover = t.bg_close_hover;
    let bg_raised = t.bg_raised;
    let text_primary = t.text_primary;
    let text_secondary = t.text_secondary;

    let items: Vec<AnyElement> = buttons
        .iter()
        .filter_map(|b| *b)
        .filter(|b| match b {
            WindowButton::Minimize => supported.minimize && is_minimizable,
            WindowButton::Maximize => supported.maximize && is_resizable,
            WindowButton::Close => true,
        })
        .map(|button| {
            let (id, svg_data, is_close) = match button {
                WindowButton::Minimize => ("win-btn-minimize", icons::WIN_MINIMIZE, false),
                WindowButton::Maximize => (
                    "win-btn-maximize",
                    if is_maximized {
                        icons::WIN_RESTORE
                    } else {
                        icons::WIN_MAXIMIZE
                    },
                    false,
                ),
                WindowButton::Close => ("win-btn-close", icons::CLOSE, true),
            };
            div()
                .id(id)
                .w(px(26.))
                .h(px(24.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| {
                    if is_close {
                        s.bg(rgb(bg_close_hover))
                    } else {
                        s.bg(rgb(bg_raised))
                    }
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_mouse_move(|_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    match button {
                        WindowButton::Minimize => window.minimize_window(),
                        WindowButton::Maximize => window.zoom_window(),
                        WindowButton::Close => window.remove_window(),
                    }
                })
                .child(icon(
                    svg_data,
                    12.,
                    if is_close {
                        text_primary
                    } else {
                        text_secondary
                    },
                ))
                .into_any_element()
        })
        .collect();

    div()
        .id(side_id)
        .flex()
        .items_center()
        .gap(px(4.))
        .when(!items.is_empty(), |el| {
            el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .children(items)
        })
        .into_any_element()
}

impl ScourApp {
    fn render_titlebar(
        &self,
        window: &Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = window.is_window_active();
        let bg = if active {
            t.bg_rail
        } else {
            t.bg_titlebar_inactive
        };
        let supported = window.window_controls();
        let layout = cx.button_layout().unwrap_or_else(default_button_layout);

        div()
            .id("csd-titlebar")
            .window_control_area(WindowControlArea::Drag)
            .w_full()
            .h(TITLEBAR_HEIGHT)
            .flex_shrink_0()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.))
            .bg(rgb(bg))
            .border_b_1()
            .border_color(rgb(t.border_subtle))
            .on_mouse_down_out(cx.listener(|this, _, _, _| {
                this.should_move = false;
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.should_move = false;
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.should_move = true;
                }),
            )
            .on_mouse_move(cx.listener(|this, _, window, _| {
                if this.should_move {
                    this.should_move = false;
                    window.start_window_move();
                }
            }))
            .when(supported.maximize && window.is_resizable(), |el| {
                el.on_click(|ev, window, _| {
                    if ev.click_count() == 2 {
                        window.zoom_window();
                    }
                })
            })
            .when(supported.window_menu, |el| {
                el.on_mouse_down(MouseButton::Right, |ev, window, _| {
                    window.show_window_menu(ev.position);
                })
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if active {
                                t.text_secondary
                            } else {
                                t.text_muted
                            }))
                            .child(icon(
                                icons::BRAND_MARK,
                                14.,
                                if active {
                                    t.text_primary
                                } else {
                                    t.text_muted
                                },
                            ))
                            .child("scour"),
                    ),
            )
            .child(render_window_controls(
                "win-controls-left",
                layout.left,
                window,
                t,
            ))
            .child(render_window_controls(
                "win-controls-right",
                layout.right,
                window,
                t,
            ))
    }
}

impl Render for ScourApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::resolve(&self.prefs, window.appearance());
        let snap = Arc::clone(&self.snap);
        let banner = self.banner.clone();
        let heading = match self.tab {
            Tab::Overview => "Overview",
            Tab::Immune => "Autonomous Immune System & EDR",
            Tab::Quarantine => "Quarantine vault",
            Tab::Activity => "Activity",
            Tab::Protection => "Protection & settings",
        };
        let bg_raised = t.bg_raised;
        let border_strong = t.border_strong;
        let text_primary = t.text_primary;

        let mut main_col = div()
            .id("main-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .flex()
            .flex_col()
            .gap(px(18.))
            .px(px(26.))
            .py(px(22.))
            .bg(rgb(t.bg_canvas))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t.text_primary))
                            .child(heading),
                    )
                    .child(
                        div()
                            .id("btn-refresh")
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_surface))
                            .border_1()
                            .border_color(rgb(t.btn_sec_border))
                            .hover(move |s| {
                                s.bg(rgb(bg_raised))
                                    .border_color(rgb(border_strong))
                                    .text_color(rgb(text_primary))
                            })
                            .text_xs()
                            .text_color(rgb(t.text_secondary))
                            .on_click(cx.listener(|this, _, _, _| {
                                let client = this.client.clone();
                                let shared = this.shared.clone();
                                std::thread::spawn(move || shared.refresh(&client));
                            }))
                            .child(icon(icons::REFRESH, 12., t.text_muted))
                            .child("Refresh"),
                    ),
            );

        if let Some((ok, msg)) = banner {
            main_col = main_col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(if ok { t.bg_safe_tint } else { t.bg_alert_tint }))
                    .border_1()
                    .border_color(rgb(if ok {
                        t.border_safe
                    } else {
                        t.border_alert
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon(
                                if ok {
                                    icons::CHECK_CIRCLE
                                } else {
                                    icons::SHIELD_ALERT
                                },
                                14.,
                                if ok { t.accent_safe } else { t.accent_alert },
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(rgb(t.text_primary))
                                    .child(msg),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-dismiss-banner")
                            .flex_shrink_0()
                            .p(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(bg_raised)))
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_banner(cx)))
                            .child(icon(icons::CLOSE, 12., t.text_muted)),
                    ),
            );
        }

        main_col = match self.tab {
            Tab::Overview => main_col.child(self.render_overview(&snap, t, cx)),
            Tab::Immune => main_col.child(self.render_immune(&snap, t, cx)),
            Tab::Quarantine => main_col.child(self.render_quarantine(&snap, t, cx)),
            Tab::Activity => main_col.child(self.render_activity(&snap, t, cx)),
            Tab::Protection => main_col.child(self.render_protection(&snap, t, cx)),
        };

        let app_body = div()
            .id("scour-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .flex()
            .bg(rgb(t.bg_canvas))
            .text_color(rgb(t.text_primary))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_dropped_paths(paths, cx);
            }))
            .child(self.render_sidebar(&snap, t, cx))
            .child(main_col);

        let decorations = window.window_decorations();
        let is_resizable = window.is_resizable();

        match decorations {
            Decorations::Server => {
                window.set_client_inset(px(0.0));
                window.set_client_corner_radii(Corners::default());
                div()
                    .id("window-backdrop")
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(app_body)
            }
            Decorations::Client { tiling } => {
                let corner_radii = Corners {
                    top_left: if !tiling.top && !tiling.left {
                        CSD_ROUNDING
                    } else {
                        px(0.0)
                    },
                    top_right: if !tiling.top && !tiling.right {
                        CSD_ROUNDING
                    } else {
                        px(0.0)
                    },
                    bottom_left: if !tiling.bottom && !tiling.left {
                        CSD_ROUNDING
                    } else {
                        px(0.0)
                    },
                    bottom_right: if !tiling.bottom && !tiling.right {
                        CSD_ROUNDING
                    } else {
                        px(0.0)
                    },
                };
                window.set_client_inset(CSD_SHADOW);
                window.set_client_corner_radii(corner_radii);

                let active = window.is_window_active();
                let show_titlebar = !window.is_fullscreen();

                let inner = div()
                    .cursor(CursorStyle::Arrow)
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .bg(rgb(t.bg_canvas))
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if this.resize_edge.take().is_some() {
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }))
                    .rounded_tl(corner_radii.top_left)
                    .rounded_tr(corner_radii.top_right)
                    .rounded_bl(corner_radii.bottom_left)
                    .rounded_br(corner_radii.bottom_right)
                    .border_color(rgb(if active {
                        t.border_strong
                    } else {
                        t.border_subtle
                    }))
                    .when(!tiling.top, |el| el.border_t(CSD_BORDER))
                    .when(!tiling.bottom, |el| el.border_b(CSD_BORDER))
                    .when(!tiling.left, |el| el.border_l(CSD_BORDER))
                    .when(!tiling.right, |el| el.border_r(CSD_BORDER))
                    .when(!tiling.is_tiled(), |el| {
                        el.shadow(vec![
                            BoxShadow::new(
                                px(0.),
                                px(2.),
                                Hsla {
                                    h: 0.,
                                    s: 0.,
                                    l: 0.,
                                    a: t.window_shadow_alpha,
                                },
                            )
                            .blur_radius(CSD_SHADOW / 2.),
                        ])
                    })
                    .when(show_titlebar, |el| {
                        el.child(self.render_titlebar(window, t, cx))
                    })
                    .child(app_body);

                div()
                    .id("window-backdrop")
                    .size_full()
                    .bg(transparent_black())
                    .rounded_tl(corner_radii.top_left)
                    .rounded_tr(corner_radii.top_right)
                    .rounded_bl(corner_radii.bottom_left)
                    .rounded_br(corner_radii.bottom_right)
                    .when(!tiling.top, |el| el.pt(CSD_SHADOW))
                    .when(!tiling.bottom, |el| el.pb(CSD_SHADOW))
                    .when(!tiling.left, |el| el.pl(CSD_SHADOW))
                    .when(!tiling.right, |el| el.pr(CSD_SHADOW))
                    .when(is_resizable, |el| {
                        el.on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, window, cx| {
                            let next = resize_edge(
                                ev.position,
                                CSD_SHADOW,
                                window.viewport_size(),
                                tiling,
                            );
                            if next != this.resize_edge {
                                this.resize_edge = next;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(MouseButton::Left, move |ev, window, _| {
                            if let Some(edge) = resize_edge(
                                ev.position,
                                CSD_SHADOW,
                                window.viewport_size(),
                                tiling,
                            ) {
                                window.start_window_resize(edge);
                            }
                        })
                    })
                    .child(inner)
                    .when(is_resizable, |el| {
                        el.child(
                            canvas(
                                |_bounds, window, _| {
                                    window.insert_hitbox(
                                        Bounds::new(point(px(0.0), px(0.0)), window.viewport_size()),
                                        HitboxBehavior::Normal,
                                    )
                                },
                                move |_bounds, hitbox, window, _| {
                                    let mouse = window.mouse_position();
                                    let Some(edge) = resize_edge(
                                        mouse,
                                        CSD_SHADOW,
                                        window.viewport_size(),
                                        tiling,
                                    ) else {
                                        return;
                                    };
                                    window.set_cursor_style(
                                        match edge {
                                            ResizeEdge::Top | ResizeEdge::Bottom => {
                                                CursorStyle::ResizeUpDown
                                            }
                                            ResizeEdge::Left | ResizeEdge::Right => {
                                                CursorStyle::ResizeLeftRight
                                            }
                                            ResizeEdge::TopLeft | ResizeEdge::BottomRight => {
                                                CursorStyle::ResizeUpLeftDownRight
                                            }
                                            ResizeEdge::TopRight | ResizeEdge::BottomLeft => {
                                                CursorStyle::ResizeUpRightDownLeft
                                            }
                                        },
                                        &hitbox,
                                    );
                                },
                            )
                            .size_full()
                            .absolute(),
                        )
                    })
            }
        }
    }
}

fn parse_initial_tab() -> Tab {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--tab" {
            if let Some(val) = args.next()
                && let Some(t) = Tab::from_name(&val)
            {
                return t;
            }
        } else if let Some(val) = arg.strip_prefix("--tab=")
            && let Some(t) = Tab::from_name(val)
        {
            return t;
        }
    }
    if let Ok(val) = std::env::var("SCOUR_DESKTOP_TAB")
        && let Some(t) = Tab::from_name(&val)
    {
        return t;
    }
    Tab::Overview
}

fn main() {
    let api_key = std::env::var("SCOUR_AGENT_API_KEY").ok();
    let initial_tab = parse_initial_tab();
    let (client, is_explicit_url) = AgentClient::resolve_default(api_key);
    let allow_autostart = !is_explicit_url && std::env::var("SCOUR_NO_AUTOSTART").is_err();

    gpui_platform::application()
        .with_assets(icons::EmbeddedAssets)
        .run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let (target_w, target_h) = if let Some(display) = cx.primary_display() {
            let db = display.bounds();
            let max_w: f32 = db.size.width.into();
            let max_h: f32 = db.size.height.into();
            (
                (max_w - 32.0).clamp(500.0, 1080.0),
                (max_h - 64.0).clamp(460.0, 720.0),
            )
        } else {
            (1080.0, 720.0)
        };
        let win_bounds = Bounds::centered(None, size(px(target_w), px(target_h)), cx);
        let app_id = if api::is_flatpak() {
            "ch.digital4you.Scour"
        } else {
            "scour-desktop"
        };
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(win_bounds)),
            window_min_size: Some(size(px(640.0), px(460.0))),
            app_id: Some(app_id.to_string()),
            titlebar: Some(TitlebarOptions {
                title: Some("scour".into()),
                ..Default::default()
            }),
            ..WindowOptions::default()
        };
        let c = client.clone();
        cx.open_window(opts, |window, cx| {
            let view = cx.new(|cx| {
                cx.observe_window_appearance(window, |_, window, cx| {
                    cx.notify();
                    window.refresh();
                })
                .detach();
                cx.observe_window_activation(window, |this: &mut ScourApp, _, cx| {
                    this.should_move = false;
                    cx.notify();
                })
                .detach();
                cx.observe_window_bounds(window, |_, _, cx| {
                    cx.notify();
                })
                .detach();
                ScourApp::new(c, allow_autostart, initial_tab, cx)
            });
            let fh = view.read(cx).focus_handle.clone();
            window.focus(&fh, cx);
            view
        })
        .expect("opening scour-desktop window");
        cx.activate(true);
    });
}

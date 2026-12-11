#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod icons;
mod theme;

use api::{
    ActiveScanProgress, AgentClient, AgentEvent, AgentSnapshot, FEED_CATALOG, QuarantineEntry,
    format_bytes, format_count, format_relative_time, format_uptime,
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
    Quarantine,
    Activity,
    Protection,
}

impl Tab {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "overview" => Some(Self::Overview),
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
            if this
                .update(cx, |this, cx| {
                    this.snap = next_snap;
                    this.banner = next_banner;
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
                self.tab = Tab::Quarantine;
                cx.notify();
            }
            "3" => {
                self.tab = Tab::Activity;
                self.pending_delete = None;
                cx.notify();
            }
            "4" => {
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
                                "nav-quarantine",
                                icons::VAULT,
                                "Quarantine",
                                "2",
                                Some(snap.quarantine.len()),
                                Tab::Quarantine,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-activity",
                                icons::ACTIVITY,
                                "Activity",
                                "3",
                                None,
                                Tab::Activity,
                                t,
                                cx,
                            ))
                            .child(self.nav_button(
                                "nav-protection",
                                icons::SLIDERS,
                                "Protection",
                                "4",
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
                    } else {
                        "Pending".to_string()
                    },
                    if !snap.config.ml_enabled {
                        t.text_muted
                    } else if snap.status.ml_loaded {
                        t.accent_safe
                    } else {
                        t.accent_warn
                    },
                    t,
                )),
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
                .items_center()
                .gap(px(7.))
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
            ActivityFilter::Threats => matches!(ev.kind.as_str(), "detection" | "restored"),
            ActivityFilter::Scans => matches!(ev.kind.as_str(), "scan_complete" | "scan_progress"),
            ActivityFilter::Updates => ev.kind == "update_complete",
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
                                    .child("Pure-Rust EMBER2024 GBDT models (Win32, Win64, .NET, ELF, PDF, APK) score unknown files locally in milliseconds."),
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

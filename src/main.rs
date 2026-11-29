#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod api;

use api::{
    ActiveScanProgress, AgentClient, AgentEvent, AgentSnapshot, FEED_CATALOG, QuarantineEntry,
    format_bytes, format_relative_time, format_uptime,
};
use gpui::{
    App, Bounds, Context, ExternalPaths, FontWeight, IntoElement, ParentElement, PathPromptOptions,
    Render, SharedString, Styled, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, size,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// Slate Instrument Palette (restrained, high-contrast workstation security aesthetic)
const BG_CANVAS: u32 = 0x14191F;
const BG_RAIL: u32 = 0x10151A;
const BG_PANEL: u32 = 0x1B222A;
const BG_PANEL_HOVER: u32 = 0x222B35;
const BG_DROP: u32 = 0x1A2A2D;
const BORDER_HAIRLINE: u32 = 0x2A3440;
const TEXT_PRIMARY: u32 = 0xE6EDF3;
const TEXT_MUTED: u32 = 0x8B99A8;
const ACCENT_SAFE: u32 = 0x2EA89C;
const ACCENT_ALERT: u32 = 0xE05A47;
const ACCENT_WARN: u32 = 0xD49B38;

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

struct SharedState {
    snapshot: Mutex<AgentSnapshot>,
    banner: Mutex<Option<(bool, String)>>,
    dirty: AtomicBool,
}

impl SharedState {
    fn set_banner(&self, ok: bool, msg: String) {
        if let Ok(mut b) = self.banner.lock() {
            *b = Some((ok, msg));
        }
        self.dirty.store(true, Ordering::Release);
    }

    fn refresh(&self, client: &AgentClient) {
        let prev_scan = self
            .snapshot
            .lock()
            .ok()
            .and_then(|g| g.active_scan.clone());
        let snap = client.fetch_snapshot(prev_scan);
        if let Ok(mut g) = self.snapshot.lock() {
            *g = snap;
        }
        self.dirty.store(true, Ordering::Release);
    }
}

struct ScourApp {
    client: AgentClient,
    shared: Arc<SharedState>,
    tab: Tab,
}

impl ScourApp {
    fn new(client: AgentClient, initial_tab: Tab, cx: &mut Context<Self>) -> Self {
        let initial = client.fetch_snapshot(None);
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(initial),
            banner: Mutex::new(None),
            dirty: AtomicBool::new(false),
        });

        // Background thread 1: real-time SSE subscriber for instant (<10ms) updates
        {
            let sse_client = client.clone();
            let sse_shared = shared.clone();
            std::thread::spawn(move || loop {
                let res = sse_client.stream_events_once(|ev| {
                    match ev.kind.as_str() {
                        "scan_progress" => {
                            if let Ok(mut g) = sse_shared.snapshot.lock() {
                                g.active_scan = Some(ActiveScanProgress {
                                    job_id: ev.job_id.clone().unwrap_or_default(),
                                    scanned: ev.scanned.unwrap_or(0),
                                    found: ev.found.unwrap_or(0),
                                    current: ev.current.clone().unwrap_or_default(),
                                });
                            }
                            sse_shared.dirty.store(true, Ordering::Release);
                        }
                        "scan_complete" => {
                            if let Ok(mut g) = sse_shared.snapshot.lock() {
                                g.active_scan = None;
                            }
                            let msg = format!(
                                "Scan finished: {} files scanned, {} found",
                                ev.scanned.unwrap_or(0),
                                ev.found.unwrap_or(0)
                            );
                            sse_shared.set_banner(ev.found.unwrap_or(0) == 0, msg);
                            sse_shared.refresh(&sse_client);
                        }
                        "detection" => {
                            let label = if ev.matches.is_empty() {
                                "threat".to_string()
                            } else {
                                ev.matches.join(", ")
                            };
                            let action = if ev.quarantine_id.is_some() {
                                "Quarantined"
                            } else {
                                "Detected"
                            };
                            sse_shared.set_banner(
                                false,
                                format!("{action} {label} in {}", ev.path.as_deref().unwrap_or("file")),
                            );
                            sse_shared.refresh(&sse_client);
                        }
                        "update_complete" => {
                            if ev.ok.unwrap_or(false) {
                                sse_shared.set_banner(true, "Signature feeds updated and reloaded".into());
                            } else {
                                sse_shared.set_banner(
                                    false,
                                    format!("Feed update failed: {}", ev.error.as_deref().unwrap_or("error")),
                                );
                            }
                            sse_shared.refresh(&sse_client);
                        }
                        _ => {
                            sse_shared.refresh(&sse_client);
                        }
                    }
                });
                if res.is_err() {
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }

        // Background thread 2: gentle 4s status sync (updates uptime & catches restarts)
        {
            let poll_client = client.clone();
            let poll_shared = shared.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(4));
                poll_shared.refresh(&poll_client);
            });
        }

        // Foreground UI notifier: wakes GPUI smoothly whenever SSE or poll marks state dirty
        let ui_shared = shared.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            if ui_shared.dirty.swap(false, Ordering::AcqRel) {
                let ok = this.update(cx, |_, cx| cx.notify()).is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();

        Self {
            client,
            shared,
            tab: initial_tab,
        }
    }

    fn snapshot(&self) -> AgentSnapshot {
        self.shared
            .snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn banner(&self) -> Option<(bool, String)> {
        self.shared.banner.lock().ok().and_then(|g| g.clone())
    }

    fn dismiss_banner(&mut self, cx: &mut Context<Self>) {
        if let Ok(mut b) = self.shared.banner.lock() {
            *b = None;
        }
        cx.notify();
    }

    fn spawn_bg_action<F>(&self, ok_msg: String, f: F)
    where
        F: FnOnce(&AgentClient) -> anyhow::Result<()> + Send + 'static,
    {
        let client = self.client.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            match f(&client) {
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
            prompt: Some("Select files or folders to scan".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let count = paths.len();
                let first = paths[0].to_string_lossy().into_owned();
                std::thread::spawn(move || {
                    for p in &paths {
                        let s = p.to_string_lossy().into_owned();
                        if let Err(e) = client.trigger_scan_path(&s, false) {
                            shared.set_banner(false, format!("Scan failed for {s}: {e:#}"));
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

    fn nav_button(
        &self,
        id: &'static str,
        label: &str,
        badge: Option<usize>,
        tab: Tab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tab == tab;
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .bg(rgb(if active { BG_PANEL_HOVER } else { BG_RAIL }))
            .text_color(rgb(if active { TEXT_PRIMARY } else { TEXT_MUTED }))
            .hover(|s| s.bg(rgb(BG_PANEL)).text_color(rgb(TEXT_PRIMARY)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                cx.notify();
            }))
            .child(div().text_sm().child(label.to_string()));

        if let Some(n) = badge
            && n > 0
        {
            row = row.child(
                div()
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(10.))
                    .bg(rgb(ACCENT_ALERT))
                    .text_color(rgb(0xFFFFFF))
                    .text_xs()
                    .child(n.to_string()),
            );
        }
        row
    }

    fn render_sidebar(&self, snap: &AgentSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot_color, conn_text) = if !snap.connected {
            (ACCENT_WARN, "Agent offline")
        } else if snap.status.quarantine_count > 0 {
            (ACCENT_ALERT, "Attention needed")
        } else if snap.status.scanner_healthy {
            (ACCENT_SAFE, "Protected")
        } else {
            (ACCENT_WARN, "Worker offline")
        };

        div()
            .w(px(212.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(BG_RAIL))
            .border_r_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .p(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .child("scour"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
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
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .w(px(8.))
                                            .h(px(8.))
                                            .rounded(px(4.))
                                            .bg(rgb(dot_color)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child(conn_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(self.nav_button("nav-overview", "Overview", None, Tab::Overview, cx))
                            .child(self.nav_button(
                                "nav-quarantine",
                                "Quarantine",
                                Some(snap.quarantine.len()),
                                Tab::Quarantine,
                                cx,
                            ))
                            .child(self.nav_button("nav-activity", "Activity", None, Tab::Activity, cx))
                            .child(self.nav_button(
                                "nav-protection",
                                "Protection & feeds",
                                None,
                                Tab::Protection,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .id("btn-pick-scan")
                            .flex()
                            .justify_center()
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(ACCENT_SAFE))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0x0B1214))
                            .on_click(cx.listener(|this, _, _, cx| this.open_scan_picker(cx)))
                            .child("Scan file or folder..."),
                    )
                    .child(
                        div()
                            .id("btn-update-feeds")
                            .flex()
                            .justify_center()
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(BG_PANEL))
                            .border_1()
                            .border_color(rgb(BORDER_HAIRLINE))
                            .text_sm()
                            .text_color(rgb(TEXT_PRIMARY))
                            .hover(|s| s.bg(rgb(BG_PANEL_HOVER)))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.spawn_bg_action(
                                    "Started multi-feed signature update".into(),
                                    |c| c.trigger_update(),
                                );
                            }))
                            .child(if snap.status.updating {
                                "Updating feeds..."
                            } else {
                                "Update feeds"
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(self.client.base_url().to_string()),
                    ),
            )
    }

    fn metric_tile(title: &str, value: String, accent: u32) -> impl IntoElement {
        div()
            .flex_1()
            .min_w(px(120.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(title.to_string()))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(accent))
                    .child(value),
            )
    }

    fn render_overview(&self, snap: &AgentSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        if !snap.connected {
            return div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(24.))
                .rounded(px(8.))
                .bg(rgb(BG_PANEL))
                .border_1()
                .border_color(rgb(BORDER_HAIRLINE))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT_PRIMARY))
                        .child("scour agent is not reachable"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_MUTED))
                        .child(snap.error.clone().unwrap_or_default()),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(6.))
                        .bg(rgb(BG_RAIL))
                        .text_xs()
                        .text_color(rgb(ACCENT_SAFE))
                        .child("scour agent --db ./sigs.scdb --watch ~/Downloads --listen 127.0.0.1:8081"),
                )
                .child(
                    div()
                        .id("btn-retry")
                        .w(px(120.))
                        .flex()
                        .justify_center()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(ACCENT_SAFE))
                        .text_color(rgb(0x0B1214))
                        .text_sm()
                        .on_click(cx.listener(|this, _, _, _| {
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            std::thread::spawn(move || shared.refresh(&client));
                        }))
                        .child("Reconnect"),
                );
        }

        let mut watched_list = div().flex().flex_col().gap(px(8.));
        if snap.status.watching.is_empty() {
            watched_list = watched_list.child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_MUTED))
                    .child("No watched directories configured. Start scour agent with --watch DIR."),
            );
        } else {
            for (idx, p) in snap.status.watching.iter().enumerate() {
                let p_scan = p.clone();
                watched_list = watched_list.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .bg(rgb(BG_RAIL))
                        .child(
                            div()
                                .min_w_0()
                                .text_xs()
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(p.clone()),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("scan-watch-{idx}")))
                                .flex_shrink_0()
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .bg(rgb(BG_PANEL))
                                .border_1()
                                .border_color(rgb(BORDER_HAIRLINE))
                                .text_xs()
                                .text_color(rgb(TEXT_PRIMARY))
                                .hover(|s| s.bg(rgb(BG_PANEL_HOVER)))
                                .on_click(cx.listener(move |this, _, _, _| {
                                    let target = p_scan.clone();
                                    this.spawn_bg_action(
                                        format!("Started scan of {target}"),
                                        move |c| c.trigger_scan_path(&target, false),
                                    );
                                }))
                                .child("Scan now"),
                        ),
                );
            }
        }

        let mut col = div().flex().flex_col().gap(px(16.));

        // Active status hero panel
        let hero_accent = if snap.status.quarantine_count > 0 {
            ACCENT_ALERT
        } else {
            ACCENT_SAFE
        };
        let hero_title = match snap.status.quarantine_count {
            0 => "Real-time protection active".to_string(),
            1 => "1 threat isolated in quarantine".to_string(),
            n => format!("{n} threats isolated in quarantine"),
        };
        let worker_label = match snap.status.sandbox.as_str() {
            "landlock" | "enforced" => "Sandbox: Landlock".to_string(),
            "" | "off" | "none" => "Worker: isolated".to_string(),
            other => format!("Sandbox: {other}"),
        };
        let db_label = if snap.status.db_version.is_empty() || snap.status.db_version == "0" {
            let n_feeds = snap.config.feeds.len();
            if n_feeds > 0 {
                format!("Feeds: {n_feeds} active")
            } else {
                "Signatures: loaded".to_string()
            }
        } else {
            format!("DB: v{}", snap.status.db_version)
        };
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(14.))
                .p(px(18.))
                .rounded(px(8.))
                .bg(rgb(BG_PANEL))
                .border_1()
                .border_color(rgb(BORDER_HAIRLINE))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .mt(px(7.))
                                        .w(px(9.))
                                        .h(px(9.))
                                        .rounded(px(5.))
                                        .bg(rgb(hero_accent)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child(hero_title),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(format!(
                                    "{worker_label}  ·  {db_label}  ·  Uptime {}",
                                    format_uptime(snap.status.uptime_s)
                                )),
                        ),
                )
                .child(
                    div()
                        .id("btn-hero-action")
                        .flex_shrink_0()
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(hero_accent))
                        .text_color(rgb(if snap.status.quarantine_count > 0 {
                            0xFFFFFF
                        } else {
                            0x0B1214
                        }))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener({
                            let has_q = snap.status.quarantine_count > 0;
                            move |this, _, _, cx| {
                                if has_q {
                                    this.tab = Tab::Quarantine;
                                    cx.notify();
                                } else {
                                    this.open_scan_picker(cx);
                                }
                            }
                        }))
                        .child(if snap.status.quarantine_count > 0 {
                            "Review quarantine"
                        } else {
                            "Scan file or folder"
                        }),
                ),
        );

        // Live scan progress bar (shown whenever an async scan is running)
        if let Some(prog) = &snap.active_scan {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(14.))
                    .rounded(px(8.))
                    .bg(rgb(BG_DROP))
                    .border_1()
                    .border_color(rgb(ACCENT_SAFE))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(ACCENT_SAFE))
                            .child(format!(
                                "Scanning in progress: {} files checked, {} found",
                                prog.scanned, prog.found
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(prog.current.clone()),
                    ),
            );
        }

        // Key metrics row
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .child(Self::metric_tile(
                    "Files scanned",
                    snap.status.files_scanned.to_string(),
                    TEXT_PRIMARY,
                ))
                .child(Self::metric_tile(
                    "Threats detected",
                    snap.status.threats_detected.to_string(),
                    if snap.status.threats_detected > 0 {
                        ACCENT_ALERT
                    } else {
                        ACCENT_SAFE
                    },
                ))
                .child(Self::metric_tile(
                    "Quarantined",
                    snap.status.quarantine_count.to_string(),
                    if snap.status.quarantine_count > 0 {
                        ACCENT_ALERT
                    } else {
                        TEXT_PRIMARY
                    },
                )),
        );

        // Watched folders + drag-and-drop hint
        col = col
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(18.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("Watched folders"),
                    )
                    .child(watched_list),
            )
            .child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .text_xs()
                    .text_color(rgb(TEXT_MUTED))
                    .child("Tip: drag and drop any file or folder anywhere onto this window to scan it immediately."),
            );

        col
    }

    fn render_quarantine(&self, snap: &AgentSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let mut container = div().flex().flex_col().gap(px(12.));
        if snap.quarantine.is_empty() {
            return container.child(
                div()
                    .p(px(24.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .text_sm()
                    .text_color(rgb(TEXT_MUTED))
                    .child("Quarantine vault is empty. Detected threats are isolated here as inert XOR-masked blobs."),
            );
        }

        for (idx, q) in snap.quarantine.iter().enumerate() {
            container = container.child(self.render_quarantine_row(idx, q, cx));
        }
        container
    }

    fn render_quarantine_row(
        &self,
        idx: usize,
        q: &QuarantineEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id_restore = q.id.clone();
        let id_delete = q.id.clone();
        let sigs = if q.matches.is_empty() {
            q.verdict.clone()
        } else {
            q.matches.join(", ")
        };

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(8.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(
                div()
                    .min_w(px(220.))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(ACCENT_ALERT))
                                    .child(sigs),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format_relative_time(q.quarantined_at)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_PRIMARY))
                            .child(q.original_path.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child(format!(
                                "{}  |  {}  |  blake3 {}",
                                q.detected_type,
                                format_bytes(q.size),
                                &q.blake3[..q.blake3.len().min(16)]
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .id(SharedString::from(format!("restore-{idx}")))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(BG_PANEL_HOVER))
                            .border_1()
                            .border_color(rgb(BORDER_HAIRLINE))
                            .text_xs()
                            .text_color(rgb(TEXT_PRIMARY))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let id = id_restore.clone();
                                this.spawn_bg_action(
                                    "Restored file from quarantine".into(),
                                    move |c| c.restore_quarantine(&id),
                                );
                            }))
                            .child("Restore"),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("delete-{idx}")))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(ACCENT_ALERT))
                            .text_xs()
                            .text_color(rgb(0xFFFFFF))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let id = id_delete.clone();
                                this.spawn_bg_action(
                                    "Permanently deleted quarantined file".into(),
                                    move |c| c.delete_quarantine(&id),
                                );
                            }))
                            .child("Delete"),
                    ),
            )
    }

    fn render_activity(&self, snap: &AgentSnapshot) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(8.));
        if snap.events.is_empty() {
            return list.child(
                div()
                    .p(px(24.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .text_sm()
                    .text_color(rgb(TEXT_MUTED))
                    .child("No detections or scan events recorded yet."),
            );
        }
        for ev in snap.events.iter().take(60) {
            list = list.child(Self::render_event_row(ev));
        }
        list
    }

    fn render_event_row(ev: &AgentEvent) -> impl IntoElement {
        let (color, summary) = match ev.kind.as_str() {
            "detection" => {
                let verb = if ev.quarantine_id.is_some() {
                    "Quarantined"
                } else {
                    "Detected"
                };
                (
                    ACCENT_ALERT,
                    format!(
                        "{verb} {} in {}",
                        ev.matches.join(", "),
                        ev.path.as_deref().unwrap_or("unknown")
                    ),
                )
            }
            "restored" => (
                ACCENT_WARN,
                format!("Restored {}", ev.path.as_deref().unwrap_or("")),
            ),
            "scan_complete" => (
                ACCENT_SAFE,
                format!(
                    "Scan finished: {} files scanned, {} found ({})",
                    ev.scanned.unwrap_or(0),
                    ev.found.unwrap_or(0),
                    ev.path.as_deref().unwrap_or("")
                ),
            ),
            "update_complete" => (
                if ev.ok.unwrap_or(false) {
                    ACCENT_SAFE
                } else {
                    ACCENT_ALERT
                },
                if ev.ok.unwrap_or(false) {
                    "Signature feeds updated and reloaded".to_string()
                } else {
                    format!("Feed update failed: {}", ev.error.as_deref().unwrap_or(""))
                },
            ),
            other => (TEXT_MUTED, format!("Event: {other}")),
        };

        let meta = format!(
            "{}  {}",
            ev.source.as_deref().unwrap_or(&ev.kind),
            format_relative_time(ev.timestamp)
        );

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(6.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_shrink_0().w(px(7.)).h(px(7.)).rounded(px(4.)).bg(rgb(color)))
                    .child(div().min_w_0().text_xs().text_color(rgb(TEXT_PRIMARY)).child(summary)),
            )
            .child(div().flex_shrink_0().text_xs().text_color(rgb(TEXT_MUTED)).child(meta))
    }

    fn render_protection(&self, snap: &AgentSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_auto_q = snap.config.auto_quarantine;
        let cur_strict = snap.config.policy_strict;
        let cur_feeds = snap.config.feeds.clone();

        let mut feed_cards = div().flex().flex_col().gap(px(8.));
        for (idx, item) in FEED_CATALOG.iter().enumerate() {
            let enabled = cur_feeds.iter().any(|f| f.eq_ignore_ascii_case(item.id));
            let feeds_for_click = cur_feeds.clone();
            let feed_id = item.id.to_string();
            let feed_name = item.name.to_string();

            feed_cards = feed_cards.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(BG_RAIL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .child(item.name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child(item.license),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(item.summary),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("toggle-feed-{idx}")))
                            .flex_shrink_0()
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(if enabled { ACCENT_SAFE } else { BG_PANEL }))
                            .text_color(rgb(if enabled { 0x0B1214 } else { TEXT_MUTED }))
                            .text_xs()
                            .on_click(cx.listener(move |this, _, _, _| {
                                let mut next = feeds_for_click.clone();
                                if enabled {
                                    next.retain(|f| !f.eq_ignore_ascii_case(&feed_id));
                                } else {
                                    next.push(feed_id.clone());
                                }
                                let action = if enabled { "Disabled" } else { "Enabled" };
                                this.spawn_bg_action(
                                    format!("{action} {feed_name} (click Update feeds to recompile)"),
                                    move |c| c.patch_feeds(&next),
                                );
                            }))
                            .child(if enabled { "Active" } else { "Off" }),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .p(px(16.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("Automatic quarantine"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Isolate detected threats immediately as inert XOR-masked blobs."),
                            ),
                    )
                    .child(
                        div()
                            .id("toggle-auto-q")
                            .flex_shrink_0()
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(if cur_auto_q { ACCENT_SAFE } else { BG_PANEL_HOVER }))
                            .text_color(rgb(if cur_auto_q { 0x0B1214 } else { TEXT_PRIMARY }))
                            .text_xs()
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.spawn_bg_action(
                                    "Updated automatic quarantine setting".into(),
                                    move |c| c.patch_policy(!cur_auto_q, cur_strict),
                                );
                            }))
                            .child(if cur_auto_q { "Enabled" } else { "Disabled" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .p(px(16.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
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
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("Strict content policy"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child("Alert on VBA macros, PDF JavaScript, suspicious .lnk shortcuts, SVG scripts, and polyglots."),
                            ),
                    )
                    .child(
                        div()
                            .id("toggle-strict")
                            .flex_shrink_0()
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(if cur_strict { ACCENT_SAFE } else { BG_PANEL_HOVER }))
                            .text_color(rgb(if cur_strict { 0x0B1214 } else { TEXT_PRIMARY }))
                            .text_xs()
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.spawn_bg_action(
                                    "Updated strict policy setting".into(),
                                    move |c| c.patch_policy(cur_auto_q, !cur_strict),
                                );
                            }))
                            .child(if cur_strict { "Enabled" } else { "Disabled" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(16.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("Threat-intelligence feeds"),
                            )
                            .child(
                                div()
                                    .id("btn-feeds-update-inline")
                                    .flex_shrink_0()
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(BG_PANEL_HOVER))
                                    .border_1()
                                    .border_color(rgb(BORDER_HAIRLINE))
                                    .text_xs()
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.spawn_bg_action(
                                            "Started signature feed update & recompile".into(),
                                            |c| c.trigger_update(),
                                        );
                                    }))
                                    .child("Update now"),
                            ),
                    )
                    .child(feed_cards),
            )
    }
}

impl Render for ScourApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self.snapshot();
        let banner = self.banner();
        let heading = match self.tab {
            Tab::Overview => "Overview",
            Tab::Quarantine => "Quarantine vault",
            Tab::Activity => "Activity",
            Tab::Protection => "Protection & feeds",
        };

        let mut main_col = div()
            .id("main-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(22.))
            .bg(rgb(BG_CANVAS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child(heading),
                    )
                    .child(
                        div()
                            .id("btn-refresh")
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(BG_PANEL))
                            .border_1()
                            .border_color(rgb(BORDER_HAIRLINE))
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, _| {
                                let client = this.client.clone();
                                let shared = this.shared.clone();
                                std::thread::spawn(move || shared.refresh(&client));
                            }))
                            .child("Refresh"),
                    ),
            );

        if let Some((ok, msg)) = banner {
            main_col = main_col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(if ok { ACCENT_SAFE } else { ACCENT_ALERT }))
                    .child(div().text_xs().text_color(rgb(TEXT_PRIMARY)).child(msg))
                    .child(
                        div()
                            .id("btn-dismiss-banner")
                            .px(px(6.))
                            .py(px(2.))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_banner(cx)))
                            .child("Dismiss"),
                    ),
            );
        }

        main_col = match self.tab {
            Tab::Overview => main_col.child(self.render_overview(&snap, cx)),
            Tab::Quarantine => main_col.child(self.render_quarantine(&snap, cx)),
            Tab::Activity => main_col.child(self.render_activity(&snap)),
            Tab::Protection => main_col.child(self.render_protection(&snap, cx)),
        };

        div()
            .id("scour-root")
            .size_full()
            .flex()
            .bg(rgb(BG_CANVAS))
            .text_color(rgb(TEXT_PRIMARY))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_dropped_paths(paths, cx);
            }))
            .child(self.render_sidebar(&snap, cx))
            .child(main_col)
    }
}

fn parse_initial_tab() -> Tab {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--tab" {
            if let Some(val) = args.next() {
                if let Some(t) = Tab::from_name(&val) {
                    return t;
                }
            }
        } else if let Some(val) = arg.strip_prefix("--tab=") {
            if let Some(t) = Tab::from_name(val) {
                return t;
            }
        }
    }
    if let Ok(val) = std::env::var("SCOUR_DESKTOP_TAB") {
        if let Some(t) = Tab::from_name(&val) {
            return t;
        }
    }
    Tab::Overview
}

fn main() {
    let agent_url = std::env::var("SCOUR_AGENT_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8081".to_string());
    let api_key = std::env::var("SCOUR_AGENT_API_KEY").ok();
    let initial_tab = parse_initial_tab();
    let client = AgentClient::new(agent_url, api_key);

    gpui_platform::application().run(move |cx: &mut App| {
        let (target_w, target_h) = if let Some(display) = cx.primary_display() {
            let db = display.bounds();
            let max_w: f32 = db.size.width.into();
            let max_h: f32 = db.size.height.into();
            (
                (max_w - 32.0).clamp(500.0, 1040.0),
                (max_h - 64.0).clamp(440.0, 700.0),
            )
        } else {
            (1040.0, 700.0)
        };
        let win_bounds = Bounds::centered(None, size(px(target_w), px(target_h)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(win_bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("scour".into()),
                ..Default::default()
            }),
            ..WindowOptions::default()
        };
        let c = client.clone();
        cx.open_window(opts, |_, cx| cx.new(|cx| ScourApp::new(c, initial_tab, cx)))
            .expect("opening scour-desktop window");
        cx.activate(true);
    });
}

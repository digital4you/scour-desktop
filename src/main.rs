mod api;

use api::{AgentClient, AgentEvent, AgentSnapshot, QuarantineEntry};
use gpui::{
    App, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window,
    WindowBounds, WindowOptions, bounds, div, prelude::*, px, rgb, size,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// Slate Instrument Palette (restrained, high-contrast, non-cliche workstation security aesthetic)
const BG_CANVAS: u32 = 0x14191F;
const BG_RAIL: u32 = 0x10151A;
const BG_PANEL: u32 = 0x1B222A;
const BG_PANEL_HOVER: u32 = 0x222B35;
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

struct ScourApp {
    client: AgentClient,
    shared_snapshot: Arc<Mutex<AgentSnapshot>>,
    tab: Tab,
    banner: Option<(bool, String)>,
}

impl ScourApp {
    fn new(client: AgentClient, cx: &mut Context<Self>) -> Self {
        let shared = Arc::new(Mutex::new(client.fetch_snapshot()));
        let bg_client = client.clone();
        let bg_shared = shared.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let snap = bg_client.fetch_snapshot();
            if let Ok(mut g) = bg_shared.lock() {
                *g = snap;
            }
        });

        // Periodic UI refresh timer on the GPUI foreground executor
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let ok = this.update(cx, |_, cx| cx.notify()).is_ok();
            if !ok {
                break;
            }
        })
        .detach();

        Self {
            client,
            shared_snapshot: shared,
            tab: Tab::Overview,
            banner: None,
        }
    }

    fn snapshot(&self) -> AgentSnapshot {
        self.shared_snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn refresh_now(&mut self, cx: &mut Context<Self>) {
        let snap = self.client.fetch_snapshot();
        if let Ok(mut g) = self.shared_snapshot.lock() {
            *g = snap;
        }
        cx.notify();
    }

    fn run_action(&mut self, cx: &mut Context<Self>, ok_msg: &str, res: anyhow::Result<()>) {
        match res {
            Ok(()) => self.banner = Some((true, ok_msg.to_string())),
            Err(e) => self.banner = Some((false, format!("{e:#}"))),
        }
        self.refresh_now(cx);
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
            .w(px(220.))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(BG_RAIL))
            .border_r_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .p(px(16.))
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
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child("scour"),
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
                    .gap(px(8.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(rgb(BORDER_HAIRLINE))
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                let res = this.client.trigger_update();
                                this.run_action(cx, "Started multi-feed signature update", res);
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
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(16.))
            .rounded(px(8.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(title.to_string()))
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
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
                        .font_weight(gpui::FontWeight::SEMIBOLD)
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
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_now(cx)))
                        .child("Reconnect"),
                );
        }

        let scan_target = snap
            .status
            .watching
            .first()
            .cloned()
            .unwrap_or_else(|| ".".to_string());
        let scan_target_click = scan_target.clone();

        let mut watched_list = div().flex().flex_col().gap(px(6.));
        if snap.status.watching.is_empty() {
            watched_list = watched_list.child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_MUTED))
                    .child("No watched directories configured. Start scour agent with --watch DIR."),
            );
        } else {
            for p in &snap.status.watching {
                watched_list = watched_list.child(
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(4.))
                        .bg(rgb(BG_RAIL))
                        .text_xs()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child(p.clone()),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(20.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT_PRIMARY))
                                    .child(if snap.status.quarantine_count > 0 {
                                        format!("{} item(s) in quarantine", snap.status.quarantine_count)
                                    } else {
                                        "Real-time protection active".to_string()
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(format!(
                                        "Worker sandbox: {}   |   DB version: {}   |   Uptime: {}s",
                                        snap.status.sandbox,
                                        snap.status.db_version,
                                        snap.status.uptime_s
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-quick-scan")
                            .px(px(14.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(ACCENT_SAFE))
                            .text_color(rgb(0x0B1214))
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let res = this.client.trigger_scan_path(&scan_target_click, false);
                                this.run_action(
                                    cx,
                                    &format!("Started scan of {scan_target_click}"),
                                    res,
                                );
                            }))
                            .child(format!("Scan {}", scan_target)),
                    ),
            )
            .child(
                div()
                    .flex()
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
            )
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
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("Watched folders"),
                    )
                    .child(watched_list),
            )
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
                    .child("Quarantine vault is empty. Detected files are isolated here as inert XOR-masked blobs."),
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
            .items_center()
            .justify_between()
            .gap(px(16.))
            .p(px(16.))
            .rounded(px(8.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(ACCENT_ALERT))
                            .child(sigs),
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
                                "type: {}  |  {} bytes  |  blake3: {}",
                                q.detected_type,
                                q.size,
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let res = this.client.restore_quarantine(&id_restore);
                                this.run_action(cx, "Restored file from quarantine", res);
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let res = this.client.delete_quarantine(&id_delete);
                                this.run_action(cx, "Permanently deleted quarantined file", res);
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
        for ev in snap.events.iter().take(40) {
            list = list.child(Self::render_event_row(ev));
        }
        list
    }

    fn render_event_row(ev: &AgentEvent) -> impl IntoElement {
        let (color, summary) = match ev.kind.as_str() {
            "detection" => (
                ACCENT_ALERT,
                format!(
                    "Detected {} in {}",
                    ev.matches.join(", "),
                    ev.path.as_deref().unwrap_or("unknown")
                ),
            ),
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

        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(6.))
            .bg(rgb(BG_PANEL))
            .border_1()
            .border_color(rgb(BORDER_HAIRLINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(7.)).h(px(7.)).rounded(px(4.)).bg(rgb(color)))
                    .child(div().text_xs().text_color(rgb(TEXT_PRIMARY)).child(summary)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(TEXT_MUTED))
                    .child(ev.source.clone().unwrap_or_else(|| ev.kind.clone())),
            )
    }

    fn render_protection(&self, snap: &AgentSnapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_auto_q = snap.config.auto_quarantine;
        let cur_strict = snap.config.policy_strict;

        let mut feeds_row = div().flex().flex_wrap().gap(px(8.));
        for f in &snap.config.feeds {
            feeds_row = feeds_row.child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .bg(rgb(BG_RAIL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .text_xs()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(f.clone()),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(16.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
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
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(if cur_auto_q { ACCENT_SAFE } else { BG_PANEL_HOVER }))
                            .text_color(rgb(if cur_auto_q { 0x0B1214 } else { TEXT_PRIMARY }))
                            .text_xs()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let res = this.client.patch_policy(!cur_auto_q, cur_strict);
                                this.run_action(cx, "Updated automatic quarantine setting", res);
                            }))
                            .child(if cur_auto_q { "Enabled" } else { "Disabled" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p(px(16.))
                    .rounded(px(8.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(BORDER_HAIRLINE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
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
                            .px(px(12.))
                            .py(px(6.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(if cur_strict { ACCENT_SAFE } else { BG_PANEL_HOVER }))
                            .text_color(rgb(if cur_strict { 0x0B1214 } else { TEXT_PRIMARY }))
                            .text_xs()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let res = this.client.patch_policy(cur_auto_q, !cur_strict);
                                this.run_action(cx, "Updated strict policy setting", res);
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
                            .text_sm()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(TEXT_PRIMARY))
                            .child("Configured threat-intelligence feeds"),
                    )
                    .child(feeds_row),
            )
    }
}

impl Render for ScourApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self.snapshot();
        let heading = match self.tab {
            Tab::Overview => "Overview",
            Tab::Quarantine => "Quarantine vault",
            Tab::Activity => "Activity",
            Tab::Protection => "Protection & feeds",
        };

        let mut main_col = div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .p(px(28.))
            .bg(rgb(BG_CANVAS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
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
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_now(cx)))
                            .child("Refresh"),
                    ),
            );

        if let Some((ok, msg)) = &self.banner {
            main_col = main_col.child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(BG_PANEL))
                    .border_1()
                    .border_color(rgb(if *ok { ACCENT_SAFE } else { ACCENT_ALERT }))
                    .text_xs()
                    .text_color(rgb(TEXT_PRIMARY))
                    .child(msg.clone()),
            );
        }

        main_col = match self.tab {
            Tab::Overview => main_col.child(self.render_overview(&snap, cx)),
            Tab::Quarantine => main_col.child(self.render_quarantine(&snap, cx)),
            Tab::Activity => main_col.child(self.render_activity(&snap)),
            Tab::Protection => main_col.child(self.render_protection(&snap, cx)),
        };

        div()
            .size_full()
            .flex()
            .bg(rgb(BG_CANVAS))
            .text_color(rgb(TEXT_PRIMARY))
            .child(self.render_sidebar(&snap, cx))
            .child(main_col)
    }
}

fn main() {
    let agent_url = std::env::var("SCOUR_AGENT_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8081".to_string());
    let api_key = std::env::var("SCOUR_AGENT_API_KEY").ok();
    let client = AgentClient::new(agent_url, api_key);

    gpui_platform::application().run(move |cx: &mut App| {
        let win_bounds = bounds(gpui::Point::default(), size(px(960.), px(640.)));
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(win_bounds)),
            ..WindowOptions::default()
        };
        let c = client.clone();
        cx.open_window(opts, |_, cx| cx.new(|cx| ScourApp::new(c, cx)))
            .expect("opening scour-desktop window");
        cx.activate(true);
    });
}

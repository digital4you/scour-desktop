use crate::api::{AgentEvent, AgentSnapshot, format_count, format_relative_time};
use crate::icons::{self, icon};
use crate::theme::Theme;
use crate::{ActivityFilter, ScourApp};
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb};

impl ScourApp {
    fn event_matches_filter(ev: &AgentEvent, f: ActivityFilter) -> bool {
        match f {
            ActivityFilter::All => true,
            ActivityFilter::Threats => matches!(
                ev.kind.as_str(),
                "detection"
                    | "restored"
                    | "canary_trip"
                    | "ransomware_burst"
                    | "edr_alert"
                    | "netgraph_enforced"
                    | "sensor_exec_alert"
                    | "detonation"
            ),
            ActivityFilter::Scans => {
                matches!(ev.kind.as_str(), "scan_complete" | "scan_progress" | "usb_mounted")
            }
            ActivityFilter::Updates => matches!(
                ev.kind.as_str(),
                "update_complete" | "vaccine_created" | "timemachine_rollback" | "watch_state"
            ),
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
            .border_color(rgb(if active { t.border_strong } else { t.border_subtle }))
            .hover(move |s| s.bg(rgb(bg_surface)))
            .text_xs()
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(rgb(if active { t.text_primary } else { t.text_secondary }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.activity_filter = filter;
                cx.notify();
            }))
            .child(label.to_string())
            .child(div().text_xs().text_color(rgb(t.text_muted)).child(count.to_string()))
    }

    pub fn render_activity(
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
                .child(self.filter_pill("flt-threats", "Threats", n_threats, ActivityFilter::Threats, t, cx))
                .child(self.filter_pill("flt-scans", "Scans & USB", n_scans, ActivityFilter::Scans, t, cx))
                .child(self.filter_pill("flt-updates", "Updates & System", n_updates, ActivityFilter::Updates, t, cx)),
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
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("No matching events"))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child("Detections, completed scans, outbound blocks, USB mounts, and signature reloads stream here in real time.")),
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
                let verb = if ev.quarantine_id.is_some() { "Quarantined" } else { "Detected" };
                let ml_note = match (&ev.ml_model, ev.ml_score) {
                    (Some(m), Some(sc)) => format!(" (AI {:.1}% {m})", sc * 100.0),
                    _ => String::new(),
                };
                (
                    icons::SHIELD_ALERT,
                    t.accent_alert,
                    format!("{verb} {}{ml_note} in {}", ev.matches.join(", "), ev.path.as_deref().unwrap_or("unknown")),
                    ev.source.as_deref().unwrap_or("realtime"),
                )
            }
            "restored" => (
                icons::ROTATE_CCW,
                t.accent_warn,
                format!(
                    "Restored {}{}",
                    ev.path.as_deref().unwrap_or(""),
                    if ev.trusted == Some(true) { " (permanently trusted)" } else { "" }
                ),
                "vault",
            ),
            "scan_complete" => {
                let n = ev.scanned.unwrap_or(0);
                (
                    icons::CHECK_CIRCLE,
                    t.accent_safe,
                    format!(
                        "{} {} file{}, {} found ({})",
                        if ev.cancelled == Some(true) { "Cancelled after" } else { "Scanned" },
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
                        "Signature & URL feeds updated and reloaded".to_string()
                    } else {
                        format!("Feed update failed: {}", ev.error.as_deref().unwrap_or(""))
                    },
                    "feeds",
                )
            }
            "canary_trip" => (
                icons::SHIELD_ALERT,
                t.accent_alert,
                format!("IMMUNE TRAP TRIPPED at {}", ev.path.as_deref().unwrap_or("trap")),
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
                format!("Time-Machine restored {} clean file(s)", ev.restored.unwrap_or(0)),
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
            "netgraph_enforced" => (
                icons::SHIELD_ALERT,
                t.accent_alert,
                format!(
                    "Outbound Guard froze PID {} ({}) -> {} ({})",
                    ev.pid.unwrap_or(0),
                    ev.comm.as_deref().unwrap_or("proc"),
                    ev.remote.as_deref().unwrap_or(""),
                    ev.reason.as_deref().unwrap_or("policy")
                ),
                "netguard",
            ),
            "sensor_exec_alert" | "sensor_tmp_exec" => (
                icons::RADAR,
                if ev.kind == "sensor_exec_alert" { t.accent_alert } else { t.accent_warn },
                format!(
                    "Kernel Sensor PID {} ({}) exec {}",
                    ev.pid.unwrap_or(0),
                    ev.comm.as_deref().unwrap_or("proc"),
                    ev.path.as_deref().unwrap_or("")
                ),
                "sensor",
            ),
            "usb_mounted" => (
                icons::FOLDER,
                t.accent_safe,
                format!("Removable media auto-scan started: {}", ev.path.as_deref().unwrap_or("")),
                "usb",
            ),
            "watch_state" => (
                icons::PAUSE,
                t.accent_warn,
                if ev.paused == Some(true) {
                    "Real-time file watching paused".into()
                } else {
                    "Real-time file watching resumed".into()
                },
                "watch",
            ),
            "detonation" => (
                icons::CPU,
                if ev.verdict.as_deref() == Some("clean") { t.accent_safe } else { t.accent_alert },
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
                format!("Synthesized Auto-YARA vaccine {}", ev.rule_name.as_deref().unwrap_or("")),
                "vaccine",
            ),
            other => (icons::ACTIVITY, t.text_muted, format!("Event: {other}"), other),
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
                .child(div().min_w_0().flex_1().text_xs().text_color(rgb(t.text_primary)).child(summary)),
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
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(format_relative_time(ev.timestamp))),
        )
    }
}

use crate::api::{AgentSnapshot, format_bytes};
use crate::icons::{self, icon};
use crate::theme::Theme;
use crate::views::badge;
use crate::ScourApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, rgb};

impl ScourApp {
    pub fn render_immune(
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

        // Section 1: Active Immune Traps + Ransomware Time-Machine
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
                                    .bg(rgb(if tm.endangered > 0 { accent_alert_btn } else { t.bg_raised }))
                                    .border_1()
                                    .border_color(rgb(if tm.endangered > 0 { accent_alert_btn } else { t.border_strong }))
                                    .hover(move |s| {
                                        s.bg(rgb(if tm.endangered > 0 { accent_alert_btn_hover } else { bg_hover }))
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if tm.endangered > 0 { ink_on_alert } else { t.text_primary }))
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
                                    .child(icon(icons::ROTATE_CCW, 12., if tm.endangered > 0 { ink_on_alert } else { t.accent_safe }))
                                    .child("Time-Machine Rollback"),
                            ),
                    ),
            );

            let trap_limit = if self.show_all_traps { traps.traps.len() } else { 3.min(traps.traps.len()) };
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
                        .child(div().min_w_0().flex_1().text_xs().text_color(rgb(t.text_secondary)).child(trap.path.clone()))
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(badge(kind_label, t.text_muted, t.chip_bg, t.border_subtle))
                                .child(badge(
                                    if trap.intact { "Intact".into() } else { "TRIPPED".into() },
                                    if trap.intact { t.accent_safe } else { t.accent_alert },
                                    if trap.intact { t.bg_safe_tint } else { t.bg_alert_tint },
                                    if trap.intact { t.border_safe } else { t.border_alert },
                                )),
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

        // Section 2: Behavioral EDR Process Monitor + Kernel Sensor Status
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
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t.text_primary))
                                            .child("Behavioral EDR Process Monitor"),
                                    )
                                    .child(badge(
                                        if snap.status.sensor_connected {
                                            "Kernel Sensor Live".into()
                                        } else {
                                            "User-space /proc".into()
                                        },
                                        if snap.status.sensor_connected { t.accent_safe } else { t.text_muted },
                                        if snap.status.sensor_connected { t.bg_safe_tint } else { t.chip_bg },
                                        if snap.status.sensor_connected { t.border_safe } else { t.border_subtle },
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_muted))
                                    .child("Scores live process lineages, fileless memfd executions, /tmp interpreters, and reverse shells (connect optional `scour sensor` for real-time fanotify pre-exec)."),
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
                                this.spawn_bg_action("Audited live process tree".into(), |c| {
                                    let _ = c.scan_edr_processes()?;
                                    Ok(())
                                });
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
                                        .text_color(rgb(if f.score >= 70 { t.accent_alert } else { t.accent_warn }))
                                        .child(format!(
                                            "PID {} ({} ← {})  ·  score {}  ·  state {}",
                                            f.pid, f.comm, f.parent_comm, f.score, f.state
                                        )),
                                )
                                .child(div().text_xs().text_color(rgb(t.text_primary)).child(f.signals.join(" · ")))
                                .child(div().text_xs().text_color(rgb(t.text_muted)).child(f.cmdline.clone())),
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
                                            this.spawn_bg_action(format!("Sent {next_act} to PID {pid}"), move |c| {
                                                let _ = c.control_edr_process(pid, next_act)?;
                                                Ok(())
                                            });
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
                                            std::thread::spawn(move || match client.memscan_process(pid) {
                                                Ok(r) => {
                                                    let n = r.hits.len();
                                                    shared.set_memscan(r);
                                                    shared.set_banner(
                                                        n == 0,
                                                        format!("RAM scan PID {pid}: {n} hit{}", if n == 1 { "" } else { "s" }),
                                                    );
                                                }
                                                Err(e) => shared.set_banner(false, format!("RAM scan failed: {e:#}")),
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
                                            this.spawn_bg_action(format!("Terminated PID {pid}"), move |c| {
                                                let _ = c.control_edr_process(pid, "kill")?;
                                                Ok(())
                                            });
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
                    .text_color(rgb(if ms.hits.is_empty() { t.accent_safe } else { t.accent_alert }))
                    .child(if ms.hits.is_empty() {
                        format!("RAM Scan PID {}: Clean (no unpacked malicious segments).", ms.pid)
                    } else {
                        format!(
                            "RAM Scan PID {}: {} hit(s) — {}",
                            ms.pid,
                            ms.hits.len(),
                            ms.hits.iter().map(|h| format!("{} {:?}", h.region, h.matches)).collect::<Vec<_>>().join("; ")
                        )
                    }),
            );
        }
        col = col.child(edr_box);

        // Section 3: Ephemeral Micro-Sandbox Detonator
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
                                    .child("Execute untrusted scripts/binaries inside an ephemeral networkless bubblewrap+strace (Linux) or Seatbelt (macOS) glass box."),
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
                            det.verdict.to_uppercase(), det.score, det.elapsed_ms, det.sandbox_backend, det.path
                        )),
                );
            if !det.honey_touched.is_empty() {
                body = body.child(div().text_xs().text_color(rgb(t.accent_alert)).child(format!("Honey files touched: {}", det.honey_touched.join(", "))));
            }
            if !det.network_attempts.is_empty() {
                body = body.child(div().text_xs().text_color(rgb(t.accent_warn)).child(format!("Blocked network calls: {}", det.network_attempts.join(", "))));
            }
            if !det.dropped_files.is_empty() {
                body = body.child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!("Dropped files: {}", det.dropped_files.join(", "))));
            }
            if !det.signals.is_empty() {
                body = body.child(div().text_xs().text_color(rgb(t.text_muted)).child(det.signals.join(" · ")));
            }
            det_box = det_box.child(body);
        }
        col = col.child(det_box);

        // Section 4: Proactive CVE Posture & 1-Click Virtual Patch Drop-Ins + Vaccines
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
                                        "Multi-distro (dpkg/rpm/pacman/apk/Homebrew) OSV.dev audit · 1-click systemd hardening drop-ins · {} Auto-YARA vaccine{}",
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
                                                rep.scanned_packages, rep.vulnerable_count, rep.hygiene_issues.len()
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
                            v.package, v.version, v.vuln_ids.iter().take(3).cloned().collect::<Vec<_>>().join(", "), v.patch_cmd
                        )),
                );
            }
            for (hidx, h) in p.hygiene_issues.iter().take(6).enumerate() {
                // Detect user service name so we can offer 1-click Apply Drop-In!
                let svc_opt = h
                    .title
                    .strip_prefix("User service ")
                    .and_then(|s| s.split_whitespace().next())
                    .filter(|s| s.ends_with(".service"))
                    .map(|s| s.to_string());
                let mut hrow = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(if h.severity == "high" { t.accent_alert } else { t.accent_warn }))
                            .child(format!("[{}] {} — {}", h.severity.to_uppercase(), h.title, h.detail)),
                    );
                if let Some(svc_name) = svc_opt {
                    let svc_c = svc_name.clone();
                    hrow = hrow.child(
                        div()
                            .id(("btn-apply-dropin", hidx))
                            .flex_shrink_0()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_safe_tint))
                            .border_1()
                            .border_color(rgb(t.border_safe))
                            .text_xs()
                            .text_color(rgb(t.accent_safe))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let s = svc_c.clone();
                                this.spawn_bg_action(
                                    format!("Applied systemd hardening drop-in for {s}"),
                                    move |c| {
                                        let _ = c.apply_systemd_dropin(&s, true)?;
                                        Ok(())
                                    },
                                );
                            }))
                            .child("Apply Drop-In"),
                    );
                }
                pb = pb.child(hrow);
            }
            for vp in p.virtual_patches.iter().take(4) {
                pb = pb.child(div().text_xs().text_color(rgb(t.accent_safe)).child(format!("Virtual patch: {vp}")));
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
                    .child(format!("Active Auto-YARA vaccines: {}", snap.immune.vaccines.join(", "))),
            );
        }
        col = col.child(posture_box);

        // Section 5: Expanded Vault Shield (Linux Landlock + Flatpak/Snap + macOS Seatbelt + Custom Vault Folders)
        let backend_label = if snap.shield.backend.is_empty() {
            format!("Landlock v{}", snap.shield.landlock_abi)
        } else {
            snap.shield.backend.clone()
        };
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
                                    .child("Vault Shield (Proactive Zero-Day App & Dev-Agent Isolation)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(format!(
                                        "Backend: {backend_label}  ·  {} protected credential & persistence rules  ·  {} apps discovered (CLI: `scour shield --profile dev-agent -- npm install`)",
                                        snap.shield.vault_rules, snap.shield.apps.len()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-add-vault-deny")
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                let cur = this.snap.config.custom_vault_deny.clone();
                                this.open_custom_vault_picker(cur, cx);
                            }))
                            .child("+ Protect Folder"),
                    ),
            );

        if !snap.config.custom_vault_deny.is_empty() {
            let mut chips = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .px(px(16.))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(t.border_subtle))
                .child(div().text_xs().text_color(rgb(t.text_muted)).child("Custom vault folders:"));
            for (cidx, cp) in snap.config.custom_vault_deny.iter().enumerate() {
                let p_rm = cp.clone();
                chips = chips.child(
                    div()
                        .id(("rm-vault-deny", cidx))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_safe_tint))
                        .border_1()
                        .border_color(rgb(t.border_safe))
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let mut next = this.snap.config.custom_vault_deny.clone();
                            next.retain(|x| x != &p_rm);
                            this.spawn_bg_action("Updated custom vault deny list".into(), move |c| {
                                c.patch_config_json(serde_json::json!({ "custom_vault_deny": next }))
                            });
                        }))
                        .child(format!("{cp} ×")),
                );
            }
            shield_box = shield_box.child(chips);
        }

        if snap.shield.apps.is_empty() {
            shield_box = shield_box.child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child("No desktop launchers detected (use `scour shield --profile vault -- <cmd>` or `--profile dev-agent` in terminal)."),
            );
        } else {
            let app_limit = if self.show_all_shield_apps {
                snap.shield.apps.len()
            } else {
                10.min(snap.shield.apps.len())
            };
            for (idx, app) in snap.shield.apps.iter().take(app_limit).enumerate() {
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
                        .py(px(8.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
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
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(t.text_primary))
                                                .child(format!("{}  ·  {}", app.name, app.category)),
                                        )
                                        .when(!app.source.is_empty(), |el| {
                                            el.child(badge(app.source.clone(), t.text_muted, t.chip_bg, t.border_subtle))
                                        }),
                                )
                                .child(div().text_xs().text_color(rgb(t.text_muted)).child(app.desktop_id.clone())),
                        )
                        .child(
                            div()
                                .id(("btn-shield-app", idx))
                                .flex_shrink_0()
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
                                        format!("Enabled Vault Shield for {app_name}")
                                    } else {
                                        format!("Disabled Vault Shield for {app_name}")
                                    };
                                    this.spawn_bg_action(msg, move |c| c.set_app_shield(&id_c, next_state));
                                }))
                                .child(if app.shielded { "Shielded ✓" } else { "Enable Shield" }),
                        ),
                );
            }
            if snap.shield.apps.len() > 10 {
                let extra = snap.shield.apps.len() - 10;
                let expanded = self.show_all_shield_apps;
                shield_box = shield_box.child(
                    div()
                        .id("btn-toggle-shield-apps")
                        .px(px(16.))
                        .py(px(7.))
                        .border_t_1()
                        .border_color(rgb(t.border_subtle))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_all_shield_apps = !this.show_all_shield_apps;
                            cx.notify();
                        }))
                        .child(if expanded {
                            "Show fewer apps".to_string()
                        } else {
                            format!("Show all {} discovered apps (+{extra} more)", snap.shield.apps.len())
                        }),
                );
            }
        }
        col = col.child(shield_box);

        // Section 6: Live Process <-> Network Attack Graph & Active Outbound Guard (with C2 Threat-Intel Correlation)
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
                            .min_w(px(220.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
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
                                            .child("Live Process ↔ Network Attack Graph & Outbound Guard"),
                                    )
                                    .when(ng.url_db_correlated, |el| {
                                        el.child(badge("C2 Threat-Intel Live".into(), t.accent_safe, t.bg_safe_tint, t.border_safe))
                                    }),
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
                            .flex_shrink_0()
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
                                    format!("Switched Outbound Guard to {next_mode} mode (persisted)"),
                                    move |c| c.set_netgraph_policy(Some(next_mode), None, None),
                                );
                            }))
                            .child(if is_enforcing { "Mode: Enforce (Active Freeze)" } else { "Mode: Monitor" }),
                    ),
            );
        for (idx, conn) in ng.connections.iter().take(10).enumerate() {
            let comm_allow = conn.comm.clone();
            let comm_block = conn.comm.clone();
            net_box = net_box.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(if conn.risk_score >= 50 || conn.threat_feed.is_some() {
                                        t.accent_alert
                                    } else {
                                        t.text_primary
                                    }))
                                    .child(format!(
                                        "{}({}) ← {}({})  {} → {}:{}  [risk {} · {}]",
                                        conn.comm, conn.pid, conn.parent_comm, conn.ppid, conn.proto, conn.remote_addr, conn.remote_port, conn.risk_score, conn.policy_action
                                    )),
                            )
                            .when_some(conn.threat_feed.clone(), |el, feed| {
                                el.child(badge(format!("C2: {feed}"), t.accent_alert, t.bg_alert_tint, t.border_alert))
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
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

        // Section 7: Optional On-Device AI Threat Analyst + Warm llama-server control
        let srv_running = snap.ai_models.llama_server_running;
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
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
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
                                    .child("Optional On-Device AI Threat Analyst (Warm llama-server / GGUF / Ollama)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(format!(
                                        "llama-server={}  ·  llama-cli={}  ·  ollama={}{}",
                                        if srv_running {
                                            format!("WARM ({})", snap.ai_models.llama_server_model.as_deref().unwrap_or("active"))
                                        } else if snap.ai_models.llama_server_available {
                                            "ready".into()
                                        } else {
                                            "not installed".into()
                                        },
                                        if snap.ai_models.llama_cli_available { "detected" } else { "optional" },
                                        if snap.ai_models.ollama_available { "detected" } else { "optional" },
                                        "  ·  deterministic engines always own verdicts"
                                    )),
                            ),
                    )
                    .when(snap.ai_models.llama_server_available || srv_running, |el| {
                        let action = if srv_running { "stop-server" } else { "start-server" };
                        let first_installed = snap
                            .ai_models
                            .models
                            .iter()
                            .find(|m| m.installed)
                            .map(|m| m.id.clone())
                            .unwrap_or_else(|| "lfm2.5-1.2b".into());
                        el.child(
                            div()
                                .id("btn-llama-server-toggle")
                                .flex_shrink_0()
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .bg(rgb(if srv_running { t.bg_safe_tint } else { t.bg_raised }))
                                .border_1()
                                .border_color(rgb(if srv_running { t.border_safe } else { t.border_strong }))
                                .hover(move |s| s.bg(rgb(bg_hover)))
                                .text_xs()
                                .text_color(rgb(if srv_running { t.accent_safe } else { t.text_primary }))
                                .on_click(cx.listener(move |this, _, _, _| {
                                    let id = first_installed.clone();
                                    let msg = if srv_running {
                                        "Stopped warm llama-server".into()
                                    } else {
                                        format!("Started warm llama-server ({id})")
                                    };
                                    this.spawn_bg_action(msg, move |c| c.manage_ai_model(&id, action));
                                }))
                                .child(if srv_running { "Stop Warm Server" } else { "Start Warm Server" }),
                        )
                    }),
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

        col
    }
}

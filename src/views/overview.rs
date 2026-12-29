use crate::api::{self, AgentSnapshot, format_count, format_uptime};
use crate::icons::{self, icon};
use crate::theme::Theme;
use crate::views::{badge, telemetry_cell};
use crate::{ScourApp, Tab};
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, rgb};
use std::time::Duration;

impl ScourApp {
    pub fn render_overview(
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
            let mut actions = div().flex().flex_wrap().items_center().gap(px(10.));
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
                .child(
                    div()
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
                        .child(actions),
                )
                .child(self.render_host_switcher(t, cx));
        }

        let has_q = snap.status.quarantine_count > 0;
        let paused = snap.status.watch_paused;
        let bootstrapping = snap.status.updating && snap.status.signatures == 0;
        let (posture_bg, posture_border, posture_accent, posture_icon) = if has_q {
            (t.bg_alert_tint, t.border_alert, t.accent_alert, icons::SHIELD_ALERT)
        } else if paused || bootstrapping {
            (t.bg_warn_tint, t.border_warn, t.accent_warn, if paused { icons::PAUSE } else { icons::REFRESH })
        } else {
            (t.bg_safe_tint, t.border_safe, t.accent_safe, icons::SHIELD_CHECK)
        };

        let posture_title = if has_q {
            match snap.status.quarantine_count {
                1 => "1 threat isolated in quarantine".to_string(),
                n => format!("{n} threats isolated in quarantine"),
            }
        } else if paused {
            "Real-time watch paused (canaries still armed)".to_string()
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
        } else {
            format!("{} feeds active", snap.config.feeds.len())
        };

        let hero_btn_bg = if has_q { t.accent_alert_btn } else { t.accent_safe };
        let hero_btn_hover = if has_q { accent_alert_btn_hover } else { accent_safe_hover };
        let hero_btn_fg = if has_q { t.ink_on_alert } else { t.ink_on_safe };

        let mut col = div().flex().flex_col().gap(px(16.));

        // 1. Authoritative Posture Strip + Pause/Resume + Primary Action
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(14.))
                .px(px(18.))
                .py(px(15.))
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
                        .child(div().flex_shrink_0().mt(px(2.)).child(icon(posture_icon, 20., posture_accent)))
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
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id("btn-pause-watch")
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .px(px(10.))
                                .py(px(7.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .bg(rgb(t.bg_surface))
                                .border_1()
                                .border_color(rgb(t.border_strong))
                                .hover(move |s| s.bg(rgb(bg_raised)))
                                .text_xs()
                                .text_color(rgb(t.text_primary))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let next = !paused;
                                    this.apply_optimistic(|s| {
                                        s.status.watch_paused = next;
                                        s.config.watch_paused = next;
                                    }, cx);
                                    this.spawn_bg_action(
                                        if next {
                                            "Paused real-time file watch".into()
                                        } else {
                                            "Resumed real-time file watch".into()
                                        },
                                        move |c| c.set_watch_paused(next),
                                    );
                                }))
                                .child(icon(if paused { icons::PLAY } else { icons::PAUSE }, 12., t.text_secondary))
                                .child(if paused { "Resume" } else { "Pause" }),
                        )
                        .child(
                            div()
                                .id("btn-hero-action")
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
                ),
        );

        // Live async scan progress bar with Cancel Scan button
        if let Some(prog) = &snap.active_scan {
            let jid = prog.job_id.clone();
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
                            .flex_1()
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
                    )
                    .child(
                        div()
                            .id("btn-cancel-scan")
                            .flex_shrink_0()
                            .px(px(10.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_alert_tint))
                            .border_1()
                            .border_color(rgb(t.border_alert))
                            .text_xs()
                            .text_color(rgb(t.accent_alert))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let id = jid.clone();
                                this.spawn_bg_action("Requested scan cancellation".into(), move |c| {
                                    let _ = c.cancel_scan(&id)?;
                                    Ok(())
                                });
                            }))
                            .child("Cancel scan"),
                    ),
            );
        }

        // 2. Quick Action Strip (Quick Scan, Home Scan, Sanitize CDR, Export Report)
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("btn-quick-scan")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(11.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_surface))
                        .border_1()
                        .border_color(rgb(t.btn_sec_border))
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(|this, _, _, _| {
                            this.spawn_bg_action("Started Quick Scan (watched & persistence folders)".into(), |c| {
                                let _ = c.trigger_preset_scan("quick", false)?;
                                Ok(())
                            });
                        }))
                        .child(icon(icons::SCAN, 13., t.accent_safe))
                        .child("Quick Scan"),
                )
                .child(
                    div()
                        .id("btn-home-scan")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(11.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_surface))
                        .border_1()
                        .border_color(rgb(t.btn_sec_border))
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(|this, _, _, _| {
                            this.spawn_bg_action("Started Full Home Directory Scan".into(), |c| {
                                let _ = c.trigger_preset_scan("home", false)?;
                                Ok(())
                            });
                        }))
                        .child(icon(icons::FOLDER, 13., t.text_secondary))
                        .child("Scan Home"),
                )
                .child(
                    div()
                        .id("btn-open-cdr-tool")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(11.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_surface))
                        .border_1()
                        .border_color(rgb(t.btn_sec_border))
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(|this, _, _, cx| this.open_cdr_picker(cx)))
                        .child(icon(icons::FILE_CHECK, 13., t.accent_safe))
                        .child("Sanitize File (CDR)"),
                )
                .child(
                    div()
                        .id("btn-overview-export-md")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(11.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_surface))
                        .border_1()
                        .border_color(rgb(t.btn_sec_border))
                        .hover(move |s| s.bg(rgb(bg_raised)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(|this, _, _, cx| this.export_report_to_downloads("markdown", None, cx)))
                        .child(icon(icons::COPY, 13., t.text_secondary))
                        .child("Export Report"),
                ),
        );

        // 3. Unified hairline-divided Telemetry Strip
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
                .child(telemetry_cell("Files scanned", format_count(snap.status.files_scanned), t.text_primary, t))
                .child(telemetry_cell(
                    "Threats detected",
                    format_count(snap.status.threats_detected),
                    if snap.status.threats_detected > 0 { t.accent_alert } else { t.accent_safe },
                    t,
                ))
                .child(telemetry_cell(
                    "Quarantined",
                    snap.status.quarantine_count.to_string(),
                    if snap.status.quarantine_count > 0 { t.accent_alert } else { t.text_primary },
                    t,
                ))
                .child(telemetry_cell("Signatures", sig_metric, t.text_primary, t))
                .child(telemetry_cell(
                    "Quad-Family AI",
                    if !snap.config.ml_enabled {
                        "Off".to_string()
                    } else if snap.status.ml_loaded {
                        format!("{} + CNN", snap.status.ml_models.len())
                    } else {
                        "Script + CNN".to_string()
                    },
                    if snap.config.ml_enabled { t.accent_safe } else { t.text_muted },
                    t,
                )),
        );

        // 4. Autonomous Immune & Defense Strip (clickable -> Immune & EDR)
        let traps_tripped = snap.immune.traps.tripped > 0;
        let tm_endangered = snap.status.timemachine_endangered > 0;
        let edr_hot = snap.status.edr_alerts > 0;
        let pers_added = snap.status.persistence_added_count;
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
                .bg(rgb(if traps_tripped || tm_endangered { t.bg_alert_tint } else { t.bg_surface }))
                .border_1()
                .border_color(rgb(if traps_tripped || tm_endangered { t.border_alert } else { t.border_subtle }))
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
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .child(icon(
                                    icons::RADAR,
                                    15.,
                                    if traps_tripped || tm_endangered { t.accent_alert } else { t.accent_safe },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t.text_primary))
                                        .child("Immune & EDR"),
                                ),
                        )
                        .child(badge(
                            format!("{} canaries", snap.status.traps_armed),
                            if traps_tripped { t.accent_alert } else { t.text_secondary },
                            t.chip_bg,
                            t.border_subtle,
                        ))
                        .child(badge(
                            format!("{} snapshots", snap.status.timemachine_snapshots),
                            if tm_endangered { t.accent_alert } else { t.text_secondary },
                            t.chip_bg,
                            t.border_subtle,
                        ))
                        .child(badge(
                            if edr_hot { format!("{} EDR alerts", snap.status.edr_alerts) } else { "EDR clean".into() },
                            if edr_hot { t.accent_warn } else { t.accent_safe },
                            t.chip_bg,
                            t.border_subtle,
                        ))
                        .child(badge(
                            if snap.status.netgraph_mode == "enforce" {
                                "NetGuard: Enforce".into()
                            } else {
                                "NetGuard: Monitor".into()
                            },
                            if snap.status.netgraph_mode == "enforce" { t.accent_safe } else { t.text_secondary },
                            t.chip_bg,
                            t.border_subtle,
                        ))
                        .when(snap.status.sensor_connected, |el| {
                            el.child(badge("Kernel Sensor".into(), t.accent_safe, t.bg_safe_tint, t.border_safe))
                        })
                        .when(pers_added > 0, |el| {
                            el.child(badge(
                                format!("+{pers_added} persistence"),
                                t.accent_warn,
                                t.bg_warn_tint,
                                t.border_warn,
                            ))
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

        // 5. Tactile Drag-and-Drop Scan Strip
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
                                        .child("Drop files or folders anywhere onto this window, or click to browse (drop on Security Tools tab to CDR-sanitize)"),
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

        // 6. Watched Folders Table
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
                            .child(div().min_w_0().text_xs().text_color(rgb(t.text_primary)).child(path.clone())),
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
                                        .child(format!(
                                            "{}{}",
                                            watched.len(),
                                            if snap.status.usb_autoscan_enabled { " · USB auto-scan on" } else { "" }
                                        )),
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

        // 7. Multi-Host Agent Switcher
        col = col.child(self.render_host_switcher(t, cx));

        col
    }

    pub fn render_host_switcher(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let bg_raised = t.bg_raised;
        let bg_hover = t.bg_hover;
        let is_local = self.prefs.active_profile.is_none();

        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        let mut pills = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mr(px(4.))
                    .child(icon(icons::GLOBE, 14., t.text_muted))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_secondary))
                            .child("Agent host:"),
                    ),
            )
            .child(
                div()
                    .id("host-local")
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(rgb(if is_local { t.bg_raised } else { t.chip_bg }))
                    .border_1()
                    .border_color(rgb(if is_local { t.accent_safe } else { t.border_subtle }))
                    .hover(move |s| s.bg(rgb(bg_hover)))
                    .text_xs()
                    .text_color(rgb(t.text_primary))
                    .on_click(cx.listener(|this, _, _, cx| this.switch_to_local_agent(cx)))
                    .child("Local"),
            );

        for (idx, prof) in self.prefs.remote_profiles.iter().enumerate() {
            let active = self.prefs.active_profile.as_deref() == Some(prof.name.as_str());
            let name_c = prof.name.clone();
            let name_rm = prof.name.clone();
            pills = pills.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .bg(rgb(if active { t.bg_raised } else { t.chip_bg }))
                    .border_1()
                    .border_color(rgb(if active { t.accent_safe } else { t.border_subtle }))
                    .child(
                        div()
                            .id(("host-prof", idx))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.switch_to_profile(&name_c, cx);
                            }))
                            .child(format!("{} ({})", prof.name, prof.url)),
                    )
                    .child(
                        div()
                            .id(("host-rm", idx))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(t.text_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_remote_profile(&name_rm, cx);
                            }))
                            .child("×"),
                    ),
            );
        }

        bar = bar.child(pills).child(
            div()
                .id("btn-add-remote-clip")
                .flex_shrink_0()
                .px(px(9.))
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .bg(rgb(t.bg_raised))
                .border_1()
                .border_color(rgb(t.border_strong))
                .hover(move |s| s.bg(rgb(bg_raised)))
                .text_xs()
                .text_color(rgb(t.text_primary))
                .on_click(cx.listener(|this, _, _, cx| this.add_remote_from_clipboard(cx)))
                .child("+ Add Remote (from clipboard)"),
        );
        bar
    }
}

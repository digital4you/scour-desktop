use crate::api::{AgentSnapshot, FEED_CATALOG, URL_FEED_CATALOG};
use crate::icons::{self, icon};
use crate::theme::{self, ColorMode, DarkVariant, Theme};
use crate::views::{badge, toggle_switch};
use crate::ScourApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb};

impl ScourApp {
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
            .border_color(rgb(if active { t.accent_safe } else { t.border_subtle }))
            .hover(move |s| s.bg(rgb(bg_hover)))
            .text_xs()
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(rgb(if active { t.text_primary } else { t.text_secondary }))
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
            .border_color(rgb(if active { t.accent_safe } else { t.border_subtle }))
            .hover(move |s| s.bg(rgb(bg_hover)))
            .text_xs()
            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(rgb(if active { t.text_primary } else { t.text_secondary }))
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

    pub fn render_protection(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cfg = &snap.config;
        let cur_auto_q = cfg.auto_quarantine;
        let cur_strict = cfg.policy_strict;
        let cur_ml = cfg.ml_enabled;
        let cur_prompt = cfg.prompt_shield_enabled;
        let cur_url = cfg.url_check_enabled;
        let cur_traps = cfg.immune_traps_enabled;
        let cur_tm = cfg.timemachine_enabled;
        let cur_edr = cfg.edr_enabled;
        let cur_usb = cfg.usb_autoscan_enabled;
        let cur_auto_up = cfg.auto_update_enabled;
        let cur_delta = cfg.delta_cache_enabled;
        let ml_loaded = snap.status.ml_loaded;
        let ml_model_count = snap.status.ml_models.len();
        let bg_raised = t.bg_raised;
        let bg_hover = t.bg_hover;

        // Section 1: Engine Policy & Alerts (persisted in ~/.config/scour/agent.json)
        let mut policy_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));

        let row_shell = |top_border: bool, title: &str, desc: &str, right: gpui::AnyElement| {
            let mut r = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.));
            if top_border {
                r = r.border_t_1().border_color(rgb(t.border_subtle));
            }
            r.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child(title.to_string()))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child(desc.to_string())),
            )
            .child(right)
        };

        policy_table = policy_table
            .child(row_shell(
                false,
                "Automatic quarantine",
                "Isolate detected threats immediately as inert XOR-masked SCQR blobs (persisted across restarts).",
                toggle_switch("toggle-auto-q", cur_auto_q, t)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_auto_q;
                        this.apply_optimistic(|s| { s.config.auto_quarantine = next; s.status.auto_quarantine = next; }, cx);
                        this.spawn_bg_action("Saved automatic quarantine setting".into(), move |c| c.patch_policy(next, cur_strict));
                    }))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Strict content policy",
                "Flag VBA macros, PDF JavaScript, suspicious .lnk shortcuts, SVG scripts, listed URLs, and polyglots.",
                toggle_switch("toggle-strict", cur_strict, t)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_strict;
                        this.apply_optimistic(|s| { s.config.policy_strict = next; s.status.policy_strict = next; }, cx);
                        this.spawn_bg_action("Saved strict content policy".into(), move |c| c.patch_policy(cur_auto_q, next));
                    }))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Quad-Family AI Zero-Day Detection (Scour-ML v3 + MalConv-Nano)",
                if !cur_ml {
                    "Off — static ML disabled."
                } else if ml_loaded {
                    "10-specialist pure-Rust quad-family suite (LightGBM, CatBoost, Int8 MLP, PdfStruct, ApkStruct, Script v3 + embedded 71 KiB MalConv-Nano Byte-CNN + x86_64 Micro-Emulator)."
                } else {
                    "Embedded Scour-Script v3 + MalConv-Nano Byte-CNN active; run feed update to add full PE/ELF/PDF/APK suite."
                },
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(badge(
                        if !cur_ml { "Off".into() } else if ml_loaded { format!("{ml_model_count} + CNN") } else { "Built-in active".into() },
                        if cur_ml { t.accent_safe } else { t.text_muted },
                        if cur_ml { t.bg_safe_tint } else { t.chip_bg },
                        if cur_ml { t.border_safe } else { t.border_subtle },
                    ))
                    .child(toggle_switch("toggle-ml-zeroday", cur_ml, t).on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_ml;
                        this.apply_optimistic(|s| { s.config.ml_enabled = next; s.status.ml_enabled = next; }, cx);
                        this.spawn_bg_action("Saved AI zero-day setting".into(), move |c| c.patch_ml_enabled(next));
                    })))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "AI / RAG Prompt-Injection & Stego Firewall",
                "Block invisible Unicode Tag ASCII smuggling (U+E0000), BiDi Trojan Source overrides, and hidden document prompt injections on scanned files.",
                toggle_switch("toggle-prompt-shield", cur_prompt, t)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_prompt;
                        this.apply_optimistic(|s| { s.config.prompt_shield_enabled = next; s.status.prompt_shield_enabled = next; }, cx);
                        this.spawn_bg_action("Saved Prompt-Injection Shield setting".into(), move |c| {
                            c.patch_config_json(serde_json::json!({ "prompt_shield_enabled": next }))
                        });
                    }))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Local Offline URL & C2 Threat Intelligence",
                "Maintain a local memory-mapped urls.scurl database (CERT Polska, Feodo C2 IPs, etc.) for zero-cloud file URL checks and Attack Graph C2 correlation.",
                toggle_switch("toggle-url-check", cur_url, t)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_url;
                        this.apply_optimistic(|s| { s.config.url_check_enabled = next; s.status.url_check_enabled = next; }, cx);
                        this.spawn_bg_action("Saved local URL protection setting".into(), move |c| {
                            c.patch_config_json(serde_json::json!({ "url_check_enabled": next }))
                        });
                    }))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Active Immune Traps, Time-Machine & Behavioral EDR",
                "Canaries & honey-credentials · BLAKE3 clean document snapshots · live /proc & kernel sensor EDR.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex().items_center().gap(px(4.)).child(div().text_xs().text_color(rgb(t.text_muted)).child("Traps")).child(
                        toggle_switch("toggle-immune-traps", cur_traps, t).on_click(cx.listener(move |this, _, _, cx| {
                            let next = !cur_traps;
                            this.apply_optimistic(|s| { s.config.immune_traps_enabled = next; s.status.immune_traps_enabled = next; }, cx);
                            this.spawn_bg_action("Saved Immune Traps setting".into(), move |c| c.patch_immune_toggles(next, cur_tm, cur_edr));
                        }))
                    ))
                    .child(div().flex().items_center().gap(px(4.)).child(div().text_xs().text_color(rgb(t.text_muted)).child("TM")).child(
                        toggle_switch("toggle-timemachine", cur_tm, t).on_click(cx.listener(move |this, _, _, cx| {
                            let next = !cur_tm;
                            this.apply_optimistic(|s| { s.config.timemachine_enabled = next; s.status.timemachine_enabled = next; }, cx);
                            this.spawn_bg_action("Saved Time-Machine setting".into(), move |c| c.patch_immune_toggles(cur_traps, next, cur_edr));
                        }))
                    ))
                    .child(div().flex().items_center().gap(px(4.)).child(div().text_xs().text_color(rgb(t.text_muted)).child("EDR")).child(
                        toggle_switch("toggle-edr", cur_edr, t).on_click(cx.listener(move |this, _, _, cx| {
                            let next = !cur_edr;
                            this.apply_optimistic(|s| { s.config.edr_enabled = next; s.status.edr_enabled = next; }, cx);
                            this.spawn_bg_action("Saved EDR setting".into(), move |c| c.patch_immune_toggles(cur_traps, cur_tm, next));
                        }))
                    ))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Removable Media (USB) Auto-Scan",
                "Automatically scan newly mounted USB drives under /media, /run/media, and macOS /Volumes.",
                toggle_switch("toggle-usb-scan", cur_usb, t)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_usb;
                        this.apply_optimistic(|s| { s.config.usb_autoscan_enabled = next; s.status.usb_autoscan_enabled = next; }, cx);
                        this.spawn_bg_action("Saved USB auto-scan setting".into(), move |c| {
                            c.patch_config_json(serde_json::json!({ "usb_autoscan_enabled": next }))
                        });
                    }))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Automatic Periodic Feed Updates",
                "Refresh signature, ML, and URL feeds automatically in the background without interrupting scans.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children([("1h", 60u64), ("6h", 360u64), ("24h", 1440u64)].into_iter().map(|(lbl, mins)| {
                        let active = cfg.update_interval_mins == mins;
                        div()
                            .id(format!("up-int-{mins}"))
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .bg(rgb(if active { t.bg_raised } else { t.chip_bg }))
                            .border_1()
                            .border_color(rgb(if active { t.accent_safe } else { t.border_subtle }))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_optimistic(|s| { s.config.update_interval_mins = mins; s.status.update_interval_mins = mins; }, cx);
                                this.spawn_bg_action(format!("Set auto-update interval to {lbl}"), move |c| {
                                    c.patch_config_json(serde_json::json!({ "update_interval_mins": mins }))
                                });
                            }))
                            .child(lbl)
                    }))
                    .child(toggle_switch("toggle-auto-update", cur_auto_up, t).on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_auto_up;
                        this.apply_optimistic(|s| { s.config.auto_update_enabled = next; s.status.auto_update_enabled = next; }, cx);
                        this.spawn_bg_action("Saved auto-update setting".into(), move |c| {
                            c.patch_config_json(serde_json::json!({ "auto_update_enabled": next }))
                        });
                    })))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Scheduled Quick Scans & Delta Result Cache",
                "Run periodic unattended quick scans on watched folders, and keep clean all-match results across DB updates.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children([("Off", 0u64), ("Daily", 24u64), ("Weekly", 168u64)].into_iter().map(|(lbl, hrs)| {
                        let active = cfg.scheduled_scan_hours == hrs;
                        div()
                            .id(format!("sched-{hrs}"))
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .bg(rgb(if active { t.bg_raised } else { t.chip_bg }))
                            .border_1()
                            .border_color(rgb(if active { t.accent_safe } else { t.border_subtle }))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_optimistic(|s| { s.config.scheduled_scan_hours = hrs; s.status.scheduled_scan_hours = hrs; }, cx);
                                this.spawn_bg_action(format!("Set scheduled quick scan to {lbl}"), move |c| {
                                    c.patch_config_json(serde_json::json!({ "scheduled_scan_hours": hrs }))
                                });
                            }))
                            .child(lbl)
                    }))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).ml(px(4.)).child("Delta"))
                    .child(toggle_switch("toggle-delta-cache", cur_delta, t).on_click(cx.listener(move |this, _, _, cx| {
                        let next = !cur_delta;
                        this.apply_optimistic(|s| s.config.delta_cache_enabled = next, cx);
                        this.spawn_bg_action("Saved delta result cache setting".into(), move |c| {
                            c.patch_config_json(serde_json::json!({ "delta_cache_enabled": next }))
                        });
                    })))
                    .into_any_element(),
            ))
            .child(row_shell(
                true,
                "Desktop notifications & System Tray",
                "Show alerts when threats are caught (even when closed) and maintain a system tray status indicator.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child("Alerts"))
                    .child(toggle_switch("toggle-desktop-notif", self.prefs.notifications, t).on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_desktop_notifications(cx);
                    })))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child("Tray"))
                    .child(toggle_switch("toggle-tray", self.prefs.tray_enabled, t).on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_tray_enabled(cx);
                    })))
                    .into_any_element(),
            ));

        // Section 2: Exclusions & Trusted Hashes Allowlist
        let mut excl_box = div()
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
                    .py(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Exclusions & Trusted File Hashes"))
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child(format!(
                                "{} excluded path/pattern(s)  ·  {} persistently trusted BLAKE3 hash(es)",
                                cfg.excludes.len(), cfg.trusted_hashes.len()
                            ))),
                    )
                    .child(
                        div()
                            .id("btn-add-exclude")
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
                                let cur = this.snap.config.excludes.clone();
                                this.open_exclude_folder_picker(cur, cx);
                            }))
                            .child("+ Exclude Folder"),
                    ),
            );
        for (idx, ex) in cfg.excludes.iter().enumerate() {
            let rm_ex = ex.clone();
            excl_box = excl_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(div().text_xs().text_color(rgb(t.text_primary)).child(format!("Exclude: {ex}")))
                    .child(
                        div()
                            .id(("rm-exclude", idx))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(t.accent_alert))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let mut next = this.snap.config.excludes.clone();
                                next.retain(|x| x != &rm_ex);
                                this.spawn_bg_action("Removed exclusion".into(), move |c| {
                                    c.patch_config_json(serde_json::json!({ "excludes": next }))
                                });
                            }))
                            .child("Remove"),
                    ),
            );
        }
        for (idx, th) in cfg.trusted_hashes.iter().enumerate() {
            let rm_th = th.clone();
            excl_box = excl_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(div().text_xs().text_color(rgb(t.accent_safe)).child(format!("Trusted BLAKE3: {}", &th[..th.len().min(32)])))
                    .child(
                        div()
                            .id(("rm-trusted", idx))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(t.accent_alert))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let mut next = this.snap.config.trusted_hashes.clone();
                                next.retain(|x| x != &rm_th);
                                this.spawn_bg_action("Revoked trusted hash".into(), move |c| {
                                    c.patch_config_json(serde_json::json!({ "trusted_hashes": next }))
                                });
                            }))
                            .child("Revoke"),
                    ),
            );
        }

        // Section 3: SIEM / Webhook / JSONL Audit Log
        let audit_box = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle))
            .child(
                div()
                    .min_w(px(220.))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Webhook Alerts & JSONL / Syslog Audit Sink"))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child(format!(
                        "Webhook: {}  ·  Audit log: {}",
                        cfg.webhook_url.as_deref().unwrap_or("none"),
                        cfg.audit_log_path.as_deref().unwrap_or("none")
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("btn-set-webhook-clip")
                            .px(px(9.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_raised))
                            .border_1()
                            .border_color(rgb(t.border_strong))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| this.set_webhook_from_clipboard(cx)))
                            .child("Set Webhook (clipboard)"),
                    )
                    .child(
                        div()
                            .id("btn-enable-audit-jsonl")
                            .px(px(9.))
                            .py(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_raised))
                            .border_1()
                            .border_color(rgb(t.border_strong))
                            .hover(move |s| s.bg(rgb(bg_hover)))
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_default_audit_log(cx)))
                            .child(if cfg.audit_log_path.is_some() { "Disable JSONL Log" } else { "Enable JSONL Log" }),
                    ),
            );

        // Section 4: Appearance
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
                    .py(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Color mode"))
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child("Choose Dark, Daylight Light, or follow your desktop appearance.")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(self.mode_segment_button("mode-dark", "Dark", ColorMode::Dark, t, cx))
                            .child(self.mode_segment_button("mode-light", "Light", ColorMode::Light, t, cx))
                            .child(self.mode_segment_button("mode-system", "System", ColorMode::System, t, cx)),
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
                    .py(px(12.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Dark theme"))
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child("Elevated Slate (default) or neutral Native Graphite.")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(self.dark_variant_button("dark-slate", "Elevated Slate", theme::SLATE.bg_surface, DarkVariant::Slate, t, cx))
                            .child(self.dark_variant_button("dark-graphite", "Native Graphite", theme::GRAPHITE.bg_surface, DarkVariant::Graphite, t, cx)),
                    ),
            );

        // Section 5: Signature & ML Feeds
        let mut feeds_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));
        for (idx, item) in FEED_CATALOG.iter().enumerate() {
            let enabled = cfg.feeds.iter().any(|f| f.eq_ignore_ascii_case(item.id));
            let feed_id = item.id;
            let feed_name = item.name;
            let live_status = snap.status.feed_status.iter().find(|fs| fs.id.eq_ignore_ascii_case(item.id));
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(16.))
                .py(px(11.))
                .hover(move |s| s.bg(rgb(bg_raised)));
            if idx > 0 {
                row = row.border_t_1().border_color(rgb(t.border_subtle));
            }
            let mut title_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child(item.name))
                .child(badge(item.license.into(), t.text_muted, t.chip_bg, t.border_subtle));
            if let Some(fs) = live_status {
                if fs.verified {
                    let vlabel = fs.verification.as_deref().map(|v| format!("{} verified", v.to_ascii_uppercase())).unwrap_or_else(|| "Verified".into());
                    title_row = title_row.child(badge(vlabel, t.accent_safe, t.bg_safe_tint, t.border_safe));
                } else if matches!(fs.status.as_str(), "missing_dependency" | "error") {
                    let wlabel = fs.detail.clone().unwrap_or_else(|| fs.status.replace('_', " "));
                    title_row = title_row.child(badge(wlabel, t.accent_warn, t.bg_warn_tint, t.border_warn));
                }
            }
            feeds_table = feeds_table.child(
                row.child(
                    div().min_w_0().flex_1().flex().flex_col().gap(px(3.))
                        .child(title_row)
                        .child(div().text_xs().text_color(rgb(t.text_muted)).child(item.summary)),
                )
                .child(toggle_switch(format!("toggle-feed-{idx}"), enabled, t).on_click(cx.listener(move |this, _, _, cx| {
                    let mut next = this.snap.config.feeds.clone();
                    if enabled { next.retain(|f| !f.eq_ignore_ascii_case(feed_id)); } else { next.push(feed_id.to_string()); }
                    let opt = next.clone();
                    this.apply_optimistic(|s| s.config.feeds = opt, cx);
                    let action = if enabled { "Disabled" } else { "Enabled" };
                    this.spawn_bg_action(format!("{action} {feed_name} (saved)"), move |c| c.patch_feeds(&next));
                }))),
            );
        }

        // Section 6: URL & C2 Blocklist Feeds
        let mut url_feeds_table = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(t.border_subtle));
        for (idx, item) in URL_FEED_CATALOG.iter().enumerate() {
            let enabled = cfg.url_feeds.iter().any(|f| f.eq_ignore_ascii_case(item.id));
            let fid = item.id;
            let fname = item.name;
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(16.))
                .py(px(10.))
                .hover(move |s| s.bg(rgb(bg_raised)));
            if idx > 0 {
                row = row.border_t_1().border_color(rgb(t.border_subtle));
            }
            url_feeds_table = url_feeds_table.child(
                row.child(
                    div().min_w_0().flex_1().flex().flex_col().gap(px(3.))
                        .child(
                            div().flex().items_center().gap(px(8.))
                                .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child(item.name))
                                .child(badge(item.license.into(), t.text_muted, t.chip_bg, t.border_subtle)),
                        )
                        .child(div().text_xs().text_color(rgb(t.text_muted)).child(item.summary)),
                )
                .child(toggle_switch(format!("toggle-url-feed-{idx}"), enabled, t).on_click(cx.listener(move |this, _, _, cx| {
                    let mut next = this.snap.config.url_feeds.clone();
                    if enabled { next.retain(|f| !f.eq_ignore_ascii_case(fid)); } else { next.push(fid.to_string()); }
                    let opt = next.clone();
                    this.apply_optimistic(|s| s.config.url_feeds = opt, cx);
                    let act = if enabled { "Disabled" } else { "Enabled" };
                    this.spawn_bg_action(format!("{act} URL feed {fname}"), move |c| {
                        c.patch_config_json(serde_json::json!({ "url_feeds": next }))
                    });
                }))),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().flex().flex_col().gap(px(8.)).child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Engine policy (persisted)")).child(policy_table))
            .child(excl_box)
            .child(audit_box)
            .child(div().flex().flex_col().gap(px(8.)).child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Appearance")).child(appearance_table))
            .child(
                div().flex().flex_col().gap(px(8.))
                    .child(
                        div().flex().flex_wrap().items_center().justify_between().gap(px(8.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Signature & AI threat-intelligence feeds"))
                            .child(
                                div()
                                    .id("btn-feeds-update-inline")
                                    .flex().items_center().gap(px(6.)).px(px(10.)).py(px(5.)).rounded(px(5.)).cursor_pointer()
                                    .bg(rgb(t.bg_surface)).border_1().border_color(rgb(t.btn_sec_border))
                                    .hover(move |s| s.bg(rgb(bg_raised)))
                                    .text_xs().text_color(rgb(t.text_primary))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.spawn_bg_action("Started signature & URL feed update".into(), |c| c.trigger_update());
                                    }))
                                    .child(icon(icons::REFRESH, 12., t.accent_safe))
                                    .child(if snap.status.updating { "Updating..." } else { "Update now" }),
                            ),
                    )
                    .child(feeds_table),
            )
            .child(
                div().flex().flex_col().gap(px(8.))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Local URL & C2 blocklist feeds (urls.scurl)"))
                    .child(url_feeds_table),
            )
    }
}

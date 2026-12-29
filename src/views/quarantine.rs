use crate::api::{AgentSnapshot, QuarantineEntry, format_bytes, format_relative_time};
use crate::icons::{self, icon};
use crate::theme::Theme;
use crate::{ScourApp, Tab};
use gpui::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, rgb};

impl ScourApp {
    pub fn render_quarantine(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total_bytes: u64 = snap.quarantine.iter().map(|q| q.size).sum();
        let bg_raised = t.bg_raised;
        let mut col = div().flex().flex_col().gap(px(14.));

        // Summary + Export Report header
        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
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
                )
                .when(!snap.quarantine.is_empty(), |el| {
                    el.child(
                        div()
                            .id("btn-export-vault-report")
                            .flex()
                            .items_center()
                            .gap(px(5.))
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
                                this.export_report_to_downloads("markdown", None, cx);
                            }))
                            .child(icon(icons::COPY, 12., t.text_secondary))
                            .child("Export Incident Report"),
                    )
                }),
        );

        // Deep Forensic Inspector Drawer (if requested for a quarantined item)
        if let Some((label, insp)) = &self.inspection {
            let tlsh = insp.hashes.get("tlsh").and_then(|v| v.as_str()).unwrap_or("—");
            let ssdeep = insp.hashes.get("ssdeep").and_then(|v| v.as_str()).unwrap_or("—");
            let imphash = insp.hashes.get("imphash").and_then(|v| v.as_str()).unwrap_or("—");
            let cnn_line = insp.byte_cnn.as_ref().map(|c| {
                format!(
                    "MalConv-Nano Byte-CNN: {:.1}% (dominant region: {})",
                    c.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0) * 100.0,
                    c.get("top_region").and_then(|v| v.as_str()).unwrap_or("—")
                )
            });
            let ml_line = insp.ml.as_ref().map(|m| {
                format!(
                    "Static ML ({}): {:.1}%",
                    m.get("model").and_then(|v| v.as_str()).unwrap_or("ml"),
                    m.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0) * 100.0,
                )
            });
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(5.))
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
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.text_primary))
                                .child(format!(
                                    "Forensic Inspector — {label}{}",
                                    if insp.cdr_supported { "  ·  CDR Disarm Supported" } else { "" }
                                )),
                        )
                        .child(
                            div()
                                .id("btn-close-inspect")
                                .cursor_pointer()
                                .text_xs()
                                .text_color(rgb(t.text_muted))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Ok(mut g) = this.shared.inspection.lock() {
                                        *g = None;
                                    }
                                    this.inspection = None;
                                    cx.notify();
                                }))
                                .child("Close"),
                        ),
                )
                .child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!("SHA-256: {}", insp.sha256)))
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(format!("TLSH: {tlsh}  ·  ssdeep: {ssdeep}  ·  imphash: {imphash}")));
            if let Some(cl) = cnn_line {
                panel = panel.child(div().text_xs().text_color(rgb(t.accent_warn)).child(cl));
            }
            if let Some(ml) = ml_line {
                panel = panel.child(div().text_xs().text_color(rgb(t.accent_warn)).child(ml));
            }
            if insp.prompt_shield.suspicious || insp.prompt_shield.invisible_chars > 0 || insp.prompt_shield.bidi_controls > 0 {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent_alert))
                        .child(format!(
                            "Prompt Shield: score {:.2} · {} invisible chars · {} BiDi overrides{}",
                            insp.prompt_shield.score,
                            insp.prompt_shield.invisible_chars,
                            insp.prompt_shield.bidi_controls,
                            insp.prompt_shield
                                .decoded_tag_payload
                                .as_deref()
                                .map(|s| format!(" · hidden payload: {s:?}"))
                                .unwrap_or_default()
                        )),
                );
            }
            col = col.child(panel);
        }

        // Layer 7B AI SOC Dossier panel
        if let Some((label, dossier)) = &self.soc_dossier {
            let sev_col = if dossier.severity == "high" { t.accent_alert } else { t.accent_warn };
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
                                        .child(format!("AI SOC Threat Dossier — {label} [{}]", dossier.severity.to_uppercase())),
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
                .child(div().text_xs().text_color(rgb(t.text_primary)).child(dossier.summary.clone()))
                .child(div().text_xs().text_color(rgb(t.accent_warn)).child(format!("MITRE ATT&CK: {}", dossier.mitre_tactics.join(" · "))));
            for rec in &dossier.recommendations {
                panel = panel.child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!("• {rec}")));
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
                        .child(format!("Local AI ({}): {llm}", dossier.llm_model.as_deref().unwrap_or("LLM"))),
                );
            }
            col = col.child(panel);
        }

        // Layer 7A Auto-YARA Vaccine synthesis receipt
        if let Some(vac) = &self.vaccine {
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(if vac.verified_zero_fp { t.bg_safe_tint } else { t.bg_warn_tint }))
                    .border_1()
                    .border_color(rgb(if vac.verified_zero_fp { t.border_safe } else { t.border_warn }))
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
                        el.child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!("Saved & compiling into engine: {sp}")))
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
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Quarantine vault is empty"))
                    .child(div().text_xs().text_color(rgb(t.text_muted)).child("Any threat caught by real-time watch or on-demand scans will be isolated here.")),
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
        let id_inspect = q.id.clone();
        let id_disarm = q.id.clone();
        let id_trust = q.id.clone();
        let id_restore = q.id.clone();
        let id_confirm = q.id.clone();
        let id_arm = q.id.clone();
        let id_soc = q.id.clone();
        let id_vac = q.id.clone();
        let id_det = q.id.clone();
        let fname_insp = q.filename.clone();
        let fname_soc = q.filename.clone();
        let confirming = self.pending_delete.as_deref() == Some(q.id.as_str());
        let sigs = if q.matches.is_empty() { q.verdict.clone() } else { q.matches.join(", ") };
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
                            this.spawn_bg_action("Permanently deleted quarantined file".into(), move |c| c.delete_quarantine(&id));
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
                        .id(SharedString::from(format!("insp-{idx}")))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_inspect.clone();
                            let label = fname_insp.clone();
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            std::thread::spawn(move || match client.inspect_quarantine(&id) {
                                Ok(i) => shared.set_inspection(label, i),
                                Err(e) => shared.set_banner(false, format!("Inspect failed: {e:#}")),
                            });
                        }))
                        .child("Inspect"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("disarm-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_safe_tint))
                        .border_1()
                        .border_color(rgb(t.border_safe))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.accent_safe))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_disarm.clone();
                            let client = this.client.clone();
                            let shared = this.shared.clone();
                            std::thread::spawn(move || match client.disarm_and_restore_quarantine(&id, false) {
                                Ok(r) => shared.set_banner(
                                    true,
                                    format!("CDR disarmed & restored clean copy -> {} ({} actions)", r.restored_clean_path, r.cdr.actions.len()),
                                ),
                                Err(e) => shared.set_banner(false, format!("CDR disarm unsupported/failed: {e:#}")),
                            });
                        }))
                        .child(icon(icons::FILE_CHECK, 12., t.accent_safe))
                        .child("Disarm & Restore"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("soc-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(5.))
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
                        .py(px(5.))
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
                                            if ok { format!("Created verified Zero-FP vaccine {name}") } else { format!("Vaccine {name} rejected by Zero-FP gate") },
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
                        .py(px(5.))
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
                                        let msg = format!("Detonation verdict: {} (score {}, {} ms)", rep.verdict.to_uppercase(), rep.score, rep.elapsed_ms);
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
                        .id(SharedString::from(format!("trust-{idx}")))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_raised))
                        .border_1()
                        .border_color(rgb(t.border_strong))
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .on_click(cx.listener(move |this, _, _, _| {
                            let id = id_trust.clone();
                            this.spawn_bg_action("Restored & permanently trusted file hash".into(), move |c| c.restore_and_trust_quarantine(&id));
                        }))
                        .child("Restore & Trust"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("restore-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(5.))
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
                            this.spawn_bg_action("Restored file from quarantine".into(), move |c| c.restore_quarantine(&id));
                        }))
                        .child(icon(icons::ROTATE_CCW, 12., t.text_secondary))
                        .child("Restore"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("delete-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(rgb(t.bg_alert_tint))
                        .border_1()
                        .border_color(rgb(t.border_alert))
                        .hover(move |s| s.bg(rgb(accent_alert_btn)).text_color(rgb(ink_on_alert)))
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
                .child(div().flex_shrink_0().mt(px(2.)).child(icon(icons::SHIELD_ALERT, 16., t.accent_alert)))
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
                                .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.accent_alert)).child(sigs))
                                .child(div().text_xs().text_color(rgb(t.text_muted)).child(format_relative_time(q.quarantined_at))),
                        )
                        .child(div().text_xs().text_color(rgb(t.text_primary)).child(q.original_path.clone()))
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
}

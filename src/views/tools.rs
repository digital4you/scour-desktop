use crate::api::{AgentSnapshot, format_bytes};
use crate::icons::{self, icon};
use crate::theme::Theme;
use crate::views::badge;
use crate::ScourApp;
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb};

impl ScourApp {
    pub fn render_tools(
        &self,
        snap: &AgentSnapshot,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bg_hover = t.bg_hover;
        let bg_raised = t.bg_raised;
        let mut col = div().flex().flex_col().gap(px(18.));

        // 1. Pure-Rust CDR File Sanitizer (Disarm & Reconstruct)
        let mut cdr_box = div()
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
                            .min_w(px(230.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(icon(icons::FILE_CHECK, 15., t.accent_safe))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Content Disarm & Reconstruction (CDR Sanitizer)")),
                            )
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child(
                                "Rebuilds untrusted PDFs, DOCX/XLSX/PPTX, ODT/ODS/ODP, PNG/JPEG/WebP, SVG/HTML, ZIP archives, and text into provably safe `.clean.*` copies (drop any file on this tab!)."
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("btn-cdr-strict-toggle")
                                    .px(px(9.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(if self.cdr_strict { t.bg_warn_tint } else { t.bg_raised }))
                                    .border_1()
                                    .border_color(rgb(if self.cdr_strict { t.border_warn } else { t.border_strong }))
                                    .text_xs()
                                    .text_color(rgb(if self.cdr_strict { t.accent_warn } else { t.text_secondary }))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cdr_strict = !this.cdr_strict;
                                        cx.notify();
                                    }))
                                    .child(if self.cdr_strict { "Strict: ON" } else { "Strict: Off" }),
                            )
                            .child(
                                div()
                                    .id("btn-cdr-pick")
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
                                    .on_click(cx.listener(|this, _, _, cx| this.open_cdr_picker(cx)))
                                    .child("Sanitize file..."),
                            ),
                    ),
            );
        if let Some(res) = &self.last_cdr {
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
                        .text_color(rgb(t.accent_safe))
                        .child(format!(
                            "Clean copy written: {}  ({} · {} → {})",
                            if res.output_path.is_empty() { &res.restored_clean_path } else { &res.output_path },
                            res.cdr.format.to_uppercase(),
                            format_bytes(res.cdr.original_size as u64),
                            format_bytes(res.cdr.sanitized_size as u64)
                        )),
                )
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(format!(
                    "Original BLAKE3 {}  →  Clean BLAKE3 {}",
                    &res.cdr.original_blake3[..res.cdr.original_blake3.len().min(16)],
                    &res.cdr.sanitized_blake3[..res.cdr.sanitized_blake3.len().min(16)]
                )));
            if !res.cdr.actions.is_empty() {
                body = body.child(div().text_xs().text_color(rgb(t.text_primary)).child(format!("Actions: {}", res.cdr.actions.join(" · "))));
            }
            cdr_box = cdr_box.child(body);
        }
        col = col.child(cdr_box);

        // 2. Local Zero-Cloud URL & Phishing Inspector (Unwraps SafeLinks / Proofpoint offline!)
        let mut url_box = div()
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
                            .min_w(px(230.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(icon(icons::LINK, 15., t.accent_safe))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Local Offline URL & Phishing Inspector"))
                                    .child(badge(
                                        if snap.status.url_db_loaded { "urls.scurl loaded".into() } else { "Heuristics + Unwrapper".into() },
                                        if snap.status.url_db_loaded { t.accent_safe } else { t.text_muted },
                                        if snap.status.url_db_loaded { t.bg_safe_tint } else { t.chip_bg },
                                        if snap.status.url_db_loaded { t.border_safe } else { t.border_subtle },
                                    )),
                            )
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child(
                                "100% local — no URL is ever sent over the network. Unwraps Microsoft SafeLinks, Proofpoint, Google & Slack redirects and scores phishing signals."
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("btn-url-clip")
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
                                    .on_click(cx.listener(|this, _, _, cx| this.check_url_from_clipboard(cx)))
                                    .child("Check URL from Clipboard"),
                            )
                            .child(
                                div()
                                    .id("btn-url-demo")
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
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.check_url_string("https://nam02.safelinks.protection.outlook.com/?url=https%3A%2F%2Fbank.example%403232235777%2Flogin.exe".into());
                                    }))
                                    .child("Test SafeLink Demo"),
                            ),
                    ),
            );
        if let Some(u) = &self.last_url_check {
            let r = &u.result;
            let is_bad = r.status == "listed" || r.suspicious;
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
                        .text_color(rgb(if is_bad { t.accent_alert } else { t.accent_safe }))
                        .child(format!(
                            "Verdict: {} {}  ·  Heuristic score {}  ·  {} level(s) unwrapped",
                            r.status.to_uppercase(),
                            if r.suspicious { "(SUSPICIOUS)" } else { "" },
                            r.score,
                            r.levels.len()
                        )),
                );
            for lv in &r.levels {
                let sigs: String = lv
                    .signals
                    .iter()
                    .map(|s| format!("{} (+{})", s.id, s.weight))
                    .collect::<Vec<_>>()
                    .join(", ");
                let hits: String = lv
                    .hits
                    .iter()
                    .map(|h| format!("LISTED[{} {}]", h.feed, h.kind))
                    .collect::<Vec<_>>()
                    .join(", ");
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(if !lv.hits.is_empty() || lv.score >= 4 { t.accent_warn } else { t.text_secondary }))
                        .child(format!(
                            "L{}{}: {}  {}{}",
                            lv.depth,
                            lv.via.as_deref().map(|v| format!(" via {v}")).unwrap_or_default(),
                            lv.canonical.as_deref().unwrap_or(&lv.input),
                            if !hits.is_empty() { format!("  {hits}") } else { String::new() },
                            if !sigs.is_empty() { format!("  [{sigs}]") } else { String::new() }
                        )),
                );
            }
            url_box = url_box.child(body);
        }
        col = col.child(url_box);

        // 3. AI / RAG Prompt-Injection & Invisible Steganography Scanner
        let mut prompt_box = div()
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
                            .min_w(px(230.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(icon(icons::SPARKLES, 15., t.accent_safe))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("AI / RAG Prompt-Injection & Stego Firewall")),
                            )
                            .child(div().text_xs().text_color(rgb(t.text_muted)).child(
                                "Inspect documents or copied text before feeding them to an AI agent. Detects U+E0000 Unicode Tag smuggling, BiDi Trojan Source, hidden white text, and jailbreaks."
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("btn-prompt-clip")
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
                                    .on_click(cx.listener(|this, _, _, cx| this.check_prompt_clipboard(cx)))
                                    .child("Check Clipboard Text"),
                            )
                            .child(
                                div()
                                    .id("btn-prompt-file")
                                    .px(px(10.))
                                    .py(px(6.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.side_scan_bg))
                                    .border_1()
                                    .border_color(rgb(t.side_scan_border))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.side_scan_fg))
                                    .on_click(cx.listener(|this, _, _, cx| this.open_prompt_file_picker(cx)))
                                    .child("Inspect File..."),
                            ),
                    ),
            );
        if let Some((label, pr)) = &self.last_prompt_check {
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
                        .text_color(rgb(if pr.alert { t.accent_alert } else if pr.suspicious { t.accent_warn } else { t.accent_safe }))
                        .child(format!(
                            "{label}: {}  (score {:.2} · {} invisible chars · {} BiDi overrides · {} hidden channel hits)",
                            if pr.alert { "PROMPT INJECTION / STEGO ALERT" } else if pr.suspicious { "SUSPICIOUS" } else { "CLEAN" },
                            pr.score, pr.invisible_chars, pr.bidi_controls, pr.hidden_channel_hits
                        )),
                );
            if let Some(decoded) = &pr.decoded_tag_payload {
                body = body.child(div().text_xs().text_color(rgb(t.accent_alert)).child(format!("Decoded hidden Unicode Tag payload: {decoded:?}")));
            }
            for f in pr.findings.iter().take(6) {
                body = body.child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!("[{}/{}] {} (+{:.2})", f.category, f.channel, f.detail, f.weight)));
            }
            prompt_box = prompt_box.child(body);
        }
        col = col.child(prompt_box);

        // 4. Persistence Inventory & Baseline Diff + Developer Lockfile CVE Scanner
        let pers = &snap.persistence;
        let mut pers_box = div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .bg(rgb(t.bg_surface))
            .border_1()
            .border_color(rgb(if pers.added_count > 0 { t.border_warn } else { t.border_subtle }))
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
                            .min_w(px(230.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Persistence Inventory & Supply-Chain Lockfile CVE Auditor"))
                            .child(div().text_xs().text_color(rgb(t.text_secondary)).child(format!(
                                "{} startup/cron/SSH/extension entries tracked  ·  baseline={}  ·  +{} added / -{} removed",
                                pers.total,
                                if pers.baseline_exists { "saved" } else { "not saved yet" },
                                pers.added_count,
                                pers.removed_count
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
                                    .id("btn-save-pers-baseline")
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
                                        this.spawn_bg_action("Saved clean persistence baseline".into(), |c| {
                                            let _ = c.save_persistence_baseline()?;
                                            Ok(())
                                        });
                                    }))
                                    .child("Save Clean Baseline"),
                            )
                            .child(
                                div()
                                    .id("btn-scan-lockfiles")
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .bg(rgb(t.side_scan_bg))
                                    .border_1()
                                    .border_color(rgb(t.side_scan_border))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(t.side_scan_fg))
                                    .on_click(cx.listener(|this, _, _, cx| this.open_lockfile_picker(cx)))
                                    .child("Scan Project Lockfiles..."),
                            ),
                    ),
            );
        for item in pers.added_since_baseline.iter().take(6) {
            pers_box = pers_box.child(
                div()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .text_xs()
                    .text_color(rgb(t.accent_warn))
                    .child(format!("NEW [{}] {} — {}", item.category, item.path, item.summary)),
            );
        }
        for item in pers.entries.iter().take(8) {
            pers_box = pers_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(if item.suspicious { t.accent_alert } else { t.text_secondary }))
                            .child(format!("[{}] {} — {}", item.category, item.path, item.summary)),
                    )
                    .when(item.suspicious, |el| {
                        el.child(badge("Suspicious".into(), t.accent_alert, t.bg_alert_tint, t.border_alert))
                    }),
            );
        }
        if let Some(lf) = &self.last_lockfile_scan {
            let mut lfb = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(16.))
                .py(px(10.))
                .border_t_1()
                .border_color(rgb(t.border_subtle))
                .bg(rgb(bg_raised))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if lf.vulnerable_count > 0 { t.accent_warn } else { t.accent_safe }))
                        .child(format!(
                            "Lockfile Audit: {} file(s), {} packages checked (OSV={}), {} vulnerable",
                            lf.lockfiles_found.len(), lf.packages_checked, lf.osv_checked, lf.vulnerable_count
                        )),
                );
            for v in lf.vulnerable.iter().take(8) {
                lfb = lfb.child(div().text_xs().text_color(rgb(t.accent_warn)).child(format!(
                    "{} {} ({}) → {}",
                    v.package, v.version, v.vuln_ids.join(", "), v.patch_cmd
                )));
            }
            pers_box = pers_box.child(lfb);
        }
        col = col.child(pers_box);

        // 5. Security Report Exporter
        col = col.child(
            div()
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
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(rgb(t.text_primary)).child("Incident & Posture Report Export"))
                        .child(div().text_xs().text_color(rgb(t.text_muted)).child("Export a timestamped Markdown or JSON summary to ~/Downloads and copy to clipboard.")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .id("btn-tools-export-md")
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
                                .on_click(cx.listener(|this, _, _, cx| this.export_report_to_downloads("markdown", None, cx)))
                                .child("Export Markdown"),
                        )
                        .child(
                            div()
                                .id("btn-tools-export-json")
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
                                .on_click(cx.listener(|this, _, _, cx| this.export_report_to_downloads("json", None, cx)))
                                .child("Export JSON"),
                        ),
                ),
        );

        col
    }
}

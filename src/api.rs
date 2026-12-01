#![allow(dead_code)]
//! Strongly-typed HTTP + SSE client for the local `scour agent` Control API (`127.0.0.1:8081`).
//! The GPUI desktop app stays completely unprivileged and never parses untrusted files itself.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug)]
pub struct FeedCatalogItem {
    pub id: &'static str,
    pub name: &'static str,
    pub license: &'static str,
    pub summary: &'static str,
}

pub const FEED_CATALOG: &[FeedCatalogItem] = &[
    FeedCatalogItem {
        id: "clamav",
        name: "ClamAV Official",
        license: "GPL-2.0",
        summary: "Cisco Talos signatures via local freshclam or --clamav-dir",
    },
    FeedCatalogItem {
        id: "eset",
        name: "ESET malware-ioc",
        license: "BSD-2-Clause",
        summary: "APT & ransomware YARA rules + 18.5k SHA256/SHA1/MD5 IOCs",
    },
    FeedCatalogItem {
        id: "yara-forge",
        name: "YARA-Forge Core",
        license: "Mixed OSS",
        summary: "2,700+ curated low-FP YARA rules (Nextron, Elastic, CISA, Mandiant)",
    },
    FeedCatalogItem {
        id: "sanesecurity",
        name: "Sanesecurity Unofficial",
        license: "GPL-2.0 / BSD",
        summary: "Email, macro, phishing & foxhole archive rules (+72k sigs)",
    },
    FeedCatalogItem {
        id: "amnesty",
        name: "Amnesty Tech",
        license: "CC-BY-2.0",
        summary: "Commercial spyware SHA-256 indicators (Security Lab)",
    },
    FeedCatalogItem {
        id: "malwarebazaar",
        name: "MalwareBazaar",
        license: "CC0-1.0",
        summary: "Live malware hashes from abuse.ch (requires ABUSECH_AUTH_KEY)",
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AgentStatus {
    pub status: String,
    pub version: String,
    pub uptime_s: u64,
    pub scanner_url: String,
    pub scanner_healthy: bool,
    pub sandbox: String,
    pub db_version: String,
    #[serde(default)]
    pub signatures: u64,
    #[serde(default)]
    pub rule_count: u64,
    #[serde(default)]
    pub hash_count: u64,
    #[serde(default)]
    pub db_bytes: u64,
    pub watching: Vec<String>,
    pub auto_quarantine: bool,
    pub policy_strict: bool,
    pub files_scanned: u64,
    pub threats_detected: u64,
    pub quarantine_count: usize,
    pub updating: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct QuarantineEntry {
    pub id: String,
    pub original_path: String,
    pub filename: String,
    pub blake3: String,
    pub size: u64,
    pub verdict: String,
    pub matches: Vec<String>,
    pub detected_type: String,
    pub quarantined_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AgentEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub job_id: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub verdict: Option<String>,
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub quarantine_id: Option<String>,
    #[serde(default)]
    pub scanned: Option<u64>,
    #[serde(default)]
    pub found: Option<u64>,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub timestamp: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct AgentConfigView {
    pub auto_quarantine: bool,
    pub policy_strict: bool,
    pub watch_paths: Vec<String>,
    pub excludes: Vec<String>,
    pub feeds: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveScanProgress {
    pub job_id: String,
    pub scanned: u64,
    pub found: u64,
    pub current: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSnapshot {
    pub connected: bool,
    pub error: Option<String>,
    pub status: AgentStatus,
    pub quarantine: Vec<QuarantineEntry>,
    pub events: Vec<AgentEvent>,
    pub config: AgentConfigView,
    pub active_scan: Option<ActiveScanProgress>,
}

impl AgentSnapshot {
    /// True when two snapshots render identically in the UI (avoiding redundant GPU repaints
    /// when only sub-minute `uptime_s` changed).
    pub fn visibly_eq(&self, other: &Self) -> bool {
        self.connected == other.connected
            && self.error == other.error
            && self.quarantine == other.quarantine
            && self.events == other.events
            && self.config == other.config
            && self.active_scan == other.active_scan
            && self.status.status == other.status.status
            && self.status.version == other.status.version
            && format_uptime(self.status.uptime_s) == format_uptime(other.status.uptime_s)
            && self.status.scanner_url == other.status.scanner_url
            && self.status.scanner_healthy == other.status.scanner_healthy
            && self.status.sandbox == other.status.sandbox
            && self.status.db_version == other.status.db_version
            && self.status.signatures == other.status.signatures
            && self.status.rule_count == other.status.rule_count
            && self.status.hash_count == other.status.hash_count
            && self.status.db_bytes == other.status.db_bytes
            && self.status.watching == other.status.watching
            && self.status.auto_quarantine == other.status.auto_quarantine
            && self.status.policy_strict == other.status.policy_strict
            && self.status.files_scanned == other.status.files_scanned
            && self.status.threats_detected == other.status.threats_detected
            && self.status.quarantine_count == other.status.quarantine_count
            && self.status.updating == other.status.updating
    }
}

impl Default for AgentSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            error: Some("Connecting to scour agent...".into()),
            status: AgentStatus::default(),
            quarantine: Vec::new(),
            events: Vec::new(),
            config: AgentConfigView::default(),
            active_scan: None,
        }
    }
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn format_bytes(n: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let f = n as f64;
    if f >= GIB {
        format!("{:.2} GiB", f / GIB)
    } else if f >= MIB {
        format!("{:.1} MiB", f / MIB)
    } else if f >= KIB {
        format!("{:.1} KiB", f / KIB)
    } else {
        format!("{n} B")
    }
}

pub fn format_relative_time(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let diff = now.saturating_sub(ts);
    if diff < 5 {
        "Just now".into()
    } else if diff < 60 {
        format!("{diff}s ago")
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

pub fn format_uptime(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

#[derive(Clone)]
pub struct AgentClient {
    base_url: String,
    api_key: Option<String>,
    http: ureq::Agent,
    sse_http: ureq::Agent,
}

impl AgentClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let http: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into();
        let sse_http: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_body(Some(Duration::from_secs(45)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            http,
            sse_http,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.http.get(&url);
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.call().with_context(|| format!("GET {url}"))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            bail!("HTTP {status}: {body}");
        }
        serde_json::from_str(&body).with_context(|| format!("decoding JSON from {url}"))
    }

    fn post_json(&self, path: &str, body: &str) -> Result<String> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self
            .http
            .post(&url)
            .header("Content-Type", "application/json");
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.send(body).with_context(|| format!("POST {url}"))?;
        let status = resp.status().as_u16();
        let txt = resp.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            bail!("HTTP {status}: {txt}");
        }
        Ok(txt)
    }

    fn patch_json(&self, path: &str, body: &str) -> Result<()> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self
            .http
            .patch(&url)
            .header("Content-Type", "application/json");
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.send(body).with_context(|| format!("PATCH {url}"))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let txt = resp.body_mut().read_to_string().unwrap_or_default();
            bail!("HTTP {status}: {txt}");
        }
        Ok(())
    }

    pub fn fetch_snapshot(&self, prev_scan: Option<ActiveScanProgress>) -> AgentSnapshot {
        match self.get_json::<AgentStatus>("/agent/status") {
            Ok(status) => self.complete_snapshot(status, prev_scan),
            Err(e) => AgentSnapshot {
                connected: false,
                error: Some(format!("{e:#}")),
                ..Default::default()
            },
        }
    }

    /// Lightweight background sync: hits only `/agent/status` when summary counters & config flags
    /// are unchanged, falling back to a full 4-endpoint fetch only on state transitions.
    pub fn fetch_light_sync(&self, prev: &AgentSnapshot) -> AgentSnapshot {
        match self.get_json::<AgentStatus>("/agent/status") {
            Ok(status) => {
                let summary_unchanged = prev.connected
                    && prev.status.quarantine_count == status.quarantine_count
                    && prev.status.files_scanned == status.files_scanned
                    && prev.status.threats_detected == status.threats_detected
                    && prev.status.auto_quarantine == status.auto_quarantine
                    && prev.status.policy_strict == status.policy_strict
                    && prev.status.watching == status.watching
                    && prev.status.updating == status.updating
                    && prev.status.signatures == status.signatures
                    && prev.status.db_version == status.db_version
                    && prev.status.scanner_healthy == status.scanner_healthy
                    && prev.status.sandbox == status.sandbox;
                if summary_unchanged {
                    AgentSnapshot {
                        connected: true,
                        error: None,
                        status,
                        quarantine: prev.quarantine.clone(),
                        events: prev.events.clone(),
                        config: prev.config.clone(),
                        active_scan: prev.active_scan.clone(),
                    }
                } else {
                    self.complete_snapshot(status, prev.active_scan.clone())
                }
            }
            Err(e) => AgentSnapshot {
                connected: false,
                error: Some(format!("{e:#}")),
                ..Default::default()
            },
        }
    }

    fn complete_snapshot(
        &self,
        status: AgentStatus,
        prev_scan: Option<ActiveScanProgress>,
    ) -> AgentSnapshot {
        let quarantine = self.get_json("/agent/quarantine").unwrap_or_default();
        let mut events: Vec<AgentEvent> =
            self.get_json("/agent/events/recent").unwrap_or_default();
        events.reverse();
        let config = self.get_json("/agent/config").unwrap_or_default();
        AgentSnapshot {
            connected: true,
            error: None,
            status,
            quarantine,
            events,
            config,
            active_scan: prev_scan,
        }
    }

    /// Blocking SSE reader loop for `GET /agent/events` (run on a dedicated background thread).
    pub fn stream_events_once<F: FnMut(AgentEvent)>(&self, mut on_event: F) -> Result<()> {
        let url = format!("{}/agent/events", self.base_url);
        let mut req = self
            .sse_http
            .get(&url)
            .header("Accept", "text/event-stream");
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.call().with_context(|| format!("SSE GET {url}"))?;
        if resp.status().as_u16() != 200 {
            bail!("SSE HTTP {}", resp.status().as_u16());
        }
        let mut reader = BufReader::new(resp.body_mut().as_reader());
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                return Ok(());
            }
            if let Some(payload) = line.trim().strip_prefix("data:")
                && let Ok(ev) = serde_json::from_str::<AgentEvent>(payload.trim())
            {
                on_event(ev);
            }
        }
    }

    pub fn restore_quarantine(&self, id: &str) -> Result<()> {
        let _ = self.post_json(&format!("/agent/quarantine/{id}/restore"), "{}")?;
        Ok(())
    }

    pub fn delete_quarantine(&self, id: &str) -> Result<()> {
        let url = format!("{}/agent/quarantine/{id}", self.base_url);
        let mut req = self.http.delete(&url);
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.call().with_context(|| format!("DELETE {url}"))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let txt = resp.body_mut().read_to_string().unwrap_or_default();
            bail!("HTTP {status}: {txt}");
        }
        Ok(())
    }

    pub fn trigger_scan_path(&self, path: &str, quarantine: bool) -> Result<()> {
        let body = serde_json::json!({ "path": path, "quarantine": quarantine }).to_string();
        let _ = self.post_json("/agent/scan-path", &body)?;
        Ok(())
    }

    pub fn trigger_update(&self) -> Result<()> {
        let _ = self.post_json("/agent/update", "{}")?;
        Ok(())
    }

    pub fn patch_policy(&self, auto_quarantine: bool, policy_strict: bool) -> Result<()> {
        let body = serde_json::json!({
            "auto_quarantine": auto_quarantine,
            "policy_strict": policy_strict
        })
        .to_string();
        self.patch_json("/agent/config", &body)
    }

    pub fn patch_feeds(&self, feeds: &[String]) -> Result<()> {
        let body = serde_json::json!({ "feeds": feeds }).to_string();
        self.patch_json("/agent/config", &body)
    }

    pub fn patch_watch_paths(&self, watch_paths: &[String]) -> Result<()> {
        let body = serde_json::json!({ "watch_paths": watch_paths }).to_string();
        self.patch_json("/agent/config", &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_agent_payloads_and_formatters() {
        let status_json = r#"{"status":"ok","version":"0.1.1","uptime_s":125,"scanner_url":"http://127.0.0.1:40000","scanner_healthy":true,"sandbox":"landlock-v8(fs,no-net,scope)","db_version":"27500","watching":["/home/user/Downloads"],"auto_quarantine":true,"policy_strict":false,"files_scanned":12,"threats_detected":1,"quarantine_count":1,"updating":false}"#;
        let st: AgentStatus = serde_json::from_str(status_json).unwrap();
        assert!(st.scanner_healthy);
        assert_eq!(st.sandbox, "landlock-v8(fs,no-net,scope)");
        assert_eq!(format_uptime(st.uptime_s), "2m 5s");
        assert_eq!(format_bytes(68), "68 B");
        assert_eq!(format_bytes(4_500_000), "4.3 MiB");

        let q_json = r#"[{"id":"q-1-abcd","original_path":"/tmp/eicar.com","filename":"eicar.com","blake3":"abcd","size":68,"verdict":"infected","matches":["Eicar-Test-Signature"],"detected_type":"text","quarantined_at":1700000000}]"#;
        let qs: Vec<QuarantineEntry> = serde_json::from_str(q_json).unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].matches, vec!["Eicar-Test-Signature"]);
    }
}

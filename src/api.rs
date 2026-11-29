#![allow(dead_code)]
//! Strongly-typed HTTP client for the local `scour agent` Control API (`127.0.0.1:8081`).
//! The GPUI desktop app stays completely unprivileged and never parses untrusted files itself.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AgentStatus {
    pub status: String,
    pub version: String,
    pub uptime_s: u64,
    pub scanner_url: String,
    pub scanner_healthy: bool,
    pub sandbox: String,
    pub db_version: String,
    pub watching: Vec<String>,
    pub auto_quarantine: bool,
    pub policy_strict: bool,
    pub files_scanned: u64,
    pub threats_detected: u64,
    pub quarantine_count: usize,
    pub updating: bool,
}

#[derive(Clone, Debug, Deserialize)]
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

#[derive(Clone, Debug, Deserialize)]
pub struct AgentEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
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

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct AgentConfigView {
    pub auto_quarantine: bool,
    pub policy_strict: bool,
    pub watch_paths: Vec<String>,
    pub excludes: Vec<String>,
    pub feeds: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct AgentSnapshot {
    pub connected: bool,
    pub error: Option<String>,
    pub status: AgentStatus,
    pub quarantine: Vec<QuarantineEntry>,
    pub events: Vec<AgentEvent>,
    pub config: AgentConfigView,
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
        }
    }
}

#[derive(Clone)]
pub struct AgentClient {
    base_url: String,
    api_key: Option<String>,
    http: ureq::Agent,
}

impl AgentClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let http: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            http,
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

    pub fn fetch_snapshot(&self) -> AgentSnapshot {
        match self.get_json::<AgentStatus>("/agent/status") {
            Ok(status) => {
                let quarantine = self.get_json("/agent/quarantine").unwrap_or_default();
                let mut events: Vec<AgentEvent> =
                    self.get_json("/agent/events/recent").unwrap_or_default();
                events.reverse(); // newest first
                let config = self.get_json("/agent/config").unwrap_or_default();
                AgentSnapshot {
                    connected: true,
                    error: None,
                    status,
                    quarantine,
                    events,
                    config,
                }
            }
            Err(e) => AgentSnapshot {
                connected: false,
                error: Some(format!("{e:#}")),
                ..Default::default()
            },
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
        let url = format!("{}/agent/config", self.base_url);
        let body = serde_json::json!({
            "auto_quarantine": auto_quarantine,
            "policy_strict": policy_strict
        })
        .to_string();
        let mut req = self
            .http
            .patch(&url)
            .header("Content-Type", "application/json");
        if let Some(k) = &self.api_key {
            req = req.header("X-API-Key", k);
        }
        let mut resp = req.send(&body).with_context(|| format!("PATCH {url}"))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let txt = resp.body_mut().read_to_string().unwrap_or_default();
            bail!("HTTP {status}: {txt}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deserialize_agent_payloads() {
        let status_json = r#"{"status":"ok","version":"0.1.1","uptime_s":42,"scanner_url":"http://127.0.0.1:40000","scanner_healthy":true,"sandbox":"landlock-v8(fs,no-net,scope)","db_version":"27500","watching":["/home/user/Downloads"],"auto_quarantine":true,"policy_strict":false,"files_scanned":12,"threats_detected":1,"quarantine_count":1,"updating":false}"#;
        let st: AgentStatus = serde_json::from_str(status_json).unwrap();
        assert!(st.scanner_healthy);
        assert_eq!(st.sandbox, "landlock-v8(fs,no-net,scope)");
        assert_eq!(st.quarantine_count, 1);

        let q_json = r#"[{"id":"q-1-abcd","original_path":"/tmp/eicar.com","filename":"eicar.com","blake3":"abcd","size":68,"verdict":"infected","matches":["Eicar-Test-Signature"],"detected_type":"text","quarantined_at":1700000000}]"#;
        let qs: Vec<QuarantineEntry> = serde_json::from_str(q_json).unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].matches, vec!["Eicar-Test-Signature"]);
    }
}

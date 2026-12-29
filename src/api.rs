#![allow(dead_code)]
//! Strongly-typed HTTP + SSE client for the local `scour agent` Control API
//! (Unix domain socket `$XDG_RUNTIME_DIR/scour/agent.sock` on Linux, or loopback HTTP).
//! The GPUI desktop app stays completely unprivileged and never parses untrusted files itself.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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
        summary: "4,800+ curated low-FP YARA rules (Nextron, Elastic, CISA, Mandiant)",
    },
    FeedCatalogItem {
        id: "yara-forge-extended",
        name: "YARA-Forge Extended",
        license: "Mixed OSS",
        summary: "Broader open-source YARA bundle (~2x Core rules, opt-in, no API key)",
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
    FeedCatalogItem {
        id: "scour-ml",
        name: "Scour-ML v3 + MalConv-Nano Quad-Family ML",
        license: "Apache-2.0",
        summary: "Scour-trained 10-specialist zero-day quad-family ML suite (Win32, Win64, .NET, ELF, PDF, APK, PdfStruct, ApkStruct, Script + embedded Int8 MalConv-Nano Byte-CNN)",
    },
];

pub const URL_FEED_CATALOG: &[FeedCatalogItem] = &[
    FeedCatalogItem {
        id: "cert-pl",
        name: "CERT Polska Warning List",
        license: "Commercial OK",
        summary: "Active phishing & scam domains (updated every 5m, 0 popular-domain FPs)",
    },
    FeedCatalogItem {
        id: "feodo",
        name: "abuse.ch Feodo Tracker",
        license: "CC0-1.0",
        summary: "Live botnet C2 server IPs (also correlated against live Outbound Attack Graph)",
    },
    FeedCatalogItem {
        id: "urlhaus",
        name: "abuse.ch URLhaus",
        license: "Fair Use",
        summary: "Online malware distribution URLs (requires ABUSECH_AUTH_KEY)",
    },
    FeedCatalogItem {
        id: "threatfox",
        name: "abuse.ch ThreatFox IOCs",
        license: "Fair Use",
        summary: "URL, domain & IP:port C2 indicators (requires ABUSECH_AUTH_KEY)",
    },
    FeedCatalogItem {
        id: "openphish",
        name: "OpenPhish Community",
        license: "Non-Commercial",
        summary: "Community-verified live phishing URLs",
    },
    FeedCatalogItem {
        id: "hagezi-tif-mini",
        name: "HaGeZi Threat Intel (Mini)",
        license: "GPL-3.0",
        summary: "Curated malware, phishing & C2 DNS blocklist",
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct FeedStatus {
    pub id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub verification: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
}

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
    #[serde(default)]
    pub desktop_notifications: bool,
    #[serde(default)]
    pub ml_enabled: bool,
    #[serde(default)]
    pub ml_loaded: bool,
    #[serde(default)]
    pub ml_models: Vec<String>,
    #[serde(default)]
    pub prompt_shield_enabled: bool,
    #[serde(default)]
    pub url_check_enabled: bool,
    #[serde(default)]
    pub url_db_loaded: bool,
    #[serde(default)]
    pub usb_autoscan_enabled: bool,
    #[serde(default)]
    pub auto_update_enabled: bool,
    #[serde(default)]
    pub update_interval_mins: u64,
    #[serde(default)]
    pub scheduled_scan_hours: u64,
    #[serde(default)]
    pub watch_paused: bool,
    #[serde(default)]
    pub trusted_hashes_count: usize,
    #[serde(default)]
    pub netgraph_mode: String,
    #[serde(default)]
    pub persistence_added_count: usize,
    #[serde(default)]
    pub sensor_connected: bool,
    #[serde(default)]
    pub immune_traps_enabled: bool,
    #[serde(default)]
    pub traps_armed: usize,
    #[serde(default)]
    pub timemachine_enabled: bool,
    #[serde(default)]
    pub timemachine_snapshots: usize,
    #[serde(default)]
    pub timemachine_endangered: usize,
    #[serde(default)]
    pub edr_enabled: bool,
    #[serde(default)]
    pub edr_alerts: usize,
    #[serde(default)]
    pub vaccines_count: usize,
    #[serde(default)]
    pub ai_soc_configured: bool,
    #[serde(default)]
    pub feed_status: Vec<FeedStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct TrapInfo {
    pub path: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub intact: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ImmuneTrapsStatus {
    #[serde(default)]
    pub armed: usize,
    #[serde(default)]
    pub intact: usize,
    #[serde(default)]
    pub tripped: usize,
    #[serde(default)]
    pub traps: Vec<TrapInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct TimeMachineStatus {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub snapshots: usize,
    #[serde(default)]
    pub endangered: usize,
    #[serde(default)]
    pub vault_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ProcessFinding {
    pub pid: u32,
    #[serde(default)]
    pub ppid: u32,
    #[serde(default)]
    pub comm: String,
    #[serde(default)]
    pub parent_comm: String,
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub cmdline: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub frozen: bool,
    #[serde(default)]
    pub signals: Vec<String>,
    #[serde(default)]
    pub timestamp: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MemScanHit {
    pub pid: u32,
    #[serde(default)]
    pub comm: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub bytes_scanned: usize,
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub ml_score: Option<f32>,
    #[serde(default)]
    pub ml_indicator: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MemScanResponse {
    pub pid: u32,
    #[serde(default)]
    pub hits: Vec<MemScanHit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct RollbackReceipt {
    #[serde(default)]
    pub restored: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct DetonationReport {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub verdict: String,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub sandbox_backend: String,
    #[serde(default)]
    pub timed_out: bool,
    #[serde(default)]
    pub exec_spawns: Vec<String>,
    #[serde(default)]
    pub network_attempts: Vec<String>,
    #[serde(default)]
    pub honey_touched: Vec<String>,
    #[serde(default)]
    pub dropped_files: Vec<String>,
    #[serde(default)]
    pub dropped_hits: Vec<String>,
    #[serde(default)]
    pub signals: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CveFinding {
    pub package: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub vuln_ids: Vec<String>,
    #[serde(default)]
    pub patch_cmd: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct HygieneIssue {
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub remediation: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PostureReport {
    #[serde(default)]
    pub scanned_packages: usize,
    #[serde(default)]
    pub vulnerable_count: usize,
    #[serde(default)]
    pub vulnerable_packages: Vec<CveFinding>,
    #[serde(default)]
    pub listening_ports: Vec<String>,
    #[serde(default)]
    pub hygiene_issues: Vec<HygieneIssue>,
    #[serde(default)]
    pub virtual_patches: Vec<String>,
    #[serde(default)]
    pub osv_checked: bool,
    #[serde(default)]
    pub timestamp: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct VaccineArtifact {
    pub rule_name: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub blake3: String,
    #[serde(default)]
    pub tlsh: Option<String>,
    #[serde(default)]
    pub anchors: usize,
    #[serde(default)]
    pub verified_zero_fp: bool,
    #[serde(default)]
    pub clean_corpus_checked: usize,
    #[serde(default)]
    pub saved_path: Option<String>,
    #[serde(default)]
    pub yara_rule: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct SocDossier {
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub mitre_tactics: Vec<String>,
    #[serde(default)]
    pub recommendations: Vec<String>,
    #[serde(default)]
    pub llm_used: bool,
    #[serde(default)]
    pub llm_model: Option<String>,
    #[serde(default)]
    pub llm_analysis: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ImmuneSnapshot {
    #[serde(default)]
    pub traps: ImmuneTrapsStatus,
    #[serde(default)]
    pub timemachine: TimeMachineStatus,
    #[serde(default)]
    pub edr_findings: Vec<ProcessFinding>,
    #[serde(default)]
    pub vaccines_count: usize,
    #[serde(default)]
    pub vaccines: Vec<String>,
    #[serde(default)]
    pub last_posture: Option<PostureReport>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ShieldAppStatus {
    pub id: String,
    pub name: String,
    pub category: String,
    pub desktop_id: String,
    #[serde(default)]
    pub exec: String,
    pub shielded: bool,
    #[serde(default)]
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ShieldInventory {
    #[serde(default)]
    pub landlock_abi: i32,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub supported: bool,
    #[serde(default)]
    pub vault_rules: usize,
    #[serde(default)]
    pub custom_deny: Vec<String>,
    #[serde(default)]
    pub apps: Vec<ShieldAppStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct EbpfCapability {
    #[serde(default)]
    pub kernel_release: String,
    #[serde(default)]
    pub btf_available: bool,
    #[serde(default)]
    pub bpf_lsm_enabled: bool,
    #[serde(default)]
    pub cap_bpf: bool,
    #[serde(default)]
    pub cap_perfmon: bool,
    #[serde(default)]
    pub cap_net_admin: bool,
    #[serde(default)]
    pub active_sensor: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NetConnection {
    pub pid: u32,
    pub ppid: u32,
    pub comm: String,
    #[serde(default)]
    pub parent_comm: String,
    #[serde(default)]
    pub exe: String,
    pub proto: String,
    pub local_addr: String,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: String,
    pub risk_score: u32,
    #[serde(default)]
    pub policy_action: String,
    #[serde(default)]
    pub threat_feed: Option<String>,
    #[serde(default)]
    pub risk_signals: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AttackGraphSnapshot {
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub enforcement_mode: String,
    #[serde(default)]
    pub ebpf: EbpfCapability,
    #[serde(default)]
    pub url_db_correlated: bool,
    #[serde(default)]
    pub total_connections: usize,
    #[serde(default)]
    pub flagged_connections: usize,
    #[serde(default)]
    pub connections: Vec<NetConnection>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AiModelInfo {
    pub id: String,
    pub name: String,
    pub filename: String,
    pub size_mb: u32,
    pub license: String,
    pub languages: String,
    pub cpu_tok_s: String,
    pub summary: String,
    pub installed: bool,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AiModelsInventory {
    #[serde(default)]
    pub models_dir: String,
    #[serde(default)]
    pub llama_cli_available: bool,
    #[serde(default)]
    pub llama_server_available: bool,
    #[serde(default)]
    pub llama_server_running: bool,
    #[serde(default)]
    pub llama_server_model: Option<String>,
    #[serde(default)]
    pub ollama_available: bool,
    #[serde(default)]
    pub models: Vec<AiModelInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PromptFinding {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub weight: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PromptShieldReport {
    #[serde(default)]
    pub score: f32,
    #[serde(default)]
    pub suspicious: bool,
    #[serde(default)]
    pub alert: bool,
    #[serde(default)]
    pub invisible_chars: usize,
    #[serde(default)]
    pub bidi_controls: usize,
    #[serde(default)]
    pub hidden_channel_hits: usize,
    #[serde(default)]
    pub decoded_tag_payload: Option<String>,
    #[serde(default)]
    pub findings: Vec<PromptFinding>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CdrSummary {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub modified: bool,
    #[serde(default)]
    pub original_size: usize,
    #[serde(default)]
    pub sanitized_size: usize,
    #[serde(default)]
    pub original_blake3: String,
    #[serde(default)]
    pub sanitized_blake3: String,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub prompt_shield: PromptShieldReport,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SanitizeResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub input_path: String,
    #[serde(default)]
    pub output_path: String,
    #[serde(default)]
    pub restored_clean_path: String,
    #[serde(default)]
    pub cdr: CdrSummary,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UrlSignal {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub weight: u32,
    #[serde(default)]
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UrlHit {
    #[serde(default)]
    pub feed: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub expression: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UrlLevel {
    #[serde(default)]
    pub depth: usize,
    #[serde(default)]
    pub input: String,
    #[serde(default)]
    pub canonical: Option<String>,
    #[serde(default)]
    pub via: Option<String>,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub signals: Vec<UrlSignal>,
    #[serde(default)]
    pub hits: Vec<UrlHit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UrlCheckResult {
    #[serde(default)]
    pub input: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub suspicious: bool,
    #[serde(default)]
    pub score: u32,
    #[serde(default)]
    pub levels: Vec<UrlLevel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct UrlCheckResponse {
    #[serde(default)]
    pub url_db_loaded: bool,
    #[serde(default)]
    pub result: UrlCheckResult,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PersistenceEntry {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub suspicious: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PersistenceReport {
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub baseline_exists: bool,
    #[serde(default)]
    pub added_count: usize,
    #[serde(default)]
    pub removed_count: usize,
    #[serde(default)]
    pub entries: Vec<PersistenceEntry>,
    #[serde(default)]
    pub added_since_baseline: Vec<PersistenceEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LockfileScanReport {
    #[serde(default)]
    pub lockfiles_found: Vec<String>,
    #[serde(default)]
    pub packages_checked: usize,
    #[serde(default)]
    pub vulnerable_count: usize,
    #[serde(default)]
    pub vulnerable: Vec<CveFinding>,
    #[serde(default)]
    pub osv_checked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct QuarantineInspection {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub hashes: serde_json::Value,
    #[serde(default)]
    pub byte_cnn: Option<serde_json::Value>,
    #[serde(default)]
    pub ml: Option<serde_json::Value>,
    #[serde(default)]
    pub prompt_shield: PromptShieldReport,
    #[serde(default)]
    pub cdr_supported: bool,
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

#[derive(Clone, Debug, PartialEq, Deserialize)]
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
    pub ml_model: Option<String>,
    #[serde(default)]
    pub ml_score: Option<f32>,
    #[serde(default)]
    pub scanned: Option<u64>,
    #[serde(default)]
    pub found: Option<u64>,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub comm: Option<String>,
    #[serde(default)]
    pub score: Option<u32>,
    #[serde(default)]
    pub restored: Option<usize>,
    #[serde(default)]
    pub rule_name: Option<String>,
    #[serde(default)]
    pub signals: Vec<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub paused: Option<bool>,
    #[serde(default)]
    pub trusted: Option<bool>,
    #[serde(default)]
    pub cancelled: Option<bool>,
    #[serde(default)]
    pub timestamp: u64,
}

fn default_true() -> bool {
    true
}

fn default_update_interval() -> u64 {
    360
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AgentConfigView {
    pub auto_quarantine: bool,
    pub policy_strict: bool,
    #[serde(default = "default_true")]
    pub desktop_notifications: bool,
    #[serde(default = "default_true")]
    pub ml_enabled: bool,
    #[serde(default = "default_true")]
    pub prompt_shield_enabled: bool,
    #[serde(default = "default_true")]
    pub url_check_enabled: bool,
    #[serde(default = "default_true")]
    pub immune_traps_enabled: bool,
    #[serde(default = "default_true")]
    pub timemachine_enabled: bool,
    #[serde(default = "default_true")]
    pub edr_enabled: bool,
    #[serde(default = "default_true")]
    pub usb_autoscan_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_update_enabled: bool,
    #[serde(default = "default_update_interval")]
    pub update_interval_mins: u64,
    #[serde(default)]
    pub scheduled_scan_hours: u64,
    #[serde(default)]
    pub delta_cache_enabled: bool,
    #[serde(default)]
    pub watch_paused: bool,
    #[serde(default)]
    pub llm_url: Option<String>,
    #[serde(default)]
    pub llm_model: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub audit_log_path: Option<String>,
    #[serde(default)]
    pub syslog_addr: Option<String>,
    pub watch_paths: Vec<String>,
    pub excludes: Vec<String>,
    #[serde(default)]
    pub trusted_hashes: Vec<String>,
    pub feeds: Vec<String>,
    #[serde(default)]
    pub url_feeds: Vec<String>,
    #[serde(default)]
    pub custom_vault_deny: Vec<String>,
}

impl Default for AgentConfigView {
    fn default() -> Self {
        Self {
            auto_quarantine: false,
            policy_strict: false,
            desktop_notifications: true,
            ml_enabled: true,
            prompt_shield_enabled: true,
            url_check_enabled: true,
            immune_traps_enabled: true,
            timemachine_enabled: true,
            edr_enabled: true,
            usb_autoscan_enabled: true,
            auto_update_enabled: true,
            update_interval_mins: 360,
            scheduled_scan_hours: 0,
            delta_cache_enabled: false,
            watch_paused: false,
            llm_url: None,
            llm_model: None,
            webhook_url: None,
            audit_log_path: None,
            syslog_addr: None,
            watch_paths: Vec::new(),
            excludes: Vec::new(),
            trusted_hashes: Vec::new(),
            feeds: Vec::new(),
            url_feeds: vec!["cert-pl".into(), "feodo".into()],
            custom_vault_deny: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveScanProgress {
    pub job_id: String,
    pub scanned: u64,
    pub found: u64,
    pub current: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentSnapshot {
    pub connected: bool,
    pub error: Option<String>,
    pub status: AgentStatus,
    pub quarantine: Vec<QuarantineEntry>,
    pub events: Vec<AgentEvent>,
    pub config: AgentConfigView,
    pub immune: ImmuneSnapshot,
    pub shield: ShieldInventory,
    pub netgraph: AttackGraphSnapshot,
    pub ai_models: AiModelsInventory,
    pub persistence: PersistenceReport,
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
            && self.immune == other.immune
            && self.shield == other.shield
            && self.netgraph.connections == other.netgraph.connections
            && self.netgraph.enforcement_mode == other.netgraph.enforcement_mode
            && self.ai_models == other.ai_models
            && self.persistence.total == other.persistence.total
            && self.persistence.added_count == other.persistence.added_count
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
            && self.status.desktop_notifications == other.status.desktop_notifications
            && self.status.ml_enabled == other.status.ml_enabled
            && self.status.ml_loaded == other.status.ml_loaded
            && self.status.ml_models == other.status.ml_models
            && self.status.watch_paused == other.status.watch_paused
            && self.status.prompt_shield_enabled == other.status.prompt_shield_enabled
            && self.status.url_check_enabled == other.status.url_check_enabled
            && self.status.url_db_loaded == other.status.url_db_loaded
            && self.status.netgraph_mode == other.status.netgraph_mode
            && self.status.persistence_added_count == other.status.persistence_added_count
            && self.status.sensor_connected == other.status.sensor_connected
            && self.status.immune_traps_enabled == other.status.immune_traps_enabled
            && self.status.traps_armed == other.status.traps_armed
            && self.status.timemachine_enabled == other.status.timemachine_enabled
            && self.status.timemachine_snapshots == other.status.timemachine_snapshots
            && self.status.timemachine_endangered == other.status.timemachine_endangered
            && self.status.edr_enabled == other.status.edr_enabled
            && self.status.edr_alerts == other.status.edr_alerts
            && self.status.vaccines_count == other.status.vaccines_count
            && self.status.ai_soc_configured == other.status.ai_soc_configured
            && self.status.feed_status == other.status.feed_status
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
            immune: ImmuneSnapshot::default(),
            shield: ShieldInventory::default(),
            netgraph: AttackGraphSnapshot::default(),
            ai_models: AiModelsInventory::default(),
            persistence: PersistenceReport::default(),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEndpoint {
    Http(String),
    #[cfg(unix)]
    Unix(PathBuf),
}

impl AgentEndpoint {
    pub fn parse(raw: &str) -> Self {
        let s = raw.trim();
        #[cfg(unix)]
        {
            if let Some(p) = s.strip_prefix("unix://")
                && !p.is_empty()
            {
                return Self::Unix(PathBuf::from(p));
            }
            if let Some(p) = s.strip_prefix("unix:")
                && !p.is_empty()
            {
                return Self::Unix(PathBuf::from(p));
            }
            if s.starts_with('/') {
                return Self::Unix(PathBuf::from(s));
            }
        }
        Self::Http(s.trim_end_matches('/').to_string())
    }

    pub fn display_url(&self) -> String {
        match self {
            Self::Http(u) => u.clone(),
            #[cfg(unix)]
            Self::Unix(p) => format!("unix://{}", p.display()),
        }
    }

    pub fn short_label(&self) -> String {
        match self {
            Self::Http(u) => u
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .to_string(),
            #[cfg(unix)]
            Self::Unix(_) => "Local socket".into(),
        }
    }

    pub fn listen_arg(&self) -> String {
        match self {
            Self::Http(u) => u
                .strip_prefix("http://")
                .or_else(|| u.strip_prefix("https://"))
                .unwrap_or(u)
                .to_string(),
            #[cfg(unix)]
            Self::Unix(p) => format!("unix://{}", p.display()),
        }
    }

    pub fn is_local(&self) -> bool {
        match self {
            #[cfg(unix)]
            Self::Unix(_) => true,
            Self::Http(u) => {
                let host = u
                    .strip_prefix("http://")
                    .or_else(|| u.strip_prefix("https://"))
                    .unwrap_or(u)
                    .split('/')
                    .next()
                    .unwrap_or("");
                host.starts_with("127.0.0.1:")
                    || host == "127.0.0.1"
                    || host.starts_with("localhost:")
                    || host == "localhost"
                    || host.starts_with("[::1]:")
                    || host == "[::1]"
            }
        }
    }
}

#[cfg(unix)]
pub fn default_unix_socket_path() -> PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR")
        && !rt.trim().is_empty()
    {
        return PathBuf::from(rt).join("scour").join("agent.sock");
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    std::env::temp_dir()
        .join(format!("scour-{user}"))
        .join("agent.sock")
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home).join("Library/Application Support/scour");
        }
        PathBuf::from("./scour-data")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join("scour");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home).join(".local/share/scour");
        }
        PathBuf::from("./scour-data")
    }
    #[cfg(not(unix))]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.trim().is_empty()
        {
            return PathBuf::from(local).join("scour");
        }
        if let Ok(home) = std::env::var("USERPROFILE")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home).join(".scour");
        }
        PathBuf::from("./scour-data")
    }
}

fn default_watch_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut push_if_dir = |p: PathBuf| {
        if p.is_dir() && !out.contains(&p) {
            out.push(p);
        }
    };
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"))
        && !home.trim().is_empty()
    {
        let h = PathBuf::from(home);
        push_if_dir(h.join("Downloads"));
        push_if_dir(h.join("Desktop"));
        #[cfg(target_os = "macos")]
        {
            push_if_dir(h.join("Library/LaunchAgents"));
            push_if_dir(h.join(".local/bin"));
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            push_if_dir(h.join(".config/autostart"));
            push_if_dir(h.join(".config/systemd/user"));
            push_if_dir(h.join(".local/bin"));
        }
    }
    #[cfg(unix)]
    push_if_dir(PathBuf::from("/tmp"));
    out
}

/// Locate a local `scour` engine binary:
/// 1. `SCOUR_BIN` environment override
/// 2. Sibling of `scour-desktop` (AppImage, portable tarball, Windows zip)
/// 3. `/usr/libexec/scour-desktop/scour` (Debian package)
/// 4. `scour` / `scour.exe` on `PATH`
pub fn find_local_scour_binary() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SCOUR_BIN")
        && !p.trim().is_empty()
    {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let bin_name = if cfg!(windows) { "scour.exe" } else { "scour" };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(bin_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    #[cfg(unix)]
    {
        let libexec = PathBuf::from("/usr/libexec/scour-desktop/scour");
        if libexec.is_file() {
            return Some(libexec);
        }
    }
    #[cfg(target_os = "macos")]
    {
        for p in ["/opt/homebrew/bin/scour", "/usr/local/bin/scour"] {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn try_start_systemd_user_service() -> bool {
    let unit_installed = Path::new("/usr/lib/systemd/user/scour-agent.service").is_file()
        || std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".config/systemd/user/scour-agent.service").is_file())
            .unwrap_or(false);
    if !unit_installed {
        return false;
    }
    Command::new("systemctl")
        .args(["--user", "start", "scour-agent.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn try_start_macos_launch_agent() -> bool {
    let plist = std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join("Library/LaunchAgents/ch.digital4you.scour-agent.plist"));
    let Some(p) = plist.filter(|p| p.is_file()) else {
        return false;
    };
    Command::new("launchctl")
        .args(["load", "-w"])
        .arg(&p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Start a local `scour agent` in the background (via `systemd --user` on Linux,
/// `launchctl` LaunchAgent on macOS, otherwise spawning the bundled `scour` binary detached).
pub fn start_local_agent(endpoint: &AgentEndpoint) -> Result<String> {
    if !endpoint.is_local() {
        bail!("refusing to auto-start a remote agent endpoint");
    }

    #[cfg(target_os = "linux")]
    if let AgentEndpoint::Unix(p) = endpoint
        && *p == default_unix_socket_path()
        && try_start_systemd_user_service()
    {
        return Ok("Started scour-agent user service".into());
    }

    #[cfg(target_os = "macos")]
    if let AgentEndpoint::Unix(p) = endpoint
        && *p == default_unix_socket_path()
        && try_start_macos_launch_agent()
    {
        return Ok("Started scour-agent LaunchAgent".into());
    }

    let bin = find_local_scour_binary()
        .context("scour binary not found (expected sibling, /usr/libexec/scour-desktop/scour, or PATH)")?;
    let data_dir = default_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);

    let mut cmd = Command::new(&bin);
    cmd.arg("agent")
        .args(["--listen", &endpoint.listen_arg()])
        .arg("--db")
        .arg(data_dir.join("sigs.scdb"))
        .arg("--feeds-dir")
        .arg(data_dir.join("feeds"))
        .arg("--quarantine-dir")
        .arg(data_dir.join("quarantine"))
        .args(["--feeds", "clamav,eset,yara-forge,scour-ml"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    for dir in default_watch_dirs() {
        cmd.arg("--watch").arg(dir);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd.spawn()
        .with_context(|| format!("spawning {}", bin.display()))?;
    Ok(format!("Started local scour agent ({})", endpoint.display_url()))
}

#[cfg(unix)]
fn unix_http_request(
    sock: &Path,
    method: &str,
    path: &str,
    api_key: Option<&str>,
    body: Option<&str>,
) -> Result<(u16, String)> {
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(sock)
        .with_context(|| format!("connecting to unix://{}", sock.display()))?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    if let Some(k) = api_key {
        req.push_str(&format!("X-API-Key: {k}\r\n"));
    }
    if let Some(b) = body {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        req.push_str("\r\n");
        req.push_str(b);
    } else {
        req.push_str("\r\n");
    }
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader.read_line(&mut status_line)? == 0 {
        bail!("empty HTTP response from unix://{}", sock.display());
    }
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .with_context(|| format!("invalid HTTP status line: {}", status_line.trim()))?;

    let mut content_len: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse().ok();
        }
    }

    let body_str = if let Some(len) = content_len {
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        String::from_utf8_lossy(&buf).into_owned()
    } else {
        let mut s = String::new();
        reader.read_to_string(&mut s)?;
        s
    };

    Ok((status, body_str))
}

#[cfg(unix)]
fn unix_stream_events_once<F: FnMut(AgentEvent)>(
    sock: &Path,
    api_key: Option<&str>,
    mut on_event: F,
) -> Result<()> {
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(sock)
        .with_context(|| format!("SSE connecting to unix://{}", sock.display()))?;
    stream.set_read_timeout(Some(Duration::from_secs(45)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let mut req = String::from(
        "GET /agent/events HTTP/1.1\r\nHost: localhost\r\nAccept: text/event-stream\r\nConnection: keep-alive\r\n",
    );
    if let Some(k) = api_key {
        req.push_str(&format!("X-API-Key: {k}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader.read_line(&mut status_line)? == 0 {
        bail!("empty SSE response");
    }
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if status != 200 {
        bail!("SSE HTTP {status}");
    }
    loop {
        let mut hdr = String::new();
        if reader.read_line(&mut hdr)? == 0 {
            return Ok(());
        }
        if hdr.trim_end_matches(['\r', '\n']).is_empty() {
            break;
        }
    }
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

#[derive(Clone)]
pub struct AgentClient {
    endpoint: AgentEndpoint,
    display_url: String,
    api_key: Option<String>,
    http: ureq::Agent,
    sse_http: ureq::Agent,
}

impl AgentClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Self {
        let endpoint = AgentEndpoint::parse(&base_url);
        let display_url = endpoint.display_url();
        let http: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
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
            endpoint,
            display_url,
            api_key,
            http,
            sse_http,
        }
    }

    /// Resolve the active agent endpoint:
    /// - Honors explicit `SCOUR_AGENT_URL` if set.
    /// - On Unix without `SCOUR_AGENT_URL`: prefers a live default UDS agent, otherwise attaches
    ///   to an already-running loopback TCP agent (`127.0.0.1:8081`) if present, otherwise defaults
    ///   to the user's UDS socket (`$XDG_RUNTIME_DIR/scour/agent.sock`).
    /// - On Windows: defaults to `http://127.0.0.1:8081`.
    pub fn resolve_default(api_key: Option<String>) -> (Self, bool) {
        if let Ok(url) = std::env::var("SCOUR_AGENT_URL")
            && !url.trim().is_empty()
        {
            return (Self::new(url, api_key), true);
        }
        #[cfg(unix)]
        {
            let sock = default_unix_socket_path();
            let uds_client = Self::new(format!("unix://{}", sock.display()), api_key.clone());
            if sock.exists() && uds_client.is_reachable() {
                return (uds_client, false);
            }
            let tcp_client = Self::new("http://127.0.0.1:8081".into(), api_key);
            if tcp_client.is_reachable() {
                return (tcp_client, false);
            }
            (uds_client, false)
        }
        #[cfg(not(unix))]
        {
            (Self::new("http://127.0.0.1:8081".into(), api_key), false)
        }
    }

    pub fn endpoint(&self) -> &AgentEndpoint {
        &self.endpoint
    }

    pub fn base_url(&self) -> &str {
        &self.display_url
    }

    pub fn short_label(&self) -> String {
        self.endpoint.short_label()
    }

    pub fn is_reachable(&self) -> bool {
        self.get_json::<AgentStatus>("/agent/status").is_ok()
    }

    fn request(&self, method: &str, path: &str, body: Option<&str>) -> Result<(u16, String)> {
        match &self.endpoint {
            #[cfg(unix)]
            AgentEndpoint::Unix(sock) => {
                unix_http_request(sock, method, path, self.api_key.as_deref(), body)
            }
            AgentEndpoint::Http(base) => {
                let url = format!("{base}{path}");
                let mut resp = match method {
                    "GET" => {
                        let mut req = self.http.get(&url);
                        if let Some(k) = &self.api_key {
                            req = req.header("X-API-Key", k);
                        }
                        req.call().with_context(|| format!("GET {url}"))?
                    }
                    "POST" => {
                        let mut req = self
                            .http
                            .post(&url)
                            .header("Content-Type", "application/json");
                        if let Some(k) = &self.api_key {
                            req = req.header("X-API-Key", k);
                        }
                        req.send(body.unwrap_or("{}"))
                            .with_context(|| format!("POST {url}"))?
                    }
                    "PATCH" => {
                        let mut req = self
                            .http
                            .patch(&url)
                            .header("Content-Type", "application/json");
                        if let Some(k) = &self.api_key {
                            req = req.header("X-API-Key", k);
                        }
                        req.send(body.unwrap_or("{}"))
                            .with_context(|| format!("PATCH {url}"))?
                    }
                    "DELETE" => {
                        let mut req = self.http.delete(&url);
                        if let Some(k) = &self.api_key {
                            req = req.header("X-API-Key", k);
                        }
                        req.call().with_context(|| format!("DELETE {url}"))?
                    }
                    other => bail!("unsupported HTTP method {other}"),
                };
                let status = resp.status().as_u16();
                let txt = resp.body_mut().read_to_string().unwrap_or_default();
                Ok((status, txt))
            }
        }
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        let (status, body) = self.request("GET", path, None)?;
        if !(200..300).contains(&status) {
            bail!("HTTP {status}: {body}");
        }
        serde_json::from_str(&body)
            .with_context(|| format!("decoding JSON from {}{path}", self.display_url))
    }

    fn post_json(&self, path: &str, body: &str) -> Result<String> {
        let (status, txt) = self.request("POST", path, Some(body))?;
        if !(200..300).contains(&status) {
            bail!("HTTP {status}: {txt}");
        }
        Ok(txt)
    }

    fn patch_json(&self, path: &str, body: &str) -> Result<()> {
        let (status, txt) = self.request("PATCH", path, Some(body))?;
        if !(200..300).contains(&status) {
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
                    && prev.status.sandbox == status.sandbox
                    && prev.status.traps_armed == status.traps_armed
                    && prev.status.timemachine_snapshots == status.timemachine_snapshots
                    && prev.status.timemachine_endangered == status.timemachine_endangered
                    && prev.status.edr_alerts == status.edr_alerts
                    && prev.status.vaccines_count == status.vaccines_count
                    && prev.status.watch_paused == status.watch_paused
                    && prev.status.netgraph_mode == status.netgraph_mode
                    && prev.status.persistence_added_count == status.persistence_added_count;
                if summary_unchanged {
                    AgentSnapshot {
                        connected: true,
                        error: None,
                        status,
                        quarantine: prev.quarantine.clone(),
                        events: prev.events.clone(),
                        config: prev.config.clone(),
                        immune: prev.immune.clone(),
                        shield: prev.shield.clone(),
                        netgraph: prev.netgraph.clone(),
                        ai_models: prev.ai_models.clone(),
                        persistence: prev.persistence.clone(),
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
        let immune = self.get_json("/agent/immune").unwrap_or_default();
        let shield = self.get_json("/agent/shield").unwrap_or_default();
        let netgraph = self.get_json("/agent/netgraph").unwrap_or_default();
        let ai_models = self.get_json("/agent/ai-models").unwrap_or_default();
        let persistence = self.get_json("/agent/persistence").unwrap_or_default();
        AgentSnapshot {
            connected: true,
            error: None,
            status,
            quarantine,
            events,
            config,
            immune,
            shield,
            netgraph,
            ai_models,
            persistence,
            active_scan: prev_scan,
        }
    }

    /// Blocking SSE reader loop for `GET /agent/events` (run on a dedicated background thread).
    pub fn stream_events_once<F: FnMut(AgentEvent)>(&self, mut on_event: F) -> Result<()> {
        match &self.endpoint {
            #[cfg(unix)]
            AgentEndpoint::Unix(sock) => {
                unix_stream_events_once(sock, self.api_key.as_deref(), on_event)
            }
            AgentEndpoint::Http(base) => {
                let url = format!("{base}/agent/events");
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
        }
    }

    pub fn restore_quarantine(&self, id: &str) -> Result<()> {
        let _ = self.post_json(&format!("/agent/quarantine/{id}/restore"), "{}")?;
        Ok(())
    }

    pub fn delete_quarantine(&self, id: &str) -> Result<()> {
        let (status, txt) = self.request("DELETE", &format!("/agent/quarantine/{id}"), None)?;
        if !(200..300).contains(&status) {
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

    pub fn patch_notifications(&self, enabled: bool) -> Result<()> {
        let body = serde_json::json!({ "desktop_notifications": enabled }).to_string();
        self.patch_json("/agent/config", &body)
    }

    pub fn patch_ml_enabled(&self, enabled: bool) -> Result<()> {
        let body = serde_json::json!({ "ml_enabled": enabled }).to_string();
        self.patch_json("/agent/config", &body)
    }

    pub fn patch_immune_toggles(
        &self,
        immune_traps_enabled: bool,
        timemachine_enabled: bool,
        edr_enabled: bool,
    ) -> Result<()> {
        let body = serde_json::json!({
            "immune_traps_enabled": immune_traps_enabled,
            "timemachine_enabled": timemachine_enabled,
            "edr_enabled": edr_enabled
        })
        .to_string();
        self.patch_json("/agent/config", &body)
    }

    pub fn arm_immune_traps(&self) -> Result<ImmuneTrapsStatus> {
        let txt = self.post_json("/agent/immune/arm", "{}")?;
        serde_json::from_str(&txt).context("decoding /agent/immune/arm response")
    }

    pub fn verify_immune_traps(&self) -> Result<bool> {
        let txt = self.post_json("/agent/immune/verify", "{\"freeze\":false}")?;
        let v: serde_json::Value = serde_json::from_str(&txt).context("decoding verify")?;
        Ok(v.get("ok").and_then(|b| b.as_bool()).unwrap_or(true))
    }

    pub fn rollback_timemachine(&self, include_modified: bool) -> Result<RollbackReceipt> {
        let body = serde_json::json!({ "include_modified": include_modified }).to_string();
        let txt = self.post_json("/agent/rollback", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/rollback response")
    }

    pub fn scan_edr_processes(&self) -> Result<Vec<ProcessFinding>> {
        self.get_json("/agent/edr/processes")
    }

    pub fn control_edr_process(&self, pid: u32, action: &str) -> Result<String> {
        let body = serde_json::json!({ "pid": pid, "action": action }).to_string();
        let txt = self.post_json("/agent/edr/process", &body)?;
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
        Ok(v.get("result")
            .and_then(|s| s.as_str())
            .unwrap_or("ok")
            .to_string())
    }

    pub fn memscan_process(&self, pid: u32) -> Result<MemScanResponse> {
        let body = serde_json::json!({ "pid": pid }).to_string();
        let txt = self.post_json("/agent/edr/memscan", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/edr/memscan response")
    }

    pub fn detonate_path(&self, path: &str, timeout_ms: u64) -> Result<DetonationReport> {
        let body = serde_json::json!({ "path": path, "timeout_ms": timeout_ms }).to_string();
        let txt = self.post_json("/agent/detonate", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/detonate response")
    }

    pub fn detonate_quarantine(
        &self,
        quarantine_id: &str,
        timeout_ms: u64,
    ) -> Result<DetonationReport> {
        let body =
            serde_json::json!({ "quarantine_id": quarantine_id, "timeout_ms": timeout_ms })
                .to_string();
        let txt = self.post_json("/agent/detonate", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/detonate response")
    }

    pub fn audit_posture(&self, offline: bool) -> Result<PostureReport> {
        let body = serde_json::json!({ "offline": offline }).to_string();
        let txt = self.post_json("/agent/posture/audit", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/posture/audit response")
    }

    pub fn synthesize_vaccine_quarantine(&self, quarantine_id: &str) -> Result<VaccineArtifact> {
        let body = serde_json::json!({ "quarantine_id": quarantine_id, "verify": true }).to_string();
        let txt = self.post_json("/agent/vaccine", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/vaccine response")
    }

    pub fn analyze_soc_quarantine(&self, quarantine_id: &str) -> Result<SocDossier> {
        let body = serde_json::json!({ "quarantine_id": quarantine_id }).to_string();
        let txt = self.post_json("/agent/soc", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/soc response")
    }

    pub fn set_app_shield(&self, app: &str, enable: bool) -> Result<()> {
        let body = serde_json::json!({ "app": app, "enable": enable }).to_string();
        let _ = self.post_json("/agent/shield", &body)?;
        Ok(())
    }

    pub fn set_netgraph_policy(
        &self,
        enforcement_mode: Option<&str>,
        app: Option<&str>,
        action: Option<&str>,
    ) -> Result<()> {
        let mut map = serde_json::Map::new();
        if let Some(m) = enforcement_mode {
            map.insert("enforcement_mode".into(), serde_json::json!(m));
        }
        if let (Some(a), Some(act)) = (app, action) {
            map.insert("app".into(), serde_json::json!(a));
            map.insert("action".into(), serde_json::json!(act));
        }
        let body = serde_json::Value::Object(map).to_string();
        let _ = self.post_json("/agent/netgraph/policy", &body)?;
        Ok(())
    }

    pub fn manage_ai_model(&self, id: &str, action: &str) -> Result<()> {
        let body = serde_json::json!({ "id": id, "action": action }).to_string();
        let _ = self.post_json("/agent/ai-models", &body)?;
        Ok(())
    }

    pub fn trigger_preset_scan(&self, preset: &str, quarantine: bool) -> Result<String> {
        let body = serde_json::json!({ "preset": preset, "quarantine": quarantine }).to_string();
        let txt = self.post_json("/agent/scan-path", &body)?;
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
        Ok(v.get("job_id").and_then(|s| s.as_str()).unwrap_or("").to_string())
    }

    pub fn cancel_scan(&self, job_id: &str) -> Result<bool> {
        let txt = self.post_json(&format!("/agent/scan/{job_id}/cancel"), "{}")?;
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
        Ok(v.get("cancelled").and_then(|b| b.as_bool()).unwrap_or(false))
    }

    pub fn set_watch_paused(&self, paused: bool) -> Result<()> {
        let body = serde_json::json!({ "paused": paused }).to_string();
        let _ = self.post_json("/agent/pause", &body)?;
        Ok(())
    }

    pub fn restore_and_trust_quarantine(&self, id: &str) -> Result<()> {
        let _ = self.post_json(&format!("/agent/quarantine/{id}/restore-trust"), "{}")?;
        Ok(())
    }

    pub fn disarm_and_restore_quarantine(&self, id: &str, strict: bool) -> Result<SanitizeResponse> {
        let body = serde_json::json!({ "strict": strict }).to_string();
        let txt = self.post_json(&format!("/agent/quarantine/{id}/disarm-restore"), &body)?;
        serde_json::from_str(&txt).context("decoding disarm-restore response")
    }

    pub fn inspect_quarantine(&self, id: &str) -> Result<QuarantineInspection> {
        self.get_json(&format!("/agent/quarantine/{id}/inspect"))
    }

    pub fn sanitize_file(&self, path: &str, strict: bool) -> Result<SanitizeResponse> {
        let body = serde_json::json!({ "path": path, "strict": strict, "strip_prompts": true }).to_string();
        let txt = self.post_json("/agent/sanitize", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/sanitize response")
    }

    pub fn check_url(&self, url: &str) -> Result<UrlCheckResponse> {
        let body = serde_json::json!({ "url": url }).to_string();
        let txt = self.post_json("/agent/url-check", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/url-check response")
    }

    pub fn check_prompt_file(&self, path: &str) -> Result<PromptShieldReport> {
        let body = serde_json::json!({ "path": path }).to_string();
        let txt = self.post_json("/agent/prompt-check", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/prompt-check response")
    }

    pub fn check_prompt_text(&self, text: &str) -> Result<PromptShieldReport> {
        let body = serde_json::json!({ "text": text }).to_string();
        let txt = self.post_json("/agent/prompt-check", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/prompt-check response")
    }

    pub fn fetch_persistence(&self) -> Result<PersistenceReport> {
        self.get_json("/agent/persistence")
    }

    pub fn save_persistence_baseline(&self) -> Result<PersistenceReport> {
        let txt = self.post_json("/agent/persistence/baseline", "{}")?;
        serde_json::from_str(&txt).context("decoding /agent/persistence/baseline response")
    }

    pub fn apply_systemd_dropin(&self, service: &str, allow_network: bool) -> Result<String> {
        let body = serde_json::json!({ "service": service, "allow_network": allow_network }).to_string();
        let txt = self.post_json("/agent/posture/apply-dropin", &body)?;
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
        Ok(v.get("path").and_then(|s| s.as_str()).unwrap_or("applied").to_string())
    }

    pub fn scan_lockfiles(&self, path: &str, offline: bool) -> Result<LockfileScanReport> {
        let body = serde_json::json!({ "path": path, "offline": offline }).to_string();
        let txt = self.post_json("/agent/posture/lockfiles", &body)?;
        serde_json::from_str(&txt).context("decoding /agent/posture/lockfiles response")
    }

    pub fn export_report(&self, format: &str, quarantine_id: Option<&str>) -> Result<String> {
        let mut map = serde_json::Map::new();
        map.insert("format".into(), serde_json::json!(format));
        if let Some(q) = quarantine_id {
            map.insert("quarantine_id".into(), serde_json::json!(q));
        }
        let body = serde_json::Value::Object(map).to_string();
        let txt = self.post_json("/agent/report", &body)?;
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_default();
        Ok(v.get("content").and_then(|s| s.as_str()).unwrap_or(&txt).to_string())
    }

    pub fn patch_config_json(&self, val: serde_json::Value) -> Result<()> {
        self.patch_json("/agent/config", &val.to_string())
    }
}

/// Escape Pango/XML metacharacters and strip control characters from untrusted file paths
/// before passing text to desktop notification daemons.
pub fn sanitize_notification_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut count = 0usize;
    for ch in raw.chars() {
        if count >= max_chars {
            out.push('…');
            break;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => continue,
            c => out.push(c),
        }
        count += 1;
    }
    out
}

pub fn is_flatpak() -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new("/.flatpak-info").exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// When running inside a Flatpak sandbox, ask the XDG Background Portal to allow
/// `scour-agent-start` to run in the background and autostart on login.
pub fn request_flatpak_background_autostart() {
    #[cfg(target_os = "linux")]
    if is_flatpak() {
        let _ = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.portal.Desktop",
                "--object-path",
                "/org/freedesktop/portal/desktop",
                "--method",
                "org.freedesktop.portal.Background.RequestBackground",
                "''",
                "{'reason': <'Real-time malware protection and quarantine monitoring'>, 'autostart': <true>, 'background': <true>, 'commandline': <['scour-agent-start']>}",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

fn gvariant_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Emit a best-effort native desktop notification (non-blocking, zero extra C dependencies).
/// Note: when `scour-desktop` is closed, background notifications are emitted by `scour agent`.
pub fn send_desktop_notification(title: &str, body: &str, critical: bool) {
    let safe_title = sanitize_notification_text(title, 120);
    let safe_body = sanitize_notification_text(body, 280);
    #[cfg(target_os = "linux")]
    {
        let desktop_id = if is_flatpak() {
            "ch.digital4you.Scour"
        } else {
            "scour-desktop"
        };
        let icon_arg = format!("--icon={desktop_id}");
        let hint_arg = format!("string:desktop-entry:{desktop_id}");
        let urgency = if critical { "critical" } else { "normal" };
        let spawned = Command::new("notify-send")
            .args([
                "--app-name=Scour",
                &icon_arg,
                "--urgency",
                urgency,
                "--hint",
                &hint_arg,
                "--",
                &safe_title,
                &safe_body,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok();
        if !spawned {
            let gv_icon = gvariant_quote(desktop_id);
            let gv_title = gvariant_quote(&safe_title);
            let gv_body = gvariant_quote(&safe_body);
            let urg_byte = if critical { 2 } else { 1 };
            let gv_hints = format!("{{'urgency': <byte {urg_byte}>, 'desktop-entry': <{gv_icon}>}}");
            let _ = Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.Notifications",
                    "--object-path",
                    "/org/freedesktop/Notifications",
                    "--method",
                    "org.freedesktop.Notifications.Notify",
                    "'Scour'",
                    "0",
                    &gv_icon,
                    &gv_title,
                    &gv_body,
                    "[]",
                    &gv_hints,
                    "0",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            esc(&safe_body),
            esc(&safe_title)
        );
        let _ = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let _ = critical;
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (safe_title, safe_body, critical);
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
        assert!(!st.desktop_notifications);
        assert!(st.feed_status.is_empty());
        assert_eq!(format_uptime(st.uptime_s), "2m 5s");
        assert_eq!(format_bytes(68), "68 B");
        assert_eq!(format_bytes(4_500_000), "4.3 MiB");

        let q_json = r#"[{"id":"q-1-abcd","original_path":"/tmp/eicar.com","filename":"eicar.com","blake3":"abcd","size":68,"verdict":"infected","matches":["Eicar-Test-Signature"],"detected_type":"text","quarantined_at":1700000000}]"#;
        let qs: Vec<QuarantineEntry> = serde_json::from_str(q_json).unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].matches, vec!["Eicar-Test-Signature"]);

        let imm_json = r#"{"traps":{"armed":5,"intact":5,"tripped":0,"traps":[{"path":"/home/u/Downloads/.00_scour_canary_ledger.pdf","kind":"ransomware_canary_pdf","intact":true}]},"timemachine":{"enabled":true,"snapshots":42,"endangered":0,"vault_bytes":65536},"edr_findings":[],"vaccines_count":2,"vaccines":["Scour_Vaccine_abc.yar"],"last_posture":null}"#;
        let imm: ImmuneSnapshot = serde_json::from_str(imm_json).unwrap();
        assert_eq!(imm.traps.armed, 5);
        assert_eq!(imm.timemachine.snapshots, 42);
        assert_eq!(imm.vaccines_count, 2);

        let det_json = r#"{"path":"/tmp/x.sh","verdict":"malicious","score":100,"elapsed_ms":112,"sandbox_backend":"bwrap+strace","timed_out":false,"exec_spawns":[],"network_attempts":[],"honey_touched":["read ~/.ssh/id_ed25519"],"dropped_files":["tmp/exfil.txt"],"dropped_hits":[],"signals":["1 honey access"]}"#;
        let det: DetonationReport = serde_json::from_str(det_json).unwrap();
        assert_eq!(det.verdict, "malicious");
        assert_eq!(det.score, 100);

        let soc_json = r#"{"severity":"high","summary":"Detected ML.ZeroDay.Script","mitre_tactics":["TA0011 Command and Control"],"recommendations":["Keep isolated"],"llm_used":false,"llm_model":null,"llm_analysis":null}"#;
        let soc: SocDossier = serde_json::from_str(soc_json).unwrap();
        assert_eq!(soc.severity, "high");
        assert!(!soc.llm_used);
    }

    #[test]
    fn test_endpoint_parsing() {
        assert_eq!(
            AgentEndpoint::parse("http://127.0.0.1:8081/"),
            AgentEndpoint::Http("http://127.0.0.1:8081".into())
        );
        assert!(AgentEndpoint::parse("http://127.0.0.1:8081").is_local());
        assert!(!AgentEndpoint::parse("http://10.0.0.5:8081").is_local());
        #[cfg(unix)]
        {
            let ep = AgentEndpoint::parse("unix:///run/user/1000/scour/agent.sock");
            assert_eq!(
                ep,
                AgentEndpoint::Unix(PathBuf::from("/run/user/1000/scour/agent.sock"))
            );
            assert!(ep.is_local());
            assert_eq!(ep.listen_arg(), "unix:///run/user/1000/scour/agent.sock");
        assert_eq!(ep.short_label(), "Local socket");
        }
        assert_eq!(
            sanitize_notification_text("<b>bad</b> & \nfile", 64),
            "&lt;b&gt;bad&lt;/b&gt; &amp;  file"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_unix_socket_http_and_sse_roundtrip() {
        use std::os::unix::net::UnixListener;

        let sock = std::env::temp_dir().join(format!("scour_desktop_uds_{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();
        let sock_clone = sock.clone();

        let srv = std::thread::spawn(move || {
            for i in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                }
                if i == 0 {
                    assert!(req_line.starts_with("GET /agent/status "));
                    let body = r#"{"status":"ok","version":"0.1.1","uptime_s":5,"scanner_url":"http://127.0.0.1:9","scanner_healthy":true,"sandbox":"landlock-v5(fs)","db_version":"1","watching":[],"auto_quarantine":true,"policy_strict":false,"files_scanned":0,"threats_detected":0,"quarantine_count":0,"updating":false}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    assert!(req_line.starts_with("GET /agent/events "));
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n: heartbeat\n\ndata: {\"type\":\"update_complete\",\"ok\":true,\"timestamp\":1}\n\n";
                    stream.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        let client = AgentClient::new(format!("unix://{}", sock_clone.display()), None);
        assert!(client.is_reachable());

        let mut events = Vec::new();
        client
            .stream_events_once(|ev| events.push(ev))
            .expect("SSE over UDS");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "update_complete");
        assert_eq!(events[0].ok, Some(true));

        srv.join().unwrap();
        let _ = std::fs::remove_file(&sock);
    }
}

#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod icons;
mod theme;
mod tray;
mod views;

use api::{
    ActiveScanProgress, AgentClient, AgentSnapshot, DetonationReport, LockfileScanReport,
    MemScanResponse, PromptShieldReport, QuarantineInspection, SanitizeResponse, SocDossier,
    UrlCheckResponse, VaccineArtifact, format_count,
};
use gpui::{
    AnyElement, App, Bounds, BoxShadow, ClipboardItem, Context, Corners, CursorStyle, Decorations,
    ExternalPaths, FocusHandle, Focusable, FontWeight, HitboxBehavior, Hsla, IntoElement,
    KeyDownEvent, MAX_BUTTONS_PER_SIDE, MouseButton, ParentElement, PathPromptOptions, Pixels,
    Point, Render, ResizeEdge, SharedString, Size, Styled, Tiling, TitlebarOptions, Window,
    WindowBounds, WindowButton, WindowButtonLayout, WindowControlArea, WindowOptions, canvas, div,
    point, prelude::*, px, rgb, size, transparent_black,
};
use icons::icon;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{AgentProfile, ColorMode, DarkVariant, DesktopPrefs, Theme};
use tray::{TrayHandle, TrayStatus};

const CSD_SHADOW: Pixels = px(10.0);
const CSD_ROUNDING: Pixels = px(10.0);
const CSD_BORDER: Pixels = px(1.0);
const TITLEBAR_HEIGHT: Pixels = px(34.0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Immune,
    Quarantine,
    Activity,
    Protection,
    Tools,
}

impl Tab {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "overview" => Some(Self::Overview),
            "immune" | "edr" | "defense" => Some(Self::Immune),
            "quarantine" => Some(Self::Quarantine),
            "activity" => Some(Self::Activity),
            "protection" | "feeds" | "settings" => Some(Self::Protection),
            "tools" | "cdr" | "url" | "prompt" => Some(Self::Tools),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityFilter {
    All,
    Threats,
    Scans,
    Updates,
}

/// Zero-allocation async notification primitive so background threads wake the UI immediately
/// with zero idle polling timer overhead.
pub struct WakeSignal {
    notified: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl WakeSignal {
    fn new() -> Self {
        Self {
            notified: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    pub fn notify(&self) {
        self.notified.store(true, Ordering::Release);
        if let Some(w) = self.waker.lock().ok().and_then(|mut g| g.take()) {
            w.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if self.notified.swap(false, Ordering::AcqRel) {
                return Poll::Ready(());
            }
            if let Ok(mut g) = self.waker.lock() {
                *g = Some(cx.waker().clone());
            }
            if self.notified.swap(false, Ordering::AcqRel) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

pub struct SharedState {
    pub snapshot: Mutex<Arc<AgentSnapshot>>,
    pub banner: Mutex<Option<(bool, String)>>,
    pub detonation: Mutex<Option<DetonationReport>>,
    pub soc_dossier: Mutex<Option<(String, SocDossier)>>,
    pub vaccine: Mutex<Option<VaccineArtifact>>,
    pub memscan: Mutex<Option<MemScanResponse>>,
    pub inspection: Mutex<Option<(String, QuarantineInspection)>>,
    pub last_cdr: Mutex<Option<SanitizeResponse>>,
    pub last_url_check: Mutex<Option<UrlCheckResponse>>,
    pub last_prompt_check: Mutex<Option<(String, PromptShieldReport)>>,
    pub last_lockfile_scan: Mutex<Option<LockfileScanReport>>,
    pub last_progress_wake: Mutex<Option<Instant>>,
    pub notifications_enabled: AtomicBool,
    pub tray: TrayHandle,
    pub wake: WakeSignal,
}

impl SharedState {
    pub fn snapshot(&self) -> Arc<AgentSnapshot> {
        self.snapshot
            .lock()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(AgentSnapshot::default()))
    }

    pub fn banner(&self) -> Option<(bool, String)> {
        self.banner.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_banner(&self, ok: bool, msg: String) {
        if let Ok(mut b) = self.banner.lock() {
            *b = Some((ok, msg));
        }
        self.wake.notify();
    }

    pub fn clear_banner(&self) {
        if let Ok(mut b) = self.banner.lock() {
            *b = None;
        }
    }

    pub fn set_detonation(&self, rep: DetonationReport) {
        if let Ok(mut g) = self.detonation.lock() {
            *g = Some(rep);
        }
        self.wake.notify();
    }

    pub fn set_soc_dossier(&self, label: String, d: SocDossier) {
        if let Ok(mut g) = self.soc_dossier.lock() {
            *g = Some((label, d));
        }
        self.wake.notify();
    }

    pub fn set_vaccine(&self, v: VaccineArtifact) {
        if let Ok(mut g) = self.vaccine.lock() {
            *g = Some(v);
        }
        self.wake.notify();
    }

    pub fn set_memscan(&self, m: MemScanResponse) {
        if let Ok(mut g) = self.memscan.lock() {
            *g = Some(m);
        }
        self.wake.notify();
    }

    pub fn set_inspection(&self, label: String, i: QuarantineInspection) {
        if let Ok(mut g) = self.inspection.lock() {
            *g = Some((label, i));
        }
        self.wake.notify();
    }

    pub fn set_cdr(&self, r: SanitizeResponse) {
        if let Ok(mut g) = self.last_cdr.lock() {
            *g = Some(r);
        }
        self.wake.notify();
    }

    pub fn set_url_check(&self, r: UrlCheckResponse) {
        if let Ok(mut g) = self.last_url_check.lock() {
            *g = Some(r);
        }
        self.wake.notify();
    }

    pub fn set_prompt_check(&self, label: String, r: PromptShieldReport) {
        if let Ok(mut g) = self.last_prompt_check.lock() {
            *g = Some((label, r));
        }
        self.wake.notify();
    }

    pub fn set_lockfile_scan(&self, r: LockfileScanReport) {
        if let Ok(mut g) = self.last_lockfile_scan.lock() {
            *g = Some(r);
        }
        self.wake.notify();
    }

    pub fn update_scan_progress(&self, prog: ActiveScanProgress) {
        if let Ok(mut g) = self.snapshot.lock() {
            let mut next = (**g).clone();
            next.active_scan = Some(prog);
            *g = Arc::new(next);
        }
        let should_wake = self
            .last_progress_wake
            .lock()
            .map(|mut last| {
                let now = Instant::now();
                if last.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(50)) {
                    *last = Some(now);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(true);
        if should_wake {
            self.wake.notify();
        }
    }

    pub fn clear_active_scan(&self) {
        if let Ok(mut g) = self.snapshot.lock()
            && g.active_scan.is_some()
        {
            let mut next = (**g).clone();
            next.active_scan = None;
            *g = Arc::new(next);
        }
        if let Ok(mut last) = self.last_progress_wake.lock() {
            *last = None;
        }
    }

    pub fn mutate_optimistic(&self, f: impl FnOnce(&mut AgentSnapshot)) -> Arc<AgentSnapshot> {
        if let Ok(mut g) = self.snapshot.lock() {
            let mut next = (**g).clone();
            f(&mut next);
            let arc = Arc::new(next);
            *g = Arc::clone(&arc);
            return arc;
        }
        self.snapshot()
    }

    fn sync_tray(&self, snap: &AgentSnapshot) {
        let (st, tip) = if !snap.connected {
            (TrayStatus::Offline, "Scour — Agent offline".into())
        } else if snap.status.quarantine_count > 0 {
            (
                TrayStatus::Alert,
                format!("Scour — {} quarantined threat(s)", snap.status.quarantine_count),
            )
        } else if snap.status.watch_paused {
            (TrayStatus::Paused, "Scour — Real-time watch paused".into())
        } else {
            (
                TrayStatus::Protected,
                format!("Scour — Protected ({} sigs)", format_count(snap.status.signatures)),
            )
        };
        self.tray.update(st, snap.status.quarantine_count, tip);
    }

    pub fn refresh(&self, client: &AgentClient) {
        let prev = self.snapshot();
        let next = client.fetch_snapshot(prev.active_scan.clone());
        self.sync_tray(&next);
        let changed = !prev.visibly_eq(&next);
        if let Ok(mut g) = self.snapshot.lock() {
            *g = Arc::new(next);
        }
        if changed {
            self.wake.notify();
        }
    }

    pub fn light_sync(&self, client: &AgentClient) -> bool {
        let prev = self.snapshot();
        let next = client.fetch_light_sync(&prev);
        self.sync_tray(&next);
        let connected = next.connected;
        let changed = !prev.visibly_eq(&next);
        if let Ok(mut g) = self.snapshot.lock() {
            *g = Arc::new(next);
        }
        if changed {
            self.wake.notify();
        }
        connected
    }
}

pub struct ScourApp {
    pub client: AgentClient,
    pub active_client: Arc<Mutex<AgentClient>>,
    pub shared: Arc<SharedState>,
    pub snap: Arc<AgentSnapshot>,
    pub banner: Option<(bool, String)>,
    pub detonation: Option<DetonationReport>,
    pub soc_dossier: Option<(String, SocDossier)>,
    pub vaccine: Option<VaccineArtifact>,
    pub memscan: Option<MemScanResponse>,
    pub inspection: Option<(String, QuarantineInspection)>,
    pub last_cdr: Option<SanitizeResponse>,
    pub last_url_check: Option<UrlCheckResponse>,
    pub last_prompt_check: Option<(String, PromptShieldReport)>,
    pub last_lockfile_scan: Option<LockfileScanReport>,
    pub cdr_strict: bool,
    pub show_all_traps: bool,
    pub show_all_shield_apps: bool,
    pub prefs: DesktopPrefs,
    pub tab: Tab,
    pub activity_filter: ActivityFilter,
    pub pending_delete: Option<String>,
    pub focus_handle: FocusHandle,
    pub should_move: bool,
    pub resize_edge: Option<ResizeEdge>,
}

impl Focusable for ScourApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ScourApp {
    fn new(
        default_client: AgentClient,
        allow_autostart: bool,
        initial_tab: Tab,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = DesktopPrefs::load();
        let client = if let Some(ref prof_name) = prefs.active_profile
            && let Some(p) = prefs.remote_profiles.iter().find(|r| &r.name == prof_name)
        {
            AgentClient::new(p.url.clone(), p.api_key.clone())
        } else {
            default_client
        };
        let active_client = Arc::new(Mutex::new(client.clone()));
        let init_snap = Arc::new(AgentSnapshot::default());
        let tray = TrayHandle::start(prefs.tray_enabled);
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(Arc::clone(&init_snap)),
            banner: Mutex::new(None),
            detonation: Mutex::new(None),
            soc_dossier: Mutex::new(None),
            vaccine: Mutex::new(None),
            memscan: Mutex::new(None),
            inspection: Mutex::new(None),
            last_cdr: Mutex::new(None),
            last_url_check: Mutex::new(None),
            last_prompt_check: Mutex::new(None),
            last_lockfile_scan: Mutex::new(None),
            last_progress_wake: Mutex::new(None),
            notifications_enabled: AtomicBool::new(prefs.notifications),
            tray,
            wake: WakeSignal::new(),
        });

        // Initial snapshot & auto-start local agent if needed
        {
            let init_client = client.clone();
            let init_shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                api::request_flatpak_background_autostart();
                init_shared.refresh(&init_client);
                if !init_shared.snapshot().connected
                    && allow_autostart
                    && init_client.endpoint().is_local()
                {
                    if let Ok(msg) = api::start_local_agent(init_client.endpoint()) {
                        init_shared.set_banner(true, msg);
                        for _ in 0..20 {
                            std::thread::sleep(Duration::from_millis(300));
                            init_shared.refresh(&init_client);
                            if init_shared.snapshot().connected {
                                init_shared.clear_banner();
                                init_shared.wake.notify();
                                break;
                            }
                        }
                    }
                }
            });
        }

        // Background SSE listener (automatically follows active_client switches)
        {
            let cli_lock = Arc::clone(&active_client);
            let sse_shared = Arc::clone(&shared);
            std::thread::spawn(move || loop {
                let sse_client = cli_lock.lock().unwrap().clone();
                let res = sse_client.stream_events_once(|ev| match ev.kind.as_str() {
                    "scan_progress" => {
                        sse_shared.update_scan_progress(ActiveScanProgress {
                            job_id: ev.job_id.clone().unwrap_or_default(),
                            scanned: ev.scanned.unwrap_or(0),
                            found: ev.found.unwrap_or(0),
                            current: ev.current.clone().unwrap_or_default(),
                        });
                    }
                    "scan_complete" => {
                        sse_shared.clear_active_scan();
                        let found = ev.found.unwrap_or(0);
                        let scanned = ev.scanned.unwrap_or(0);
                        let msg = if ev.cancelled == Some(true) {
                            format!("Scan cancelled after {} files", format_count(scanned))
                        } else if found == 0 {
                            format!("Scan finished — {} files clean", format_count(scanned))
                        } else {
                            format!(
                                "Scan finished — {} scanned, {} threat{} found",
                                format_count(scanned),
                                found,
                                if found == 1 { "" } else { "s" }
                            )
                        };
                        sse_shared.set_banner(found == 0, msg);
                        sse_shared.refresh(&sse_client);
                    }
                    "detection" => {
                        let label = if ev.matches.is_empty() {
                            "threat".to_string()
                        } else {
                            ev.matches.join(", ")
                        };
                        let quarantined = ev.quarantine_id.is_some();
                        let action = if quarantined { "Quarantined" } else { "Detected" };
                        let path_str = ev.path.as_deref().unwrap_or("file");
                        if sse_shared.notifications_enabled.load(Ordering::Relaxed)
                            && !sse_shared.snapshot().status.desktop_notifications
                        {
                            let title = if quarantined {
                                "Scour — Threat quarantined"
                            } else {
                                "Scour — Threat detected"
                            };
                            api::send_desktop_notification(title, &format!("{label} in {path_str}"), true);
                        }
                        sse_shared.set_banner(false, format!("{action} {label} in {path_str}"));
                        sse_shared.refresh(&sse_client);
                    }
                    "canary_trip" => {
                        let p = ev.path.as_deref().unwrap_or("trap");
                        sse_shared.set_banner(false, format!("IMMUNE TRAP TRIPPED at {p} — offending process frozen"));
                        sse_shared.refresh(&sse_client);
                    }
                    "ransomware_burst" => {
                        sse_shared.set_banner(false, "Ransomware mass-encryption burst detected — Time-Machine active".into());
                        sse_shared.refresh(&sse_client);
                    }
                    "edr_alert" => {
                        let pid = ev.pid.unwrap_or(0);
                        let comm = ev.comm.as_deref().unwrap_or("process");
                        let sc = ev.score.unwrap_or(0);
                        sse_shared.set_banner(false, format!("EDR Alert: PID {pid} ({comm}) behavioral score {sc}"));
                        sse_shared.refresh(&sse_client);
                    }
                    "netgraph_enforced" => {
                        let pid = ev.pid.unwrap_or(0);
                        let comm = ev.comm.as_deref().unwrap_or("process");
                        sse_shared.set_banner(false, format!("Outbound Guard froze PID {pid} ({comm})"));
                        sse_shared.refresh(&sse_client);
                    }
                    "usb_mounted" => {
                        let p = ev.path.as_deref().unwrap_or("USB");
                        sse_shared.set_banner(true, format!("Scanning removable media: {p}"));
                        sse_shared.refresh(&sse_client);
                    }
                    "update_complete" => {
                        if ev.ok.unwrap_or(false) {
                            sse_shared.set_banner(true, "Signature & URL feeds updated and reloaded".into());
                        } else {
                            sse_shared.set_banner(false, format!("Feed update failed: {}", ev.error.as_deref().unwrap_or("error")));
                        }
                        sse_shared.refresh(&sse_client);
                    }
                    _ => {
                        sse_shared.refresh(&sse_client);
                    }
                });
                if res.is_err() {
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }

        // Low-overhead differential sync
        {
            let cli_lock = Arc::clone(&active_client);
            let poll_shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                let mut connected = true;
                loop {
                    std::thread::sleep(Duration::from_secs(if connected { 10 } else { 3 }));
                    let poll_client = cli_lock.lock().unwrap().clone();
                    connected = poll_shared.light_sync(&poll_client);
                }
            });
        }

        // Event-driven UI wakeup
        let ui_shared = Arc::clone(&shared);
        cx.spawn(async move |this, cx| loop {
            ui_shared.wake.wait().await;
            let next_snap = ui_shared.snapshot();
            let next_banner = ui_shared.banner();
            let next_det = ui_shared.detonation.lock().ok().and_then(|g| g.clone());
            let next_soc = ui_shared.soc_dossier.lock().ok().and_then(|g| g.clone());
            let next_vac = ui_shared.vaccine.lock().ok().and_then(|g| g.clone());
            let next_mem = ui_shared.memscan.lock().ok().and_then(|g| g.clone());
            let next_insp = ui_shared.inspection.lock().ok().and_then(|g| g.clone());
            let next_cdr = ui_shared.last_cdr.lock().ok().and_then(|g| g.clone());
            let next_url = ui_shared.last_url_check.lock().ok().and_then(|g| g.clone());
            let next_pr = ui_shared.last_prompt_check.lock().ok().and_then(|g| g.clone());
            let next_lf = ui_shared.last_lockfile_scan.lock().ok().and_then(|g| g.clone());
            if this
                .update(cx, |this, cx| {
                    this.snap = next_snap;
                    this.banner = next_banner;
                    this.detonation = next_det;
                    this.soc_dossier = next_soc;
                    this.vaccine = next_vac;
                    this.memscan = next_mem;
                    this.inspection = next_insp;
                    this.last_cdr = next_cdr;
                    this.last_url_check = next_url;
                    this.last_prompt_check = next_pr;
                    this.last_lockfile_scan = next_lf;
                    cx.notify();
                })
                .is_err()
            {
                break;
            }
        })
        .detach();

        Self {
            client,
            active_client,
            shared,
            snap: init_snap,
            banner: None,
            detonation: None,
            soc_dossier: None,
            vaccine: None,
            memscan: None,
            inspection: None,
            last_cdr: None,
            last_url_check: None,
            last_prompt_check: None,
            last_lockfile_scan: None,
            cdr_strict: false,
            show_all_traps: false,
            show_all_shield_apps: false,
            prefs,
            tab: initial_tab,
            activity_filter: ActivityFilter::All,
            pending_delete: None,
            focus_handle: cx.focus_handle(),
            should_move: false,
            resize_edge: None,
        }
    }

    pub fn set_color_mode(&mut self, mode: ColorMode, cx: &mut Context<Self>) {
        if self.prefs.color_mode != mode {
            self.prefs.color_mode = mode;
            self.prefs.save();
            cx.notify();
        }
    }

    pub fn set_dark_variant(&mut self, variant: DarkVariant, cx: &mut Context<Self>) {
        if self.prefs.dark_variant != variant {
            self.prefs.dark_variant = variant;
            self.prefs.save();
            cx.notify();
        }
    }

    pub fn toggle_tray_enabled(&mut self, cx: &mut Context<Self>) {
        self.prefs.tray_enabled = !self.prefs.tray_enabled;
        self.prefs.save();
        if !self.prefs.tray_enabled {
            self.shared.tray.stop();
        }
        self.shared.set_banner(
            true,
            if self.prefs.tray_enabled {
                "System tray enabled (takes effect on next launch if stopped)".into()
            } else {
                "System tray indicator disabled".into()
            },
        );
        cx.notify();
    }

    pub fn toggle_desktop_notifications(&mut self, cx: &mut Context<Self>) {
        let next = !self.prefs.notifications;
        self.prefs.notifications = next;
        self.shared.notifications_enabled.store(next, Ordering::Relaxed);
        self.prefs.save();
        if self.snap.connected {
            self.apply_optimistic(
                |s| {
                    s.config.desktop_notifications = next;
                    s.status.desktop_notifications = next;
                },
                cx,
            );
            let client = self.client.clone();
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                let _ = client.patch_notifications(next);
                shared.refresh(&client);
            });
        } else {
            cx.notify();
        }
    }

    pub fn dismiss_banner(&mut self, cx: &mut Context<Self>) {
        self.shared.clear_banner();
        self.banner = None;
        cx.notify();
    }

    pub fn apply_optimistic(&mut self, f: impl FnOnce(&mut AgentSnapshot), cx: &mut Context<Self>) {
        self.snap = self.shared.mutate_optimistic(f);
        cx.notify();
    }

    pub fn spawn_bg_action<F>(&self, ok_msg: String, op: F)
    where
        F: FnOnce(&AgentClient) -> anyhow::Result<()> + Send + 'static,
    {
        let client = self.client.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            match op(&client) {
                Ok(()) => shared.set_banner(true, ok_msg),
                Err(e) => shared.set_banner(false, format!("{e:#}")),
            }
            shared.refresh(&client);
        });
    }

    pub fn switch_to_local_agent(&mut self, cx: &mut Context<Self>) {
        let api_key = std::env::var("SCOUR_AGENT_API_KEY").ok();
        let (local, _) = AgentClient::resolve_default(api_key);
        self.client = local.clone();
        *self.active_client.lock().unwrap() = local.clone();
        self.prefs.active_profile = None;
        self.prefs.save();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            shared.set_banner(true, "Switched to local scour agent".into());
            shared.refresh(&local);
        });
        cx.notify();
    }

    pub fn switch_to_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(p) = self.prefs.remote_profiles.iter().find(|r| r.name == name).cloned() else {
            return;
        };
        let next = AgentClient::new(p.url.clone(), p.api_key.clone());
        self.client = next.clone();
        *self.active_client.lock().unwrap() = next.clone();
        self.prefs.active_profile = Some(p.name.clone());
        self.prefs.save();
        let shared = self.shared.clone();
        let label = p.name.clone();
        std::thread::spawn(move || {
            shared.set_banner(true, format!("Switched to remote agent '{label}'"));
            shared.refresh(&next);
        });
        cx.notify();
    }

    pub fn remove_remote_profile(&mut self, name: &str, cx: &mut Context<Self>) {
        self.prefs.remote_profiles.retain(|p| p.name != name);
        if self.prefs.active_profile.as_deref() == Some(name) {
            self.switch_to_local_agent(cx);
        } else {
            self.prefs.save();
            cx.notify();
        }
    }

    pub fn add_remote_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let raw = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        let trimmed = raw.trim();
        if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
            self.shared.set_banner(
                false,
                "Copy a remote agent URL to your clipboard first (e.g. `http://10.0.0.5:8081` or `http://10.0.0.5:8081|API_KEY`)".into(),
            );
            return;
        }
        let (url, key) = match trimmed.split_once('|') {
            Some((u, k)) => (u.trim().to_string(), Some(k.trim().to_string())),
            None => (trimmed.to_string(), None),
        };
        let host_label = url
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or("remote")
            .to_string();
        if !self.prefs.remote_profiles.iter().any(|p| p.url == url) {
            self.prefs.remote_profiles.push(AgentProfile {
                name: host_label.clone(),
                url,
                api_key: key,
            });
            self.prefs.save();
        }
        self.switch_to_profile(&host_label, cx);
    }

    pub fn set_webhook_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let raw = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        let trimmed = raw.trim().to_string();
        if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
            self.shared.set_banner(
                false,
                "Copy a webhook URL first (e.g. https://ntfy.sh/my-scour-alerts or a Slack/Discord webhook)".into(),
            );
            return;
        }
        let url_c = trimmed.clone();
        self.spawn_bg_action(format!("Saved webhook endpoint {trimmed}"), move |c| {
            c.patch_config_json(serde_json::json!({ "webhook_url": url_c }))
        });
    }

    pub fn toggle_default_audit_log(&mut self, _cx: &mut Context<Self>) {
        let next = if self.snap.config.audit_log_path.is_some() {
            String::new()
        } else {
            api::default_data_dir().join("audit.jsonl").display().to_string()
        };
        let msg = if next.is_empty() {
            "Disabled JSONL audit log".into()
        } else {
            format!("Enabled JSONL audit log at {next}")
        };
        self.spawn_bg_action(msg, move |c| {
            c.patch_config_json(serde_json::json!({ "audit_log_path": next }))
        });
    }

    pub fn open_scan_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Select files or folders to scan with scour".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let count = paths.len();
                let first = paths[0].to_string_lossy().into_owned();
                let list: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
                std::thread::spawn(move || {
                    for p in &list {
                        if let Err(e) = client.trigger_scan_path(p, false) {
                            shared.set_banner(false, format!("Scan failed: {e:#}"));
                            shared.refresh(&client);
                            return;
                        }
                    }
                    let msg = if count == 1 { format!("Scanning {first}") } else { format!("Scanning {count} selected paths") };
                    shared.set_banner(true, msg);
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    pub fn open_cdr_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select a PDF, Office doc, image, SVG/HTML, or ZIP to disarm via CDR".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        let strict = self.cdr_strict;
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first()
            {
                let p = first.to_string_lossy().into_owned();
                shared.set_banner(true, format!("Running pure-Rust CDR on {p}..."));
                std::thread::spawn(move || match client.sanitize_file(&p, strict) {
                    Ok(res) => {
                        let out = res.output_path.clone();
                        let n = res.cdr.actions.len();
                        shared.set_cdr(res);
                        shared.set_banner(true, format!("CDR created clean copy -> {out} ({n} disarm actions)"));
                    }
                    Err(e) => shared.set_banner(false, format!("CDR failed: {e:#}")),
                });
                let _ = this.update(cx, |this, cx| {
                    this.tab = Tab::Tools;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn check_url_string(&self, url: String) {
        let client = self.client.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || match client.check_url(&url) {
            Ok(rep) => {
                let bad = rep.result.status == "listed" || rep.result.suspicious;
                let msg = format!(
                    "Offline URL check: {} (score {}, {} levels)",
                    rep.result.status.to_uppercase(),
                    rep.result.score,
                    rep.result.levels.len()
                );
                shared.set_url_check(rep);
                shared.set_banner(!bad, msg);
            }
            Err(e) => shared.set_banner(false, format!("URL check failed: {e:#}")),
        });
    }

    pub fn check_url_from_clipboard(&self, cx: &mut Context<Self>) {
        let raw = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            self.shared.set_banner(false, "Clipboard is empty — copy a URL to inspect offline".into());
            return;
        }
        self.check_url_string(trimmed);
    }

    pub fn check_prompt_clipboard(&self, cx: &mut Context<Self>) {
        let raw = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        if raw.trim().is_empty() {
            self.shared.set_banner(false, "Clipboard is empty — copy text to inspect for prompt injections".into());
            return;
        }
        let client = self.client.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || match client.check_prompt_text(&raw) {
            Ok(rep) => {
                let ok = !rep.alert && !rep.suspicious;
                shared.set_prompt_check("Clipboard".into(), rep);
                shared.set_banner(ok, if ok { "Clipboard text clean (no prompt injections or hidden Unicode)".into() } else { "Prompt-injection or hidden Unicode stego detected in clipboard!".into() });
            }
            Err(e) => shared.set_banner(false, format!("Prompt check failed: {e:#}")),
        });
    }

    pub fn open_prompt_file_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select a document or text file to scan for AI prompt injections & stego".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first()
            {
                let p = first.to_string_lossy().into_owned();
                let label = first.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
                std::thread::spawn(move || match client.check_prompt_file(&p) {
                    Ok(rep) => {
                        let ok = !rep.alert && !rep.suspicious;
                        shared.set_prompt_check(label, rep);
                        shared.set_banner(ok, if ok { "Document clean of hidden prompts & Unicode stego".into() } else { "Prompt injection or hidden channel detected!".into() });
                    }
                    Err(e) => shared.set_banner(false, format!("Prompt scan failed: {e:#}")),
                });
            }
        })
        .detach();
    }

    pub fn open_lockfile_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some("Select a project directory or lockfile (Cargo.lock, package-lock.json, requirements.txt, go.sum)".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first()
            {
                let p = first.to_string_lossy().into_owned();
                shared.set_banner(true, format!("Auditing project lockfiles in {p} against OSV.dev..."));
                std::thread::spawn(move || match client.scan_lockfiles(&p, false) {
                    Ok(rep) => {
                        let ok = rep.vulnerable_count == 0;
                        let msg = format!("Lockfile audit: {} packages checked, {} vulnerable", rep.packages_checked, rep.vulnerable_count);
                        shared.set_lockfile_scan(rep);
                        shared.set_banner(ok, msg);
                    }
                    Err(e) => shared.set_banner(false, format!("Lockfile audit failed: {e:#}")),
                });
            }
        })
        .detach();
    }

    pub fn export_report_to_downloads(&self, fmt: &str, qid: Option<String>, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let shared = self.shared.clone();
        let format_owned = fmt.to_string();
        match client.export_report(&format_owned, qid.as_deref()) {
            Ok(content) => {
                cx.write_to_clipboard(ClipboardItem::new_string(content.clone()));
                let ext = if format_owned == "json" { "json" } else { "md" };
                let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let out_dir = std::env::var("HOME")
                    .ok()
                    .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(std::env::temp_dir);
                let dest = out_dir.join(format!("scour-report-{ts}.{ext}"));
                let _ = std::fs::write(&dest, &content);
                shared.set_banner(true, format!("Exported report to {} (and copied to clipboard)", dest.display()));
            }
            Err(e) => shared.set_banner(false, format!("Export failed: {e:#}")),
        }
    }

    pub fn open_detonate_picker(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select a file to detonate inside Scour's 500ms networkless micro-sandbox".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first()
            {
                let p = first.to_string_lossy().into_owned();
                shared.set_banner(true, format!("Detonating {p} in networkless micro-sandbox..."));
                std::thread::spawn(move || {
                    match client.detonate_path(&p, 500) {
                        Ok(rep) => {
                            let ok = rep.verdict == "clean";
                            let msg = format!("Micro-sandbox verdict: {} (score {}, {} ms)", rep.verdict.to_uppercase(), rep.score, rep.elapsed_ms);
                            shared.set_detonation(rep);
                            shared.set_banner(ok, msg);
                        }
                        Err(e) => shared.set_banner(false, format!("Detonation failed: {e:#}")),
                    }
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |this, cx| {
                    this.tab = Tab::Immune;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn open_watch_folder_picker(&mut self, current_paths: Vec<String>, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Add folder to real-time protection".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let mut next = current_paths;
                let mut added = 0usize;
                for p in paths {
                    let s = p.to_string_lossy().into_owned();
                    if !next.iter().any(|existing| existing == &s) {
                        next.push(s);
                        added += 1;
                    }
                }
                if added == 0 {
                    return;
                }
                std::thread::spawn(move || {
                    match client.patch_watch_paths(&next) {
                        Ok(()) => shared.set_banner(true, format!("Added {} folder{} to real-time watch", added, if added == 1 { "" } else { "s" })),
                        Err(e) => shared.set_banner(false, format!("Could not add folder: {e:#}")),
                    }
                    shared.refresh(&client);
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    pub fn open_exclude_folder_picker(&mut self, current_excludes: Vec<String>, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Select folder(s) to exclude from scanning".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let mut next = current_excludes;
                for p in paths {
                    let s = p.to_string_lossy().into_owned();
                    if !next.iter().any(|x| x == &s) {
                        next.push(s);
                    }
                }
                std::thread::spawn(move || {
                    match client.patch_config_json(serde_json::json!({ "excludes": next })) {
                        Ok(()) => shared.set_banner(true, "Saved exclusion list".into()),
                        Err(e) => shared.set_banner(false, format!("Exclude failed: {e:#}")),
                    }
                    shared.refresh(&client);
                });
            }
        })
        .detach();
    }

    pub fn open_custom_vault_picker(&mut self, current_deny: Vec<String>, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Select sensitive folder(s) to block from shielded apps".into()),
        });
        let client = self.client.clone();
        let shared = self.shared.clone();
        cx.spawn(async move |_, _| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let mut next = current_deny;
                for p in paths {
                    let s = p.to_string_lossy().into_owned();
                    if !next.iter().any(|x| x == &s) {
                        next.push(s);
                    }
                }
                std::thread::spawn(move || {
                    match client.patch_config_json(serde_json::json!({ "custom_vault_deny": next })) {
                        Ok(()) => shared.set_banner(true, "Added folder to Vault Shield protection list".into()),
                        Err(e) => shared.set_banner(false, format!("Vault update failed: {e:#}")),
                    }
                    shared.refresh(&client);
                });
            }
        })
        .detach();
    }

    fn handle_dropped_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let list: Vec<String> = paths.0.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        if list.is_empty() {
            return;
        }
        // Dropping on the Security Tools tab triggers pure-Rust CDR sanitization!
        if self.tab == Tab::Tools {
            let first = list[0].clone();
            let strict = self.cdr_strict;
            let client = self.client.clone();
            let shared = self.shared.clone();
            shared.set_banner(true, format!("Running CDR sanitization on {first}..."));
            std::thread::spawn(move || match client.sanitize_file(&first, strict) {
                Ok(res) => {
                    let out = res.output_path.clone();
                    shared.set_cdr(res);
                    shared.set_banner(true, format!("Sanitized clean copy written -> {out}"));
                }
                Err(e) => shared.set_banner(false, format!("CDR failed: {e:#}")),
            });
            cx.notify();
            return;
        }
        let msg = if list.len() == 1 {
            format!("Scanning dropped item: {}", list[0])
        } else {
            format!("Scanning {} dropped items", list.len())
        };
        self.spawn_bg_action(msg, move |c| {
            for p in &list {
                c.trigger_scan_path(p, false)?;
            }
            Ok(())
        });
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform)
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.shift
            && matches!(ev.keystroke.key.as_str(), "q" | "w")
        {
            window.remove_window();
            return;
        }
        if ev.keystroke.modifiers.control || ev.keystroke.modifiers.alt || ev.keystroke.modifiers.platform {
            return;
        }
        match ev.keystroke.key.as_str() {
            "1" => { self.tab = Tab::Overview; self.pending_delete = None; cx.notify(); }
            "2" => { self.tab = Tab::Immune; self.pending_delete = None; cx.notify(); }
            "3" => { self.tab = Tab::Quarantine; cx.notify(); }
            "4" => { self.tab = Tab::Activity; self.pending_delete = None; cx.notify(); }
            "5" => { self.tab = Tab::Protection; self.pending_delete = None; cx.notify(); }
            "6" => { self.tab = Tab::Tools; self.pending_delete = None; cx.notify(); }
            "r" => {
                let client = self.client.clone();
                let shared = self.shared.clone();
                std::thread::spawn(move || shared.refresh(&client));
            }
            "escape" => {
                if self.pending_delete.is_some() {
                    self.pending_delete = None;
                    cx.notify();
                } else if self.banner.is_some() {
                    self.dismiss_banner(cx);
                }
            }
            _ => {}
        }
    }

    fn nav_button(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &str,
        shortcut: &'static str,
        badge_count: Option<usize>,
        tab: Tab,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.tab == tab;
        let icon_color = if active { t.nav_active_icon } else { t.text_muted };
        let text_color = if active { t.text_primary } else { t.text_secondary };
        let bg_hover = t.bg_surface;
        let fg_hover = t.text_primary;

        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(6.))
            .cursor_pointer()
            .bg(rgb(if active { t.bg_raised } else { t.bg_rail }))
            .border_1()
            .border_color(rgb(if active { t.nav_active_border } else { t.bg_rail }))
            .text_color(rgb(text_color))
            .hover(move |s| s.bg(rgb(bg_hover)).text_color(rgb(fg_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = tab;
                this.pending_delete = None;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(icon(icon_path, 15., icon_color))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                            .child(label.to_string()),
                    ),
            );

        if let Some(n) = badge_count
            && n > 0
        {
            row = row.child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(9.))
                    .bg(rgb(t.accent_alert_btn))
                    .text_color(rgb(t.ink_on_alert))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(n.to_string()),
            );
        } else {
            row = row.child(
                div()
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(rgb(t.shortcut_bg))
                    .border_1()
                    .border_color(rgb(t.shortcut_border))
                    .text_xs()
                    .text_color(rgb(t.shortcut_fg))
                    .child(shortcut),
            );
        }
        row
    }

    fn render_sidebar(&self, snap: &AgentSnapshot, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (status_color, status_text) = if !snap.connected {
            (t.accent_warn, "Agent offline")
        } else if snap.status.quarantine_count > 0 {
            (t.accent_alert, "Attention needed")
        } else if snap.status.watch_paused {
            (t.accent_warn, "Watch paused")
        } else if snap.status.scanner_healthy {
            (t.accent_safe, "Protected")
        } else {
            (t.accent_warn, "Worker offline")
        };

        let env_badge = if snap.status.sandbox.starts_with("landlock") {
            "Landlock"
        } else if cfg!(target_os = "macos") && snap.connected {
            "Seatbelt"
        } else if snap.connected {
            "Isolated"
        } else {
            "Offline"
        };

        let side_scan_hover = t.side_scan_hover;
        let bg_raised = t.bg_raised;
        let border_strong = t.border_strong;

        div()
            .w(px(220.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(rgb(t.bg_rail))
            .border_r_1()
            .border_color(rgb(t.border_subtle))
            .px(px(12.))
            .py(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .px(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(9.))
                                            .child(
                                                div()
                                                    .w(px(28.))
                                                    .h(px(28.))
                                                    .rounded(px(7.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .bg(rgb(t.brand_tile_bg))
                                                    .border_1()
                                                    .border_color(rgb(t.brand_tile_border))
                                                    .child(icon(icons::BRAND_MARK, 18., t.brand_tile_fg)),
                                            )
                                            .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(rgb(t.text_primary)).child("scour")),
                                    )
                                    .child(div().text_xs().text_color(rgb(t.text_muted)).child(if snap.status.version.is_empty() { String::new() } else { format!("v{}", snap.status.version) })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.))
                                    .child(div().w(px(7.)).h(px(7.)).rounded(px(4.)).bg(rgb(status_color)))
                                    .child(div().text_xs().text_color(rgb(t.text_secondary)).child(status_text)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(self.nav_button("nav-overview", icons::SHIELD_CHECK, "Overview", "1", None, Tab::Overview, t, cx))
                            .child(self.nav_button(
                                "nav-immune",
                                icons::RADAR,
                                "Immune & EDR",
                                "2",
                                {
                                    let n = snap.status.edr_alerts + snap.status.timemachine_endangered + snap.immune.traps.tripped;
                                    (n > 0).then_some(n)
                                },
                                Tab::Immune,
                                t,
                                cx,
                            ))
                            .child(self.nav_button("nav-quarantine", icons::VAULT, "Quarantine", "3", Some(snap.quarantine.len()), Tab::Quarantine, t, cx))
                            .child(self.nav_button("nav-activity", icons::ACTIVITY, "Activity", "4", None, Tab::Activity, t, cx))
                            .child(self.nav_button("nav-protection", icons::SLIDERS, "Protection", "5", None, Tab::Protection, t, cx))
                            .child(self.nav_button(
                                "nav-tools",
                                icons::WRENCH,
                                "Security Tools",
                                "6",
                                (snap.persistence.added_count > 0).then_some(snap.persistence.added_count),
                                Tab::Tools,
                                t,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgb(t.border_subtle))
                    .child(
                        div()
                            .id("btn-pick-scan")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(t.side_scan_bg))
                            .border_1()
                            .border_color(rgb(t.side_scan_border))
                            .hover(move |s| s.bg(rgb(side_scan_hover)))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.side_scan_fg))
                            .on_click(cx.listener(|this, _, _, cx| this.open_scan_picker(cx)))
                            .child(icon(icons::SCAN, 14., t.side_scan_fg))
                            .child("Scan files..."),
                    )
                    .child(
                        div()
                            .id("btn-update-feeds")
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(rgb(t.bg_surface))
                            .border_1()
                            .border_color(rgb(t.btn_sec_border))
                            .hover(move |s| s.bg(rgb(bg_raised)).border_color(rgb(border_strong)))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t.text_primary))
                            .on_click(cx.listener(|this, _, _, _| {
                                this.spawn_bg_action("Started multi-feed signature & URL update".into(), |c| c.trigger_update());
                            }))
                            .child(icon(icons::REFRESH, 13., t.text_secondary))
                            .child(if snap.status.updating { "Updating feeds..." } else { "Update feeds" }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .pt(px(4.))
                            .px(px(2.))
                            .child(div().min_w_0().overflow_hidden().text_xs().text_color(rgb(t.text_muted)).child(self.client.short_label()))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(rgb(t.bg_surface))
                                    .border_1()
                                    .border_color(rgb(t.border_subtle))
                                    .text_xs()
                                    .text_color(rgb(if snap.status.sandbox.starts_with("landlock") || cfg!(target_os = "macos") { t.accent_safe } else { t.text_muted }))
                                    .child(env_badge),
                            ),
                    ),
            )
    }

    fn render_titlebar(&self, window: &Window, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let active = window.is_window_active();
        let bg = if active { t.bg_rail } else { t.bg_titlebar_inactive };
        let supported = window.window_controls();
        let layout = cx.button_layout().unwrap_or_else(default_button_layout);

        div()
            .id("csd-titlebar")
            .window_control_area(WindowControlArea::Drag)
            .w_full()
            .h(TITLEBAR_HEIGHT)
            .flex_shrink_0()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.))
            .bg(rgb(bg))
            .border_b_1()
            .border_color(rgb(t.border_subtle))
            .on_mouse_down_out(cx.listener(|this, _, _, _| { this.should_move = false; }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| { this.should_move = false; }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| { this.should_move = true; }))
            .on_mouse_move(cx.listener(|this, _, window, _| {
                if this.should_move {
                    this.should_move = false;
                    window.start_window_move();
                }
            }))
            .when(supported.maximize && window.is_resizable(), |el| {
                el.on_click(|ev, window, _| {
                    if ev.click_count() == 2 {
                        window.zoom_window();
                    }
                })
            })
            .when(supported.window_menu, |el| {
                el.on_mouse_down(MouseButton::Right, |ev, window, _| {
                    window.show_window_menu(ev.position);
                })
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if active { t.text_secondary } else { t.text_muted }))
                            .child(icon(icons::BRAND_MARK, 14., if active { t.text_primary } else { t.text_muted }))
                            .child("scour"),
                    ),
            )
            .child(render_window_controls("win-controls-left", layout.left, window, t))
            .child(render_window_controls("win-controls-right", layout.right, window, t))
    }
}

fn default_button_layout() -> WindowButtonLayout {
    WindowButtonLayout {
        left: [None; MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

fn resize_edge(pos: Point<Pixels>, shadow: Pixels, size: Size<Pixels>, tiling: Tiling) -> Option<ResizeEdge> {
    let left = !tiling.left && pos.x < shadow;
    let right = !tiling.right && pos.x > size.width - shadow;
    let top = !tiling.top && pos.y < shadow;
    let bottom = !tiling.bottom && pos.y > size.height - shadow;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

fn render_window_controls(
    id: &'static str,
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    window: &Window,
    t: &Theme,
) -> AnyElement {
    let supported = window.window_controls();
    let is_max = window.is_maximized();
    let bg_hover = t.bg_hover;
    let bg_close_hover = t.bg_close_hover;
    let mut items: Vec<AnyElement> = Vec::new();
    for (idx, btn_opt) in buttons.into_iter().enumerate() {
        let Some(btn) = btn_opt else { continue };
        match btn {
            WindowButton::Minimize if supported.minimize => {
                items.push(
                    div()
                        .id(SharedString::from(format!("{id}-min-{idx}")))
                        .w(px(26.)).h(px(24.)).rounded(px(5.)).flex().items_center().justify_center().cursor_pointer()
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.minimize_window())
                        .child(icon(icons::WIN_MINIMIZE, 12., t.text_secondary))
                        .into_any_element(),
                );
            }
            WindowButton::Maximize if supported.maximize => {
                items.push(
                    div()
                        .id(SharedString::from(format!("{id}-max-{idx}")))
                        .w(px(26.)).h(px(24.)).rounded(px(5.)).flex().items_center().justify_center().cursor_pointer()
                        .hover(move |s| s.bg(rgb(bg_hover)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.zoom_window())
                        .child(icon(if is_max { icons::WIN_RESTORE } else { icons::WIN_MAXIMIZE }, 12., t.text_secondary))
                        .into_any_element(),
                );
            }
            WindowButton::Close => {
                items.push(
                    div()
                        .id(SharedString::from(format!("{id}-cls-{idx}")))
                        .w(px(26.)).h(px(24.)).rounded(px(5.)).flex().items_center().justify_center().cursor_pointer()
                        .hover(move |s| s.bg(rgb(bg_close_hover)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.remove_window())
                        .child(icon(icons::CLOSE, 12., t.text_secondary))
                        .into_any_element(),
                );
            }
            _ => {}
        }
    }
    div().flex().items_center().gap(px(4.)).children(items).into_any_element()
}

impl Render for ScourApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::resolve(&self.prefs, window.appearance());
        let snap = Arc::clone(&self.snap);
        let banner = self.banner.clone();
        let heading = match self.tab {
            Tab::Overview => "Overview",
            Tab::Immune => "Autonomous Immune System & EDR",
            Tab::Quarantine => "Quarantine vault",
            Tab::Activity => "Activity",
            Tab::Protection => "Protection & settings",
            Tab::Tools => "Security tools (CDR · URL · Prompt Shield · Persistence)",
        };
        let bg_raised = t.bg_raised;
        let border_strong = t.border_strong;
        let text_primary = t.text_primary;

        let mut main_col = div()
            .id("main-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .overflow_x_hidden()
            .flex()
            .flex_col()
            .gap(px(18.))
            .px(px(26.))
            .py(px(22.))
            .bg(rgb(t.bg_canvas))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).text_color(rgb(t.text_primary)).child(heading))
                    .child(
                        div()
                            .id("btn-refresh")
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
                            .hover(move |s| s.bg(rgb(bg_raised)).border_color(rgb(border_strong)).text_color(rgb(text_primary)))
                            .text_xs()
                            .text_color(rgb(t.text_secondary))
                            .on_click(cx.listener(|this, _, _, _| {
                                let client = this.client.clone();
                                let shared = this.shared.clone();
                                std::thread::spawn(move || shared.refresh(&client));
                            }))
                            .child(icon(icons::REFRESH, 12., t.text_muted))
                            .child("Refresh"),
                    ),
            );

        if let Some((ok, msg)) = banner {
            main_col = main_col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(6.))
                    .bg(rgb(if ok { t.bg_safe_tint } else { t.bg_alert_tint }))
                    .border_1()
                    .border_color(rgb(if ok { t.border_safe } else { t.border_alert }))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon(if ok { icons::CHECK_CIRCLE } else { icons::SHIELD_ALERT }, 14., if ok { t.accent_safe } else { t.accent_alert }))
                            .child(div().min_w_0().text_xs().text_color(rgb(t.text_primary)).child(msg)),
                    )
                    .child(
                        div()
                            .id("btn-dismiss-banner")
                            .flex_shrink_0()
                            .p(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(bg_raised)))
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_banner(cx)))
                            .child(icon(icons::CLOSE, 12., t.text_muted)),
                    ),
            );
        }

        main_col = match self.tab {
            Tab::Overview => main_col.child(self.render_overview(&snap, t, cx)),
            Tab::Immune => main_col.child(self.render_immune(&snap, t, cx)),
            Tab::Quarantine => main_col.child(self.render_quarantine(&snap, t, cx)),
            Tab::Activity => main_col.child(self.render_activity(&snap, t, cx)),
            Tab::Protection => main_col.child(self.render_protection(&snap, t, cx)),
            Tab::Tools => main_col.child(self.render_tools(&snap, t, cx)),
        };

        let app_body = div()
            .id("scour-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .flex()
            .bg(rgb(t.bg_canvas))
            .text_color(rgb(t.text_primary))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_dropped_paths(paths, cx);
            }))
            .child(self.render_sidebar(&snap, t, cx))
            .child(main_col);

        let decorations = window.window_decorations();
        let is_resizable = window.is_resizable();

        match decorations {
            Decorations::Server => {
                window.set_client_inset(px(0.0));
                window.set_client_corner_radii(Corners::default());
                div().id("window-backdrop").size_full().flex().flex_col().child(app_body)
            }
            Decorations::Client { tiling } => {
                let corner_radii = Corners {
                    top_left: if !tiling.top && !tiling.left { CSD_ROUNDING } else { px(0.0) },
                    top_right: if !tiling.top && !tiling.right { CSD_ROUNDING } else { px(0.0) },
                    bottom_left: if !tiling.bottom && !tiling.left { CSD_ROUNDING } else { px(0.0) },
                    bottom_right: if !tiling.bottom && !tiling.right { CSD_ROUNDING } else { px(0.0) },
                };
                window.set_client_inset(CSD_SHADOW);
                window.set_client_corner_radii(corner_radii);
                let active = window.is_window_active();
                let show_titlebar = !window.is_fullscreen();
                let inner = div()
                    .cursor(CursorStyle::Arrow)
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .bg(rgb(t.bg_canvas))
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if this.resize_edge.take().is_some() {
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }))
                    .rounded_tl(corner_radii.top_left)
                    .rounded_tr(corner_radii.top_right)
                    .rounded_bl(corner_radii.bottom_left)
                    .rounded_br(corner_radii.bottom_right)
                    .border_color(rgb(if active { t.border_strong } else { t.border_subtle }))
                    .when(!tiling.top, |el| el.border_t(CSD_BORDER))
                    .when(!tiling.bottom, |el| el.border_b(CSD_BORDER))
                    .when(!tiling.left, |el| el.border_l(CSD_BORDER))
                    .when(!tiling.right, |el| el.border_r(CSD_BORDER))
                    .when(!tiling.is_tiled(), |el| {
                        el.shadow(vec![
                            BoxShadow::new(px(0.), px(2.), Hsla { h: 0., s: 0., l: 0., a: t.window_shadow_alpha })
                                .blur_radius(CSD_SHADOW / 2.),
                        ])
                    })
                    .when(show_titlebar, |el| el.child(self.render_titlebar(window, t, cx)))
                    .child(app_body);

                div()
                    .id("window-backdrop")
                    .size_full()
                    .bg(transparent_black())
                    .rounded_tl(corner_radii.top_left)
                    .rounded_tr(corner_radii.top_right)
                    .rounded_bl(corner_radii.bottom_left)
                    .rounded_br(corner_radii.bottom_right)
                    .when(!tiling.top, |el| el.pt(CSD_SHADOW))
                    .when(!tiling.bottom, |el| el.pb(CSD_SHADOW))
                    .when(!tiling.left, |el| el.pl(CSD_SHADOW))
                    .when(!tiling.right, |el| el.pr(CSD_SHADOW))
                    .when(is_resizable, |el| {
                        el.on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, window, cx| {
                            let next = resize_edge(ev.position, CSD_SHADOW, window.viewport_size(), tiling);
                            if next != this.resize_edge {
                                this.resize_edge = next;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(MouseButton::Left, move |ev, window, _| {
                            if let Some(edge) = resize_edge(ev.position, CSD_SHADOW, window.viewport_size(), tiling) {
                                window.start_window_resize(edge);
                            }
                        })
                    })
                    .child(inner)
                    .when(is_resizable, |el| {
                        el.child(
                            canvas(
                                |_bounds, window, _| {
                                    window.insert_hitbox(
                                        Bounds::new(point(px(0.0), px(0.0)), window.viewport_size()),
                                        HitboxBehavior::Normal,
                                    )
                                },
                                move |_bounds, hitbox, window, _| {
                                    let mouse = window.mouse_position();
                                    let Some(edge) = resize_edge(mouse, CSD_SHADOW, window.viewport_size(), tiling) else {
                                        return;
                                    };
                                    window.set_cursor_style(
                                        match edge {
                                            ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                                            ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                                            ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                                            ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
                                        },
                                        &hitbox,
                                    );
                                },
                            )
                            .size_full()
                            .absolute(),
                        )
                    })
            }
        }
    }
}

fn parse_initial_tab() -> Tab {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--tab" {
            if let Some(val) = args.next()
                && let Some(t) = Tab::from_name(&val)
            {
                return t;
            }
        } else if let Some(val) = arg.strip_prefix("--tab=")
            && let Some(t) = Tab::from_name(val)
        {
            return t;
        }
    }
    if let Ok(val) = std::env::var("SCOUR_DESKTOP_TAB")
        && let Some(t) = Tab::from_name(&val)
    {
        return t;
    }
    Tab::Overview
}

fn main() {
    let api_key = std::env::var("SCOUR_AGENT_API_KEY").ok();
    let initial_tab = parse_initial_tab();
    let (client, is_explicit_url) = AgentClient::resolve_default(api_key);
    let allow_autostart = !is_explicit_url && std::env::var("SCOUR_NO_AUTOSTART").is_err();

    gpui_platform::application()
        .with_assets(icons::EmbeddedAssets)
        .run(move |cx: &mut App| {
            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let (target_w, target_h) = if let Some(display) = cx.primary_display() {
                let db = display.bounds();
                let max_w: f32 = db.size.width.into();
                let max_h: f32 = db.size.height.into();
                ((max_w - 32.0).clamp(500.0, 1120.0), (max_h - 64.0).clamp(460.0, 740.0))
            } else {
                (1120.0, 740.0)
            };
            let win_bounds = Bounds::centered(None, size(px(target_w), px(target_h)), cx);
            let app_id = if api::is_flatpak() { "ch.digital4you.Scour" } else { "scour-desktop" };
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(win_bounds)),
                window_min_size: Some(size(px(660.0), px(460.0))),
                app_id: Some(app_id.to_string()),
                titlebar: Some(TitlebarOptions {
                    title: Some("scour".into()),
                    ..Default::default()
                }),
                ..WindowOptions::default()
            };
            let c = client.clone();
            cx.open_window(opts, |window, cx| {
                let view = cx.new(|cx| {
                    cx.observe_window_appearance(window, |_, window, cx| {
                        cx.notify();
                        window.refresh();
                    })
                    .detach();
                    cx.observe_window_activation(window, |this: &mut ScourApp, _, cx| {
                        this.should_move = false;
                        cx.notify();
                    })
                    .detach();
                    cx.observe_window_bounds(window, |_, _, cx| {
                        cx.notify();
                    })
                    .detach();
                    ScourApp::new(c, allow_autostart, initial_tab, cx)
                });
                let fh = view.read(cx).focus_handle.clone();
                window.focus(&fh, cx);
                view
            })
            .expect("opening scour-desktop window");
            cx.activate(true);
        });
}

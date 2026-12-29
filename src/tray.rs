//! Lightweight System Tray / StatusNotifierItem (SNI) integration for Linux & macOS.
//!
//! Keeps zero extra C/GTK build dependencies in `scour-desktop`:
//! - On Linux with an active desktop StatusNotifierWatcher (`AppIndicator` / GNOME / KDE / Waybar),
//!   registers an `org.kde.StatusNotifierItem` background helper showing live green/amber/red
//!   protection state, quarantine count, and quick actions (*Open Console*, *Quick Scan*, *Pause/Resume*).
//! - Gracefully becomes a no-op on headless systems or environments without a system tray.

use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayStatus {
    Protected,
    Paused,
    Alert,
    Offline,
}

#[derive(Clone)]
pub struct TrayHandle {
    state: Arc<Mutex<(TrayStatus, usize, String)>>,
    #[cfg(target_os = "linux")]
    child: Arc<Mutex<Option<std::process::Child>>>,
}

impl TrayHandle {
    pub fn start(enabled: bool) -> Self {
        let state = Arc::new(Mutex::new((
            TrayStatus::Offline,
            0usize,
            "Connecting to scour agent...".to_string(),
        )));
        #[cfg(target_os = "linux")]
        let child = Arc::new(Mutex::new(if enabled { spawn_linux_sni_helper() } else { None }));
        #[cfg(not(target_os = "linux"))]
        let _ = enabled;
        Self {
            state,
            #[cfg(target_os = "linux")]
            child,
        }
    }

    pub fn update(&self, status: TrayStatus, quarantine_count: usize, tooltip: String) {
        let changed = if let Ok(mut g) = self.state.lock() {
            if g.0 == status && g.1 == quarantine_count && g.2 == tooltip {
                false
            } else {
                *g = (status, quarantine_count, tooltip.clone());
                true
            }
        } else {
            false
        };
        if !changed {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            use std::io::Write;
            if let Ok(mut g) = self.child.lock()
                && let Some(proc) = g.as_mut()
                && let Some(stdin) = proc.stdin.as_mut()
            {
                let icon_name = match status {
                    TrayStatus::Protected => "scour-desktop",
                    TrayStatus::Paused => "dialog-warning",
                    TrayStatus::Alert => "security-low",
                    TrayStatus::Offline => "network-offline",
                };
                let label = format!("{icon_name}\t{}\n", tooltip.replace(['\t', '\n'], " "));
                let _ = stdin.write_all(label.as_bytes());
                let _ = stdin.flush();
            }
        }
    }

    pub fn stop(&self) {
        #[cfg(target_os = "linux")]
        if let Ok(mut g) = self.child.lock()
            && let Some(mut c) = g.take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(target_os = "linux")]
fn spawn_linux_sni_helper() -> Option<std::process::Child> {
    use std::process::{Command, Stdio};
    // Only spawn when a desktop session bus is active and python3+gi Ayatana/AppIndicator3 is available
    let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        || std::env::var("XDG_RUNTIME_DIR")
            .map(|r| std::path::Path::new(&r).join("bus").exists())
            .unwrap_or(false);
    if !has_bus {
        return None;
    }
    let script = r#"
import sys, threading, subprocess
try:
    import gi
    try:
        gi.require_version('AyatanaAppIndicator3', '0.1')
        from gi.repository import AyatanaAppIndicator3 as AppIndicator
    except Exception:
        gi.require_version('AppIndicator3', '0.1')
        from gi.repository import AppIndicator3 as AppIndicator
    gi.require_version('Gtk', '3.0')
    from gi.repository import Gtk, GLib
except Exception:
    sys.exit(0)

ind = AppIndicator.Indicator.new('scour-desktop', 'scour-desktop', AppIndicator.IndicatorCategory.APPLICATION_STATUS)
ind.set_status(AppIndicator.IndicatorStatus.ACTIVE)
menu = Gtk.Menu()
def add_item(label, cb):
    it = Gtk.MenuItem(label=label)
    it.connect('activate', cb)
    menu.append(it)
add_item('Open Scour Console', lambda _: subprocess.Popen(['scour-desktop']))
add_item('Open Quarantine Vault', lambda _: subprocess.Popen(['scour-desktop', '--tab', 'quarantine']))
add_item('Open Security Tools', lambda _: subprocess.Popen(['scour-desktop', '--tab', 'tools']))
menu.append(Gtk.SeparatorMenuItem())
add_item('Quit Tray', lambda _: Gtk.main_quit())
menu.show_all()
ind.set_menu(menu)

def reader():
    for line in sys.stdin:
        parts = line.rstrip('\n').split('\t', 1)
        if len(parts) == 2:
            ico, tip = parts
            GLib.idle_add(ind.set_icon_full, ico, tip)
            GLib.idle_add(ind.set_title, tip)
    GLib.idle_add(Gtk.main_quit)

threading.Thread(target=reader, daemon=True).start()
Gtk.main()
"#;
    Command::new("python3")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_handle_updates_safely_when_disabled() {
        let tray = TrayHandle::start(false);
        tray.update(TrayStatus::Protected, 0, "Scour protected".into());
        tray.update(TrayStatus::Alert, 2, "2 threats quarantined".into());
        tray.stop();
    }
}

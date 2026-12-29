//! Theme palettes and persisted desktop preferences for `scour-desktop`.
//!
//! Ships three WCAG AA-verified themes:
//! - **Elevated Slate** (`SLATE`, default dark): cool steel-slate workstation palette
//! - **Native Graphite** (`GRAPHITE`, optional dark): neutral charcoal matching GNOME/KDE dark
//! - **Daylight Light** (`LIGHT`, light mode): crisp light surface palette

use gpui::WindowAppearance;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DarkVariant {
    #[default]
    Slate,
    Graphite,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopPrefs {
    #[serde(default)]
    pub color_mode: ColorMode,
    #[serde(default)]
    pub dark_variant: DarkVariant,
    #[serde(default = "default_true")]
    pub notifications: bool,
    #[serde(default = "default_true")]
    pub tray_enabled: bool,
    #[serde(default)]
    pub remote_profiles: Vec<AgentProfile>,
    #[serde(default)]
    pub active_profile: Option<String>,
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::Dark,
            dark_variant: DarkVariant::Slate,
            notifications: true,
            tray_enabled: true,
            remote_profiles: Vec::new(),
            active_profile: None,
        }
    }
}

impl DesktopPrefs {
    pub fn config_path() -> PathBuf {
        #[cfg(unix)]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
                && !xdg.trim().is_empty()
            {
                return PathBuf::from(xdg).join("scour").join("desktop.json");
            }
            if let Ok(home) = std::env::var("HOME")
                && !home.trim().is_empty()
            {
                return PathBuf::from(home)
                    .join(".config")
                    .join("scour")
                    .join("desktop.json");
            }
            PathBuf::from("scour-desktop.json")
        }
        #[cfg(not(unix))]
        {
            if let Ok(appdata) = std::env::var("APPDATA")
                && !appdata.trim().is_empty()
            {
                return PathBuf::from(appdata).join("scour").join("desktop.json");
            }
            if let Ok(home) = std::env::var("USERPROFILE")
                && !home.trim().is_empty()
            {
                return PathBuf::from(home).join(".scour").join("desktop.json");
            }
            PathBuf::from("scour-desktop.json")
        }
    }

    pub fn load() -> Self {
        let mut prefs = Self::load_from(&Self::config_path());
        if let Ok(raw) = std::env::var("SCOUR_DESKTOP_THEME") {
            prefs.apply_env_override(&raw);
        }
        prefs
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = self.save_to(&Self::config_path());
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, body)
    }

    pub fn apply_env_override(&mut self, raw: &str) {
        match raw.trim().to_ascii_lowercase().as_str() {
            "slate" | "dark" => {
                self.color_mode = ColorMode::Dark;
                self.dark_variant = DarkVariant::Slate;
            }
            "graphite" => {
                self.color_mode = ColorMode::Dark;
                self.dark_variant = DarkVariant::Graphite;
            }
            "light" | "daylight" => {
                self.color_mode = ColorMode::Light;
            }
            "system" | "auto" => {
                self.color_mode = ColorMode::System;
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg_rail: u32,
    pub bg_titlebar_inactive: u32,
    pub bg_canvas: u32,
    pub bg_surface: u32,
    pub bg_raised: u32,
    pub bg_hover: u32,

    pub bg_safe_tint: u32,
    pub border_safe: u32,
    pub bg_alert_tint: u32,
    pub border_alert: u32,
    pub bg_warn_tint: u32,
    pub border_warn: u32,

    pub border_subtle: u32,
    pub border_strong: u32,
    pub btn_sec_border: u32,

    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,

    pub accent_safe: u32,
    pub accent_safe_hover: u32,
    pub accent_alert: u32,
    pub accent_alert_btn: u32,
    pub accent_alert_btn_hover: u32,
    pub accent_warn: u32,
    pub ink_on_safe: u32,
    pub ink_on_alert: u32,

    pub nav_active_border: u32,
    pub nav_active_icon: u32,
    pub shortcut_fg: u32,
    pub shortcut_bg: u32,
    pub shortcut_border: u32,

    pub side_scan_bg: u32,
    pub side_scan_hover: u32,
    pub side_scan_fg: u32,
    pub side_scan_border: u32,

    pub chip_bg: u32,
    pub toggle_off_bg: u32,
    pub toggle_off_thumb: u32,

    pub brand_tile_bg: u32,
    pub brand_tile_border: u32,
    pub brand_tile_fg: u32,

    pub bg_close_hover: u32,
    pub window_shadow_alpha: f32,
}

/// Option A — Elevated Slate (Default Dark)
pub const SLATE: Theme = Theme {
    bg_rail: 0x171E27,
    bg_titlebar_inactive: 0x131921,
    bg_canvas: 0x1D2530,
    bg_surface: 0x242E3C,
    bg_raised: 0x2D394A,
    bg_hover: 0x364458,

    bg_safe_tint: 0x1B363A,
    border_safe: 0x2D6D68,
    bg_alert_tint: 0x3A2125,
    border_alert: 0x7D3A37,
    bg_warn_tint: 0x392E1C,
    border_warn: 0x7D602B,

    border_subtle: 0x344256,
    border_strong: 0x4A5C75,
    btn_sec_border: 0x43546B,

    text_primary: 0xF1F5FA,
    text_secondary: 0xB8C7D9,
    text_muted: 0x8EA0B5,

    accent_safe: 0x38D2C3,
    accent_safe_hover: 0x49DFD0,
    accent_alert: 0xF47061,
    accent_alert_btn: 0xC93D32,
    accent_alert_btn_hover: 0xDB4B40,
    accent_warn: 0xEAB348,
    ink_on_safe: 0x071718,
    ink_on_alert: 0xFFFFFF,

    nav_active_border: 0x4A5C75,
    nav_active_icon: 0x38D2C3,
    shortcut_fg: 0x9FB0C4,
    shortcut_bg: 0x212A36,
    shortcut_border: 0x344256,

    side_scan_bg: 0x1B363A,
    side_scan_hover: 0x224449,
    side_scan_fg: 0x5CE6D8,
    side_scan_border: 0x2D6D68,

    chip_bg: 0x1B232E,
    toggle_off_bg: 0x1A222C,
    toggle_off_thumb: 0xC3D2E3,

    brand_tile_bg: 0x202A37,
    brand_tile_border: 0x4A5C75,
    brand_tile_fg: 0xF1F5FA,

    bg_close_hover: 0xC93B37,
    window_shadow_alpha: 0.45,
};

/// Option B — Native Graphite (Alternative Dark, GNOME/KDE neutral charcoal)
pub const GRAPHITE: Theme = Theme {
    bg_rail: 0x202328,
    bg_titlebar_inactive: 0x1B1E23,
    bg_canvas: 0x262A30,
    bg_surface: 0x2E333B,
    bg_raised: 0x383E48,
    bg_hover: 0x424955,

    bg_safe_tint: 0x223B3D,
    border_safe: 0x357A74,
    bg_alert_tint: 0x422629,
    border_alert: 0x8C4340,
    bg_warn_tint: 0x423522,
    border_warn: 0x8C6D32,

    border_subtle: 0x414854,
    border_strong: 0x586272,
    btn_sec_border: 0x4F5866,

    text_primary: 0xF3F5F8,
    text_secondary: 0xC2CAD4,
    text_muted: 0x9AA5B4,

    accent_safe: 0x42DACB,
    accent_safe_hover: 0x55E6D7,
    accent_alert: 0xF77A6C,
    accent_alert_btn: 0xC93D32,
    accent_alert_btn_hover: 0xDB4B40,
    accent_warn: 0xF0BC54,
    ink_on_safe: 0x091A1B,
    ink_on_alert: 0xFFFFFF,

    nav_active_border: 0x586272,
    nav_active_icon: 0x42DACB,
    shortcut_fg: 0xA6B1BF,
    shortcut_bg: 0x2A2E36,
    shortcut_border: 0x414854,

    side_scan_bg: 0x223B3D,
    side_scan_hover: 0x29494C,
    side_scan_fg: 0x67ECE0,
    side_scan_border: 0x357A74,

    chip_bg: 0x23272E,
    toggle_off_bg: 0x23272D,
    toggle_off_thumb: 0xCCD3DC,

    brand_tile_bg: 0x282D35,
    brand_tile_border: 0x586272,
    brand_tile_fg: 0xF3F5F8,

    bg_close_hover: 0xC93B37,
    window_shadow_alpha: 0.45,
};

/// Option C — Daylight Light
pub const LIGHT: Theme = Theme {
    bg_rail: 0xE9EEF4,
    bg_titlebar_inactive: 0xE0E6EE,
    bg_canvas: 0xF3F6FA,
    bg_surface: 0xFFFFFF,
    bg_raised: 0xEDF2F7,
    bg_hover: 0xE1E8F0,

    bg_safe_tint: 0xE5F6F4,
    border_safe: 0x79C9C1,
    bg_alert_tint: 0xFCECEB,
    border_alert: 0xE59B94,
    bg_warn_tint: 0xFDF5E3,
    border_warn: 0xDEC07A,

    border_subtle: 0xD2DCE6,
    border_strong: 0xAEBCCE,
    btn_sec_border: 0xBAC7D6,

    text_primary: 0x131D29,
    text_secondary: 0x405166,
    text_muted: 0x56687C,

    accent_safe: 0x0B7D73,
    accent_safe_hover: 0x096B62,
    accent_alert: 0xBC3123,
    accent_alert_btn: 0xBC3123,
    accent_alert_btn_hover: 0xA5271A,
    accent_warn: 0x915C04,
    ink_on_safe: 0xFFFFFF,
    ink_on_alert: 0xFFFFFF,

    nav_active_border: 0xBCC9D8,
    nav_active_icon: 0x0B7D73,
    shortcut_fg: 0x516377,
    shortcut_bg: 0xDDE5EE,
    shortcut_border: 0xC4D0DD,

    side_scan_bg: 0xE5F6F4,
    side_scan_hover: 0xD3EFEA,
    side_scan_fg: 0x0A6C63,
    side_scan_border: 0x79C9C1,

    chip_bg: 0xF0F4F8,
    toggle_off_bg: 0xDCE3EC,
    toggle_off_thumb: 0xFFFFFF,

    brand_tile_bg: 0x1D2530,
    brand_tile_border: 0x344256,
    brand_tile_fg: 0xF1F5FA,

    bg_close_hover: 0xD93F3C,
    window_shadow_alpha: 0.22,
};

impl Theme {
    pub fn resolve(prefs: &DesktopPrefs, appearance: WindowAppearance) -> &'static Theme {
        let dark = match prefs.dark_variant {
            DarkVariant::Slate => &SLATE,
            DarkVariant::Graphite => &GRAPHITE,
        };
        match prefs.color_mode {
            ColorMode::Dark => dark,
            ColorMode::Light => &LIGHT,
            ColorMode::System => match appearance {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => dark,
                WindowAppearance::Light | WindowAppearance::VibrantLight => &LIGHT,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel_lum(hex: u32) -> f64 {
        let ch = |shift: u32| -> f64 {
            let v = ((hex >> shift) & 0xFF) as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (l1, l2) = (rel_lum(a), rel_lum(b));
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn test_theme_resolution() {
        let mut prefs = DesktopPrefs::default();
        assert_eq!(Theme::resolve(&prefs, WindowAppearance::Light).bg_canvas, SLATE.bg_canvas);

        prefs.dark_variant = DarkVariant::Graphite;
        assert_eq!(Theme::resolve(&prefs, WindowAppearance::Light).bg_canvas, GRAPHITE.bg_canvas);

        prefs.color_mode = ColorMode::Light;
        assert_eq!(Theme::resolve(&prefs, WindowAppearance::Dark).bg_canvas, LIGHT.bg_canvas);

        prefs.color_mode = ColorMode::System;
        assert_eq!(Theme::resolve(&prefs, WindowAppearance::Dark).bg_canvas, GRAPHITE.bg_canvas);
        assert_eq!(Theme::resolve(&prefs, WindowAppearance::Light).bg_canvas, LIGHT.bg_canvas);

        prefs.apply_env_override("slate");
        assert_eq!(prefs.color_mode, ColorMode::Dark);
        assert_eq!(prefs.dark_variant, DarkVariant::Slate);
    }

    #[test]
    fn test_prefs_persistence_roundtrip() {
        let dir = std::env::temp_dir().join(format!("scour_prefs_test_{}", std::process::id()));
        let path = dir.join("desktop.json");
        let _ = std::fs::remove_dir_all(&dir);

        let saved = DesktopPrefs {
            color_mode: ColorMode::System,
            dark_variant: DarkVariant::Graphite,
            notifications: false,
            tray_enabled: false,
            remote_profiles: vec![AgentProfile {
                name: "Homelab".into(),
                url: "http://10.0.0.10:8081".into(),
                api_key: Some("secret".into()),
            }],
            active_profile: Some("Homelab".into()),
        };
        saved.save_to(&path).expect("save prefs");
        let loaded = DesktopPrefs::load_from(&path);
        assert_eq!(loaded, saved);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_wcag_aa_contrast_all_themes() {
        for (name, t) in [("slate", SLATE), ("graphite", GRAPHITE), ("light", LIGHT)] {
            assert!(contrast(t.text_primary, t.bg_surface) >= 7.0, "{name}: primary text");
            assert!(contrast(t.text_secondary, t.bg_surface) >= 4.5, "{name}: secondary text");
            assert!(contrast(t.text_muted, t.bg_surface) >= 4.5, "{name}: muted text");
            assert!(contrast(t.shortcut_fg, t.shortcut_bg) >= 4.5, "{name}: shortcut keycaps");
            assert!(contrast(t.ink_on_safe, t.accent_safe) >= 4.5, "{name}: safe CTA");
            assert!(contrast(t.ink_on_alert, t.accent_alert_btn) >= 4.5, "{name}: alert CTA");
            assert!(contrast(t.side_scan_fg, t.side_scan_bg) >= 4.5, "{name}: sidebar scan CTA");
            assert!(contrast(t.accent_safe, t.bg_surface) >= 4.5, "{name}: safe accent on surface");
            assert!(contrast(t.accent_alert, t.bg_alert_tint) >= 4.5, "{name}: alert on tint");
            assert!(contrast(t.accent_warn, t.bg_warn_tint) >= 4.5, "{name}: warn on tint");
        }
    }
}

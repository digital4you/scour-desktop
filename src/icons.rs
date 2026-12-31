//! Embedded monochrome SVG icons served via GPUI's `AssetSource` so the renderer caches
//! rasterized glyphs by static path key with zero per-frame hashing or buffer cloning.

use anyhow::Result;
use gpui::{AssetSource, SharedString, Svg, Styled, px, rgb, svg};
use std::borrow::Cow;

pub const BRAND_MARK: &str = "icons/brand-mark.svg";
pub const SHIELD_CHECK: &str = "icons/shield-check.svg";
pub const SHIELD_ALERT: &str = "icons/shield-alert.svg";
pub const VAULT: &str = "icons/vault.svg";
pub const ACTIVITY: &str = "icons/activity.svg";
pub const SLIDERS: &str = "icons/sliders.svg";
pub const FOLDER: &str = "icons/folder.svg";
pub const FOLDER_PLUS: &str = "icons/folder-plus.svg";
pub const SCAN: &str = "icons/scan.svg";
pub const REFRESH: &str = "icons/refresh.svg";
pub const ROTATE_CCW: &str = "icons/rotate-ccw.svg";
pub const TRASH: &str = "icons/trash.svg";
pub const CHECK_CIRCLE: &str = "icons/check-circle.svg";
pub const CLOSE: &str = "icons/close.svg";
pub const WIN_MINIMIZE: &str = "icons/win-minimize.svg";
pub const WIN_MAXIMIZE: &str = "icons/win-maximize.svg";
pub const WIN_RESTORE: &str = "icons/win-restore.svg";
pub const PLAY: &str = "icons/play.svg";
pub const RADAR: &str = "icons/radar.svg";
pub const CPU: &str = "icons/cpu.svg";
pub const SPARKLES: &str = "icons/sparkles.svg";
pub const WRENCH: &str = "icons/wrench.svg";
pub const LINK: &str = "icons/link.svg";
pub const PAUSE: &str = "icons/pause.svg";
pub const GLOBE: &str = "icons/globe.svg";
pub const FILE_CHECK: &str = "icons/file-check.svg";
pub const COPY: &str = "icons/copy.svg";
pub const LOCK: &str = "icons/lock.svg";

const ASSETS: &[(&str, &[u8])] = &[
    (
        BRAND_MARK,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="#ffffff" fill-rule="evenodd" d="M11.96,1.22 C12.28,1.45 13.23,2.23 13.9,2.63 C14.57,3.03 15.24,3.35 15.99,3.63 C16.74,3.91 17.6,4.13 18.4,4.3 C19.2,4.47 20.41,4.57 20.81,4.62 C20.83,4.95 20.91,5.89 20.91,6.58 C20.91,7.48 20.88,9.09 20.81,10.04 C20.76,10.83 20.66,11.57 20.52,12.29 C20.39,13 20.09,14 20,14.34 C19.89,14.16 19.59,13.6 19.31,13.27 C19.02,12.94 18.71,12.6 18.3,12.37 C17.07,11.66 12.98,9.56 11.91,8.99 L18.18,11.29 C18.23,10.95 18.41,9.99 18.46,9.29 C18.51,8.54 18.48,7.21 18.49,6.79 C18.19,6.72 17.24,6.53 16.67,6.37 C16.1,6.22 15.58,6.05 15.08,5.85 C14.57,5.66 14.13,5.47 13.64,5.21 C13.12,4.94 12.24,4.37 11.96,4.21 C11.77,4.33 11.21,4.71 10.8,4.94 C10.4,5.16 9.98,5.38 9.53,5.57 C9.09,5.77 8.54,5.97 8.12,6.11 C7.75,6.23 7.22,6.36 7.04,6.41 C7.03,6.48 6.98,6.69 6.98,6.83 C6.98,6.98 7,7.13 7.05,7.28 C7.1,7.43 7.2,7.63 7.3,7.78 C7.41,7.93 7.51,8.08 7.68,8.17 C9.36,9.08 15.59,12.27 17.37,13.26 C17.76,13.47 18.13,13.84 18.35,14.06 C18.5,14.21 18.6,14.37 18.7,14.55 C18.81,14.74 18.93,14.95 18.99,15.19 C19.05,15.47 19.11,15.93 19.09,16.24 C19.07,16.52 18.99,16.77 18.87,17.03 C18.72,17.34 18.46,17.74 18.22,18.07 C17.98,18.4 17.74,18.69 17.45,19 C17.14,19.33 16.75,19.72 16.36,20.06 C15.96,20.41 15.54,20.74 15.06,21.06 C14.56,21.4 13.86,21.81 13.35,22.1 C12.88,22.35 12.19,22.63 11.96,22.74 C11.62,22.57 10.58,22.12 9.92,21.73 C9.25,21.34 8.54,20.85 7.98,20.41 C7.44,19.98 6.97,19.53 6.54,19.05 C6.1,18.58 5.7,18.07 5.36,17.56 C5.02,17.06 4.74,16.58 4.49,16.02 C4.23,15.45 4.01,14.82 3.82,14.15 C3.62,13.43 3.41,12.42 3.3,11.7 C3.2,11.06 3.17,10.17 3.15,9.87 C3.26,9.98 3.57,10.35 3.83,10.58 C4.12,10.83 4.48,11.15 4.89,11.38 C6.25,12.14 10.78,14.49 11.96,15.11 L6.03,12.95 C6.07,13.11 6.17,13.6 6.27,13.94 C6.38,14.27 6.5,14.62 6.65,14.95 C6.81,15.29 6.98,15.63 7.2,15.98 C7.43,16.35 7.79,16.85 8.07,17.18 C8.31,17.48 8.55,17.72 8.84,17.98 C9.15,18.26 9.53,18.59 9.93,18.88 C10.35,19.18 11.01,19.59 11.35,19.79 C11.57,19.91 11.89,20.03 12,20.08 C12.27,19.92 13.17,19.44 13.62,19.15 C14.02,18.89 14.41,18.57 14.71,18.33 C14.96,18.12 15.21,17.88 15.38,17.69 C15.53,17.52 15.66,17.33 15.74,17.16 C15.82,17 15.88,16.84 15.87,16.66 C15.85,16.44 15.74,16.04 15.64,15.84 C15.56,15.67 15.43,15.55 15.28,15.43 C15.12,15.3 14.9,15.17 14.68,15.05 C13.11,14.23 7.51,11.36 5.85,10.47 C5.42,10.24 5.05,10 4.71,9.7 C4.37,9.4 4.04,9.03 3.81,8.69 C3.57,8.36 3.41,8.01 3.28,7.65 C3.16,7.28 3.06,6.91 3.04,6.49 C3.02,5.98 3.13,4.91 3.15,4.59 C3.55,4.54 4.76,4.46 5.55,4.3 C6.35,4.14 7.15,3.93 7.9,3.65 C8.65,3.36 9.4,3.01 10.08,2.6 C10.76,2.2 11.64,1.45 11.96,1.22 Z"/></svg>"##,
    ),
    (
        SHIELD_CHECK,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/></svg>"##,
    ),
    (
        SHIELD_ALERT,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4"/><path d="M12 16h.01"/></svg>"##,
    ),
    (
        VAULT,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="10" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"##,
    ),
    (
        ACTIVITY,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 12 18 12 15 20 9 4 6 12 2 12"/></svg>"##,
    ),
    (
        SLIDERS,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="2" y1="14" x2="6" y2="14"/><line x1="10" y1="8" x2="14" y2="8"/><line x1="18" y1="16" x2="22" y2="16"/></svg>"##,
    ),
    (
        FOLDER,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>"##,
    ),
    (
        FOLDER_PLUS,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/><line x1="12" y1="11" x2="12" y2="17"/><line x1="9" y1="14" x2="15" y2="14"/></svg>"##,
    ),
    (
        SCAN,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7V5a2 2 0 0 1 2-2h2"/><path d="M17 3h2a2 2 0 0 1 2 2v2"/><path d="M21 17v2a2 2 0 0 1-2 2h-2"/><path d="M7 21H5a2 2 0 0 1-2-2v-2"/><line x1="7" y1="12" x2="17" y2="12"/></svg>"##,
    ),
    (
        REFRESH,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>"##,
    ),
    (
        ROTATE_CCW,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/></svg>"##,
    ),
    (
        TRASH,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>"##,
    ),
    (
        CHECK_CIRCLE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="m9 12 2 2 4-4"/></svg>"##,
    ),
    (
        CLOSE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>"##,
    ),
    (
        WIN_MINIMIZE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round"><line x1="6" y1="12" x2="18" y2="12"/></svg>"##,
    ),
    (
        WIN_MAXIMIZE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="6" width="12" height="12" rx="1.5"/></svg>"##,
    ),
    (
        WIN_RESTORE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="8" width="10" height="10" rx="1.5"/><path d="M9 8V6.5A1.5 1.5 0 0 1 10.5 5H17.5A1.5 1.5 0 0 1 19 6.5V13.5A1.5 1.5 0 0 1 17.5 15H15"/></svg>"##,
    ),
    (
        PLAY,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 4 20 12 6 20 6 4"/></svg>"##,
    ),
    (
        RADAR,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M19.07 4.93A10 10 0 0 0 6.99 3.34"/><path d="M4 6h.01"/><path d="M2.29 9.62A10 10 0 1 0 21.31 8.35"/><path d="M16.24 7.76A6 6 0 1 0 8.23 16.67"/><path d="M12 18h.01"/><path d="M17.99 11.66A6 6 0 0 1 15.77 16.67"/><circle cx="12" cy="12" r="2"/><path d="m13.41 10.59 5.66-5.66"/></svg>"##,
    ),
    (
        CPU,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/></svg>"##,
    ),
    (
        SPARKLES,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/></svg>"##,
    ),
    (
        WRENCH,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>"##,
    ),
    (
        LINK,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>"##,
    ),
    (
        PAUSE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="4" width="4" height="16"/><rect x="14" y="4" width="4" height="16"/></svg>"##,
    ),
    (
        GLOBE,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>"##,
    ),
    (
        FILE_CHECK,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><path d="m9 15 2 2 4-4"/></svg>"##,
    ),
    (
        COPY,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"##,
    ),
    (
        LOCK,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="18" height="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"##,
    ),
];

pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ASSETS
            .iter()
            .find_map(|(k, v)| (*k == path).then_some(Cow::Borrowed(*v))))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ASSETS
            .iter()
            .filter(|&(k, _)| k.starts_with(path))
            .map(|(k, _)| SharedString::from(*k))
            .collect())
    }
}

pub fn icon(path: &'static str, size_px: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .flex_shrink_0()
        .size(px(size_px))
        .text_color(rgb(color))
}

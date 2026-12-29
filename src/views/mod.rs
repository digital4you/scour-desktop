pub mod activity;
pub mod immune;
pub mod overview;
pub mod protection;
pub mod quarantine;
pub mod tools;

use crate::theme::Theme;
use gpui::{FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, px, rgb};

/// Pill toggle switch (`36x20px` track + `12x12px` sliding thumb).
pub fn toggle_switch(
    id: impl Into<SharedString>,
    on: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let track_bg = if on { t.accent_safe } else { t.toggle_off_bg };
    let track_border = if on { t.accent_safe } else { t.border_strong };
    let thumb_bg = if on {
        t.ink_on_safe
    } else {
        t.toggle_off_thumb
    };
    let track = div()
        .id(id.into())
        .flex_shrink_0()
        .w(px(36.))
        .h(px(20.))
        .px(px(3.))
        .rounded(px(10.))
        .cursor_pointer()
        .flex()
        .items_center()
        .bg(rgb(track_bg))
        .border_1()
        .border_color(rgb(track_border));

    let track = if on {
        track.justify_end()
    } else {
        track.justify_start()
    };

    track.child(
        div()
            .w(px(12.))
            .h(px(12.))
            .rounded(px(6.))
            .bg(rgb(thumb_bg)),
    )
}

pub fn telemetry_cell(label: &str, value: String, accent: u32, t: &Theme) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(110.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(14.))
        .py(px(12.))
        .bg(rgb(t.bg_surface))
        .child(
            div()
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(accent))
                .child(value),
        )
}

pub fn badge(label: String, fg: u32, bg: u32, border: u32) -> impl IntoElement {
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_xs()
        .text_color(rgb(fg))
        .child(label)
}

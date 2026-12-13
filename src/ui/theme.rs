//! Console colors and the backlit button shared by the top bar and strips.

use gpui::{
    BoxShadow, Div, Hsla, SharedString, Stateful, div, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px,
};

use crate::config::{self, Colors};
use crate::domain::view::Tab;

fn colors() -> Colors {
    config::active().colors
}

/// The UI font, or `None` for the system default.
pub fn ui_font() -> Option<SharedString> {
    let family = &config::active().font.family;
    (!family.is_empty()).then(|| family.clone().into())
}

/// Numeric readouts and scale labels.
pub fn mono_font() -> SharedString {
    config::active().font.mono.clone().into()
}

pub fn background() -> Hsla {
    colors().background
}

pub fn bar() -> Hsla {
    colors().bar
}

pub fn panel() -> Hsla {
    colors().panel
}

pub fn panel_edge() -> Hsla {
    colors().panel_edge
}

pub fn recess() -> Hsla {
    colors().recess
}

pub fn popover() -> Hsla {
    colors().popover
}

pub fn button() -> Hsla {
    colors().button
}

pub fn hover() -> Hsla {
    colors().hover
}

pub fn shadow() -> Hsla {
    colors().shadow
}

/// Dark labels on lit keys and scribble strips.
pub fn ink() -> Hsla {
    darken(recess(), 0.07)
}

pub fn text() -> Hsla {
    colors().text
}

pub fn text_dim() -> Hsla {
    colors().text_dim
}

pub fn text_faint() -> Hsla {
    colors().text_faint
}

pub fn mute() -> Hsla {
    colors().mute
}

pub fn default() -> Hsla {
    colors().default
}

pub fn lcd() -> Hsla {
    colors().lcd
}

pub fn meter_low() -> Hsla {
    colors().meter_low
}

pub fn meter_mid() -> Hsla {
    colors().meter_mid
}

pub fn meter_high() -> Hsla {
    colors().meter_high
}

pub fn fader_cap() -> Hsla {
    colors().fader_cap
}

pub fn knob() -> Hsla {
    colors().knob
}

/// Scribble-strip backlight per tab, so the layer is recognizable at a glance.
pub fn accent(tab: Tab) -> Hsla {
    let colors = colors();
    match tab {
        Tab::Outputs => colors.outputs,
        Tab::Playback => colors.playback,
        Tab::Inputs => colors.inputs,
        Tab::Recording => colors.recording,
        Tab::Configuration => colors.configuration,
    }
}

/// Moves lightness `amount` of the way to white.
pub fn lighten(color: Hsla, amount: f32) -> Hsla {
    hsla(
        color.h,
        color.s,
        (color.l + (1.0 - color.l) * amount).min(1.0),
        color.a,
    )
}

pub fn darken(color: Hsla, amount: f32) -> Hsla {
    hsla(
        color.h,
        color.s,
        (color.l * (1.0 - amount)).max(0.0),
        color.a,
    )
}

fn glow(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.opacity(0.45),
        offset: point(px(0.), px(0.)),
        blur_radius: px(6.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// A rubber console key that lights up in `lit` when `on`.
pub fn backlit_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    lit: Hsla,
    on: bool,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(3.))
        .border_1()
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::BOLD)
        .cursor_pointer()
        .child(div().min_w_0().truncate().child(label.into()));
    if on {
        base.bg(linear_gradient(
            180.,
            linear_color_stop(lit, 0.),
            linear_color_stop(darken(lit, 0.25), 1.),
        ))
        .border_color(darken(lit, 0.45))
        .text_color(ink())
        .shadow(glow(lit))
    } else {
        let key = button();
        base.bg(linear_gradient(
            180.,
            linear_color_stop(lighten(key, 0.05), 0.),
            linear_color_stop(darken(key, 0.11), 1.),
        ))
        .border_color(darken(key, 0.6))
        .text_color(darken(lit, 0.15).opacity(0.75))
        .hover(move |s| s.bg(lighten(key, 0.08)))
    }
}

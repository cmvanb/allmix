//! Console colors and the backlit button shared by the top bar and strips.

use gpui::{
    BoxShadow, Div, Hsla, SharedString, Stateful, div, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px, rgb,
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

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn background() -> Hsla {
    colors().background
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
        .text_color(color(0x101114))
        .shadow(glow(lit))
    } else {
        base.bg(linear_gradient(
            180.,
            linear_color_stop(color(0x34373c), 0.),
            linear_color_stop(color(0x26282c), 1.),
        ))
        .border_color(color(0x111214))
        .text_color(darken(lit, 0.15).opacity(0.75))
        .hover(|s| s.bg(color(0x3a3d42)))
    }
}

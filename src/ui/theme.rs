//! Console colors and the backlit button shared by the top bar and strips.

use gpui::{
    BoxShadow, Div, Hsla, SharedString, Stateful, div, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px, rgb,
};

use crate::domain::view::Tab;

pub const MONO_FONT: &str = "DejaVu Sans Mono";

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn chassis() -> Hsla {
    color(0x16171a)
}

pub fn panel() -> Hsla {
    color(0x222428)
}

pub fn panel_edge() -> Hsla {
    color(0x34373d)
}

pub fn recess() -> Hsla {
    color(0x0c0d0f)
}

pub fn text() -> Hsla {
    color(0xd4d6da)
}

pub fn text_dim() -> Hsla {
    color(0x868a92)
}

pub fn text_faint() -> Hsla {
    color(0x5a5e66)
}

pub fn mute_red() -> Hsla {
    color(0xf0453a)
}

pub fn default_green() -> Hsla {
    color(0x43d16a)
}

pub fn lcd_text() -> Hsla {
    color(0x7fe0ff)
}

pub fn meter_safe() -> Hsla {
    color(0x3ddc5a)
}

pub fn meter_hot() -> Hsla {
    color(0xf2c230)
}

pub fn meter_clip() -> Hsla {
    color(0xff3b30)
}

/// Scribble-strip backlight per tab, so the layer is recognizable at a glance.
pub fn accent(tab: Tab) -> Hsla {
    match tab {
        Tab::Outputs => color(0x3d8bff),
        Tab::Playback => color(0x35c46b),
        Tab::Inputs => color(0xf0a12c),
        Tab::Recording => color(0xa774ff),
        Tab::Configuration => color(0x4cc9de),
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

//! Console colors and the backlit button shared by the top bar and strips.

use gpui::{
    BoxShadow, Div, Hsla, SharedString, Stateful, div, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px,
};

use crate::config::{self, Colors};
use crate::domain::view::{Section, Tab};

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

/// Scribble-strip backlight per section, so a strip's kind is recognizable at a glance.
pub fn accent(section: Section) -> Hsla {
    let colors = colors();
    match section {
        Section::Outputs => colors.outputs,
        Section::Playback => colors.playback,
        Section::Inputs => colors.inputs,
        Section::Recording => colors.recording,
    }
}

pub fn tab_accent(tab: Tab) -> Hsla {
    match tab {
        Tab::Mixer => colors().outputs,
        Tab::Configuration => colors().configuration,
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

/// Whichever of `a` and `b` reads better on `background`.
pub fn legible_on(background: Hsla, a: Hsla, b: Hsla) -> Hsla {
    if contrast(background, a) >= contrast(background, b) {
        a
    } else {
        b
    }
}

/// WCAG contrast ratio between two colors.
fn contrast(x: Hsla, y: Hsla) -> f32 {
    let (lx, ly) = (luminance(x), luminance(y));
    (lx.max(ly) + 0.05) / (lx.min(ly) + 0.05)
}

fn luminance(color: Hsla) -> f32 {
    let rgb = color.to_rgb();
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb.r) + 0.7152 * linear(rgb.g) + 0.0722 * linear(rgb.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: u32 = 0x1b2030;
    const LIGHT: u32 = 0xf3e8d6;

    fn hex(value: u32) -> Hsla {
        gpui::rgb(value).into()
    }

    #[test]
    fn light_text_wins_on_a_dark_strip() {
        let picked = legible_on(hex(0x173779), hex(DARK), hex(LIGHT));
        assert_eq!(picked, hex(LIGHT));
    }

    #[test]
    fn dark_text_wins_on_a_light_strip() {
        let picked = legible_on(hex(0x99ccff), hex(LIGHT), hex(DARK));
        assert_eq!(picked, hex(DARK));
    }
}

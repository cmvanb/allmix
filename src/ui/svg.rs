//! The SVG form of a display list, for drawing a lifted strip with resvg.

use std::fmt::Write;

use gpui::Hsla;

use super::layout::Rect;
use super::paint::{Align, Family, Fill, Lettering, Radii, Shape, Text, polar, snap_rect};

/// Ascent and descent of a font, in ems, as GPUI's text system reports them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
}

impl Metrics {
    /// Where GPUI puts the baseline in a line of `line_height` at `size`.
    pub fn baseline(&self, size: f32, line_height: f32) -> f32 {
        let (ascent, descent) = (self.ascent * size, self.descent * size);
        (line_height - ascent - descent) / 2. + ascent
    }
}

/// A font as an SVG names it: the family GPUI resolved, then GPUI's own fallbacks.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgFont {
    family: String,
    weight: u16,
    metrics: Metrics,
}

/// The families GPUI tries, in order, when a font is missing.
pub const FALLBACKS: [&str; 10] = [
    "Lilex",
    "IBM Plex Sans",
    "Helvetica",
    "Segoe UI",
    "Ubuntu",
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
    "Arial",
];

impl SvgFont {
    pub fn new(family: &str, weight: u16, metrics: Metrics) -> SvgFont {
        let family = std::iter::once(family)
            .chain(FALLBACKS)
            .map(|family| format!("'{}'", family.replace(['\'', '"', '<', '&'], "")))
            .collect::<Vec<_>>()
            .join(", ");
        SvgFont {
            family,
            weight,
            metrics,
        }
    }
}

/// The fonts an SVG sets each lettering in.
#[derive(Debug, Clone, PartialEq)]
pub struct Typeface {
    pub ui: SvgFont,
    pub ui_bold: SvgFont,
    pub mono: SvgFont,
    pub mono_bold: SvgFont,
}

impl Typeface {
    fn font(&self, lettering: Lettering) -> &SvgFont {
        match (lettering.family, lettering.bold) {
            (Family::Ui, false) => &self.ui,
            (Family::Ui, true) => &self.ui_bold,
            (Family::Mono, false) => &self.mono,
            (Family::Mono, true) => &self.mono_bold,
        }
    }
}

/// Writes display lists as SVG elements.
pub struct Svg<'a> {
    typeface: &'a Typeface,
    scale_factor: f32,
    defs: String,
    body: String,
    ids: usize,
}

pub fn byte(c: f32) -> u8 {
    (c.clamp(0., 1.) * 255.).round() as u8
}

fn hex(color: Hsla) -> (String, f32) {
    let rgb = color.to_rgb();
    (
        format!("#{:02x}{:02x}{:02x}", byte(rgb.r), byte(rgb.g), byte(rgb.b)),
        rgb.a.clamp(0., 1.),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The share of a blurred edge's opacity left `distance` past the edge (`1 - Φ(distance)`).
fn tail(distance: f32) -> f32 {
    0.5 * (1. - (0.797_884_6 * (distance + 0.044_715 * distance.powi(3))).tanh())
}

/// Stacked rounded rectangles stand in for a blurred shadow, which costs too much to raster:
/// `(spread, opacity)` from the outermost layer in, so the stack's opacity at each distance
/// from the edge follows a Gaussian falloff of opacity `alpha`.
pub fn shadow_layers(alpha: f32, blur: f32) -> Vec<(f32, f32)> {
    const BANDS: usize = 8;
    if blur <= 0. {
        return vec![(0., alpha)];
    }
    // GPUI's shadows fall off like a Gaussian with this deviation, measured on its keys' glow.
    let sigma = 0.75 * blur;
    let reach = 2.5 * sigma;
    let band = 2. * reach / BANDS as f32;
    let target = |k: usize| alpha * tail((-reach + band * (k as f32 + 0.5)) / sigma);
    let mut layers = Vec::with_capacity(BANDS);
    let mut outer = 0.;
    for k in (0..BANDS).rev() {
        let inside = target(k);
        let opacity = 1. - (1. - inside) / (1. - outer);
        layers.push((-reach + band * (k + 1) as f32, opacity.clamp(0., 1.)));
        outer = inside;
    }
    layers
}

/// A rounded rectangle outline whose top and bottom corners may differ.
fn outline(rect: Rect, radii: Radii) -> String {
    let max = rect.w.min(rect.h) / 2.;
    let (t, b) = (radii.top.clamp(0., max), radii.bottom.clamp(0., max));
    let (x, y, r, bt) = (rect.x, rect.y, rect.right(), rect.bottom());
    format!(
        "M{} {y}H{}A{t} {t} 0 0 1 {r} {}V{}A{b} {b} 0 0 1 {} {bt}H{}A{b} {b} 0 0 1 {x} {}V{}A{t} {t} 0 0 1 {} {y}Z",
        x + t,
        r - t,
        y + t,
        bt - b,
        r - b,
        x + b,
        bt - b,
        y + t,
        x + t,
    )
}

impl<'a> Svg<'a> {
    /// Rectangles snap to the pixel grid of `scale_factor`, as GPUI's quads do.
    pub fn new(typeface: &'a Typeface, scale_factor: f32) -> Svg<'a> {
        Svg {
            typeface,
            scale_factor,
            defs: String::new(),
            body: String::new(),
            ids: 0,
        }
    }

    fn id(&mut self) -> String {
        self.ids += 1;
        format!("d{}", self.ids)
    }

    fn paint_attr(&mut self, attr: &str, fill: Fill) -> String {
        match fill {
            Fill::Solid(color) => {
                let (rgb, a) = hex(color);
                format!(r#"{attr}="{rgb}" {attr}-opacity="{a}""#)
            }
            Fill::Vertical(top, bottom) => {
                let id = self.id();
                let (top, top_a) = hex(top);
                let (bottom, bottom_a) = hex(bottom);
                let _ = write!(
                    self.defs,
                    r#"<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}" stop-opacity="{top_a}"/><stop offset="1" stop-color="{bottom}" stop-opacity="{bottom_a}"/></linearGradient>"#
                );
                format!(r#"{attr}="url(#{id})""#)
            }
        }
    }

    pub fn shapes(&mut self, shapes: &[Shape]) {
        for shape in shapes {
            self.shape(shape);
        }
    }

    pub fn shape(&mut self, shape: &Shape) {
        match shape {
            &Shape::Rect {
                rect,
                radii,
                fill,
                border,
            } => {
                let rect = snap_rect(rect, self.scale_factor);
                let paint = self.paint_attr("fill", fill);
                let _ = write!(self.body, r#"<path d="{}" {paint}/>"#, outline(rect, radii));
                if let Some(border) = border.filter(|b| b.width > 0.) {
                    let half = border.width / 2.;
                    let inner = Radii {
                        top: (radii.top - half).max(0.),
                        bottom: (radii.bottom - half).max(0.),
                    };
                    let (rgb, a) = hex(border.color);
                    let _ = write!(
                        self.body,
                        r#"<path d="{}" fill="none" stroke="{rgb}" stroke-opacity="{a}" stroke-width="{}"/>"#,
                        outline(rect.inset(half), inner),
                        border.width
                    );
                }
            }
            &Shape::Shadow {
                rect,
                radius,
                color,
                offset,
                blur,
            } => {
                let (rgb, _) = hex(color);
                for (spread, alpha) in shadow_layers(color.a, blur) {
                    let r = Rect::new(
                        rect.x + offset.0 - spread,
                        rect.y + offset.1 - spread,
                        rect.w + 2. * spread,
                        rect.h + 2. * spread,
                    );
                    let _ = write!(
                        self.body,
                        r#"<path d="{}" fill="{rgb}" fill-opacity="{alpha}"/>"#,
                        outline(r, Radii::all((radius + spread).max(0.)))
                    );
                }
            }
            &Shape::Line {
                from,
                to,
                width,
                color,
            } => {
                let (rgb, a) = hex(color);
                let _ = write!(
                    self.body,
                    r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{rgb}" stroke-opacity="{a}" stroke-width="{width}"/>"#,
                    from.0, from.1, to.0, to.1
                );
            }
            &Shape::Arc {
                center,
                radius,
                from,
                to,
                width,
                color,
            } => {
                let (rgb, a) = hex(color);
                let start = polar(center, radius, from);
                let end = polar(center, radius, to);
                let large = u8::from((to - from).abs() > std::f32::consts::PI);
                let sweep = u8::from(to > from);
                let _ = write!(
                    self.body,
                    r#"<path d="M{} {}A{radius} {radius} 0 {large} {sweep} {} {}" fill="none" stroke="{rgb}" stroke-opacity="{a}" stroke-width="{width}"/>"#,
                    start.0, start.1, end.0, end.1
                );
            }
            Shape::Text(text) => self.text(text),
        }
    }

    fn text(&mut self, text: &Text) {
        if text.text.trim().is_empty() {
            return;
        }
        let font = self.typeface.font(text.lettering).clone();
        let size = text.lettering.size;
        let line_height = text.lettering.line_height();
        let baseline = text.rect.y + font.metrics.baseline(size, line_height);
        let (x, anchor) = match text.align {
            Align::Left => (text.rect.x, "start"),
            Align::Center => (text.rect.center().0, "middle"),
            Align::Right => (text.rect.right(), "end"),
        };
        let clip = text.clip.map(|clip| {
            let id = self.id();
            let _ = write!(
                self.defs,
                r#"<clipPath id="{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath>"#,
                clip.x, clip.y, clip.w, clip.h
            );
            id
        });
        if let Some(id) = &clip {
            let _ = write!(self.body, r#"<g clip-path="url(#{id})">"#);
        }
        let (rgb, a) = hex(text.color);
        let _ = write!(
            self.body,
            r#"<text x="{}" y="{baseline}" font-family="{}" font-size="{size}" font-weight="{}" text-anchor="{anchor}" fill="{rgb}" fill-opacity="{a}" xml:space="preserve">{}</text>"#,
            x + text.dx,
            font.family,
            font.weight,
            escape(text.text.trim_end())
        );
        if clip.is_some() {
            self.body.push_str("</g>");
        }
    }

    /// The finished document, `width` by `height` user units.
    pub fn finish(self, width: f32, height: f32) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><defs>{}</defs>{}</svg>"#,
            self.defs, self.body
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stack's opacity `distance` past the shape's edge.
    fn stacked(layers: &[(f32, f32)], distance: f32) -> f32 {
        1. - layers
            .iter()
            .filter(|(spread, _)| *spread > distance)
            .map(|(_, alpha)| 1. - alpha)
            .product::<f32>()
    }

    #[test]
    fn stacked_shadow_layers_fade_out_like_a_blur() {
        let layers = shadow_layers(0.45, 6.);
        assert!((stacked(&layers, -20.) - 0.45).abs() < 0.03);
        assert!((stacked(&layers, 0.) - 0.225).abs() < 0.06);
        // GPUI's key glow (blur 6) still shows about 0.06 opacity 5 px out.
        assert!(
            (stacked(&layers, 5.) - 0.06).abs() < 0.03,
            "{}",
            stacked(&layers, 5.)
        );
        assert_eq!(stacked(&layers, 20.), 0.);
        let falloff: Vec<f32> = (-12..=12).map(|d| stacked(&layers, d as f32)).collect();
        assert!(falloff.windows(2).all(|w| w[0] >= w[1]));
    }
}

//! Display lists: the shapes faders, knobs and lifted strips are made of, and their painting
//! with GPUI.

use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, Font, FontWeight, Hsla, PathBuilder, Pixels,
    TextAlign, TextRun, Window, font, linear_color_stop, linear_gradient, point, px, quad, size,
};

use super::layout::Rect;
use super::theme;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    Solid(Hsla),
    /// Top to bottom.
    Vertical(Hsla, Hsla),
}

/// Corner radii; left and right corners always match.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Radii {
    pub top: f32,
    pub bottom: f32,
}

impl Radii {
    pub const fn all(radius: f32) -> Radii {
        Radii {
            top: radius,
            bottom: radius,
        }
    }
}

/// A border drawn inside the shape's rectangle, as GPUI does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Hsla,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Ui,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How a line of text is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lettering {
    pub family: Family,
    pub size: f32,
    pub bold: bool,
    leading: Option<f32>,
}

impl Lettering {
    pub const fn ui(size: f32) -> Lettering {
        Lettering {
            family: Family::Ui,
            size,
            bold: false,
            leading: None,
        }
    }

    pub const fn mono(size: f32) -> Lettering {
        Lettering {
            family: Family::Mono,
            ..Lettering::ui(size)
        }
    }

    pub const fn bold(self) -> Lettering {
        Lettering { bold: true, ..self }
    }

    pub const fn leading(self, line_height: f32) -> Lettering {
        Lettering {
            leading: Some(line_height),
            ..self
        }
    }

    /// GPUI's default line height is the golden ratio times the size, rounded.
    pub fn line_height(&self) -> f32 {
        self.leading
            .unwrap_or((self.size * std::f32::consts::GOLDEN_RATIO).round())
    }

    pub fn weight(&self) -> FontWeight {
        if self.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        }
    }

    /// The font GPUI sets this in.
    pub fn font(&self) -> Font {
        let family = match self.family {
            Family::Ui => theme::ui_font().unwrap_or(".SystemUIFont".into()),
            Family::Mono => theme::mono_font(),
        };
        Font {
            weight: self.weight(),
            ..font(family)
        }
    }
}

/// One line of text in a box: `rect.y` is the top of its line, `rect.h` the line height.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub rect: Rect,
    pub text: String,
    pub lettering: Lettering,
    pub color: Hsla,
    pub align: Align,
    /// What GPUI's placement adds to an anchored SVG placement, such as trailing spaces.
    pub dx: f32,
    pub clip: Option<Rect>,
}

impl Text {
    pub fn new(rect: Rect, text: impl Into<String>, lettering: Lettering, color: Hsla) -> Text {
        Text {
            rect,
            text: text.into(),
            lettering,
            color,
            align: Align::Left,
            dx: 0.,
            clip: None,
        }
    }

    pub fn align(self, align: Align) -> Text {
        Text { align, ..self }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect {
        rect: Rect,
        radii: Radii,
        fill: Fill,
        border: Option<Border>,
    },
    Shadow {
        rect: Rect,
        radius: f32,
        color: Hsla,
        offset: (f32, f32),
        blur: f32,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        width: f32,
        color: Hsla,
    },
    /// A stroked arc; angles in radians, clockwise from twelve o'clock.
    Arc {
        center: (f32, f32),
        radius: f32,
        from: f32,
        to: f32,
        width: f32,
        color: Hsla,
    },
    Text(Text),
}

impl Shape {
    pub fn fill(rect: Rect, color: Hsla) -> Shape {
        Shape::Rect {
            rect,
            radii: Radii::default(),
            fill: Fill::Solid(color),
            border: None,
        }
    }
}

/// Rounds a coordinate to the device pixel grid the way GPUI's layout and quads do: ties
/// toward zero.
pub fn snap(value: f32, scale_factor: f32) -> f32 {
    let device = value * scale_factor;
    (device.abs() - 0.5).ceil().copysign(device) / scale_factor
}

/// Left edge of a line `text_w` wide centered in a box, placed as GPUI's flex centering
/// places a text element: width rounded up to whole device pixels, edge snapped.
pub fn centered_left(x: f32, w: f32, text_w: f32, scale_factor: f32) -> f32 {
    let text_w = (text_w * scale_factor).ceil() / scale_factor;
    snap(x + (w - text_w) / 2., scale_factor)
}

/// Snaps each edge of `rect` to the device pixel grid.
pub fn snap_rect(rect: Rect, scale_factor: f32) -> Rect {
    let left = snap(rect.x, scale_factor);
    let top = snap(rect.y, scale_factor);
    let right = snap(rect.right(), scale_factor).max(left);
    let bottom = snap(rect.bottom(), scale_factor).max(top);
    Rect::new(left, top, right - left, bottom - top)
}

/// Twelve o'clock is angle zero; positive angles turn clockwise.
pub fn polar(center: (f32, f32), radius: f32, angle: f32) -> (f32, f32) {
    (
        center.0 + radius * angle.sin(),
        center.1 - radius * angle.cos(),
    )
}

pub fn bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(point(px(rect.x), px(rect.y)), size(px(rect.w), px(rect.h)))
}

pub fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect::new(
        bounds.origin.x.as_f32(),
        bounds.origin.y.as_f32(),
        bounds.size.width.as_f32(),
        bounds.size.height.as_f32(),
    )
}

fn at(p: (f32, f32)) -> gpui::Point<Pixels> {
    point(px(p.0), px(p.1))
}

/// Paints `shapes`, given in window coordinates, with GPUI.
pub fn paint(shapes: &[Shape], window: &mut Window, cx: &mut App) {
    for shape in shapes {
        match shape {
            Shape::Rect {
                rect,
                radii,
                fill,
                border,
            } => {
                let corners = Corners {
                    top_left: px(radii.top),
                    top_right: px(radii.top),
                    bottom_right: px(radii.bottom),
                    bottom_left: px(radii.bottom),
                };
                let background: gpui::Background = match *fill {
                    Fill::Solid(color) => color.into(),
                    Fill::Vertical(top, bottom) => linear_gradient(
                        180.,
                        linear_color_stop(top, 0.),
                        linear_color_stop(bottom, 1.),
                    ),
                };
                let (width, color) =
                    border.map_or((0., gpui::transparent_black()), |b| (b.width, b.color));
                window.paint_quad(quad(
                    bounds(*rect),
                    corners,
                    background,
                    px(width),
                    color,
                    BorderStyle::Solid,
                ));
            }
            Shape::Shadow {
                rect,
                radius,
                color,
                offset,
                blur,
            } => window.paint_drop_shadows(
                bounds(*rect),
                Corners::all(px(*radius)),
                &[BoxShadow {
                    color: *color,
                    offset: at(*offset),
                    blur_radius: px(*blur),
                    spread_radius: px(0.),
                    inset: false,
                }],
            ),
            Shape::Line {
                from,
                to,
                width,
                color,
            } => {
                let mut path = PathBuilder::stroke(px(*width));
                path.move_to(at(*from));
                path.line_to(at(*to));
                if let Ok(path) = path.build() {
                    window.paint_path(path, *color);
                }
            }
            &Shape::Arc {
                center,
                radius,
                from,
                to,
                width,
                color,
            } => {
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(at(polar(center, radius, from)));
                path.arc_to(
                    point(px(radius), px(radius)),
                    px(0.),
                    (to - from).abs() > std::f32::consts::PI,
                    to > from,
                    at(polar(center, radius, to)),
                );
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
            Shape::Text(text) => paint_text(text, window, cx),
        }
    }
}

fn paint_text(text: &Text, window: &mut Window, cx: &mut App) {
    let run = TextRun {
        len: text.text.len(),
        font: text.lettering.font(),
        color: text.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        text.text.clone().into(),
        px(text.lettering.size),
        &[run],
        None,
    );
    let (x, align) = match text.align {
        Align::Left => (text.rect.x, TextAlign::Left),
        Align::Center => {
            let width = line.width.as_f32();
            let x = centered_left(text.rect.x, text.rect.w, width, window.scale_factor());
            (x, TextAlign::Left)
        }
        Align::Right => (text.rect.x, TextAlign::Right),
    };
    let origin = point(px(x), px(text.rect.y));
    let height = px(text.lettering.line_height());
    let _ = line.paint(origin, height, align, Some(px(text.rect.w)), window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_text_lands_where_flex_centering_puts_it() {
        assert_eq!(centered_left(10., 76., 23.3, 1.), 36.);
        assert_eq!(centered_left(0., 10., 5., 1.), 2.);
        assert_eq!(centered_left(0., 10., 5., 2.), 2.5);
    }

    #[test]
    fn snapping_rounds_ties_toward_zero_on_the_device_grid() {
        assert_eq!(snap(12.5, 1.), 12.);
        assert_eq!(snap(12.6, 1.), 13.);
        assert_eq!(snap(12.5, 2.), 12.5);
        assert_eq!(snap(12.25, 2.), 12.);
        assert_eq!(
            snap_rect(Rect::new(47.5, 10., 5., 20.), 1.),
            Rect::new(47., 10., 5., 20.)
        );
    }
}

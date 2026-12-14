//! The image a strip is drawn as while carried. GPUI cannot rotate or scale ordinary elements,
//! so an SVG twin of the card is rasterized with the carry's scale and tilt baked in.

use std::sync::{Arc, LazyLock};

use gpui::{
    App, Bounds, Pixels, RenderImage, SharedString, TextRun, TruncateFrom, Window, point, px, size,
};
use resvg::{tiny_skia, usvg};

use super::carry::{LIFTED_SCALE, Pose};
use super::layout::{BORDER, Rect, STRIP_W, StripLayout};
use super::paint::{Align, Border, Fill, Lettering, Radii, Shape, Text, snap_rect};
use super::strip::{
    CARD_RADIUS, Face, KEY_LABEL, KEY_TEXT_W, Keys, LEVEL, PERCENT, PLATE_PAD_X, PLATE_RADIUS,
    READOUT_PAD_Y, READOUT_RADIUS, SCRIBBLE_TEXT_W, SETUP_LABEL, SUBTITLE, TARGET, TARGET_W, TITLE,
    VERB,
};
use super::svg::{Metrics, Svg, SvgFont, Typeface};
use super::{fader, knob, theme};

/// The system fonts, loaded once; `warm_fonts` loads them before the first lift needs them.
static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

pub fn warm_fonts() {
    std::thread::spawn(|| LazyLock::force(&FONTS));
}

/// One visual line of text, as GPUI broke and truncated it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub text: String,
    /// What GPUI's placement adds to an anchored SVG placement.
    pub dx: f32,
}

impl Line {
    pub fn new(text: impl Into<String>) -> Line {
        Line {
            text: text.into(),
            dx: 0.,
        }
    }
}

/// A strip's text, set the way the live strip sets it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lines {
    pub title: Vec<Line>,
    pub subtitle: Option<Line>,
    pub setup: Line,
    pub mute: Line,
    /// DEFAULT, or the routing verb over its target.
    pub bottom: Vec<Line>,
    pub level: Line,
    pub percent: Line,
}

/// Everything the twin draws: what the strip shows, at what height, with which text.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub face: Face,
    pub height: f32,
    /// Device pixels per pixel; the twin snaps to them as the live strip does.
    pub scale_factor: f32,
    pub lines: Lines,
    pub typeface: Typeface,
}

/// How GPUI places a line: aligned in a box, or in a box shrunk to the text and centered.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    In(Align),
    Centered,
}

/// Breaks and truncates `text` as a GPUI text element `width` wide does: wrapped to `clamp`
/// lines with an ellipsis when given, else one truncated line.
fn set(
    text: &str,
    lettering: Lettering,
    width: f32,
    clamp: Option<usize>,
    place: Place,
    window: &Window,
    cx: &App,
) -> Vec<Line> {
    let font = lettering.font();
    let font_size = px(lettering.size);
    let runs = |len| {
        [TextRun {
            len,
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }]
    };
    let text: SharedString = text.to_owned().into();
    let full = runs(text.len());
    let mut wrapper = cx.text_system().line_wrapper(font.clone(), font_size);
    let text = match clamp {
        Some(lines) => {
            let affix = "…";
            let end = TruncateFrom::End;
            let (text, _) =
                wrapper.truncate_wrapped_line(text, px(width), lines, affix, &full, end);
            text
        }
        None => {
            let shaped = window
                .text_system()
                .shape_line(text.clone(), font_size, &full, None);
            if shaped.width <= px(width) {
                text
            } else {
                let end = TruncateFrom::End;
                let (text, _) = wrapper.truncate_line(text, px(width), "…", &full, end);
                text
            }
        }
    };
    drop(wrapper);
    let wrap = clamp.map(|_| px(width));
    let Ok(shaped) =
        window
            .text_system()
            .shape_text(text.clone(), font_size, &runs(text.len()), wrap, clamp)
    else {
        return vec![Line::new(text.to_string())];
    };
    let mut lines = Vec::new();
    for wrapped in &shaped {
        let layout = &wrapped.unwrapped_layout;
        let glyphs: Vec<(usize, f32)> = layout
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|g| (g.index, g.position.x.as_f32())))
            .collect();
        let width = layout.width.as_f32();
        let x_at = |byte: usize| {
            glyphs
                .iter()
                .find(|(index, _)| *index >= byte)
                .map_or(width, |g| g.1)
        };
        let mut ends: Vec<usize> = wrapped
            .wrap_boundaries
            .iter()
            .filter_map(|b| layout.runs.get(b.run_ix)?.glyphs.get(b.glyph_ix))
            .map(|glyph| glyph.index)
            .collect();
        ends.push(wrapped.text.len());
        let mut start = 0;
        for end in ends {
            let segment = wrapped.text.get(start..end).unwrap_or_default();
            let trimmed = segment.trim_end();
            let left = x_at(start);
            let full = x_at(end) - left;
            let visible = x_at(start + trimmed.len()) - left;
            let dx = match place {
                Place::In(Align::Left) => 0.,
                Place::In(Align::Center) => (visible - full) / 2.,
                Place::In(Align::Right) => visible - full,
                Place::Centered => (visible - full.ceil()) / 2.,
            };
            lines.push(Line {
                text: trimmed.to_owned(),
                dx,
            });
            start = end;
        }
    }
    lines
}

/// The font GPUI sets `lettering` in. A missing family falls back to GPUI's stack at regular
/// weight, so the twin asks rather than assumes.
fn svg_font(lettering: Lettering, window: &Window, cx: &App) -> SvgFont {
    let wanted = lettering.font();
    let text = window.text_system();
    let id = text.resolve_font(&wanted);
    let used = cx.text_system().get_font_for_id(id).unwrap_or(wanted);
    let family = gpui::font_name_with_fallbacks(&used.family, "IBM Plex Sans");
    let em = px(100.);
    let metrics = Metrics {
        ascent: text.ascent(id, em).as_f32() / 100.,
        descent: text.descent(id, em).as_f32() / 100.,
    };
    SvgFont::new(family, used.weight.0.round() as u16, metrics)
}

/// What the strip shows now, with its text set by GPUI's text system.
pub fn snapshot(face: &Face, height: f32, window: &Window, cx: &App) -> Snapshot {
    let set = |text: &str, lettering, width, clamp, place| {
        set(text, lettering, width, clamp, place, window, cx)
    };
    let one = |text: &str, lettering, width, place| {
        set(text, lettering, width, None, place)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    let center = Place::In(Align::Center);
    let title = match face.subtitle {
        Some(_) => set(&face.title, TITLE, SCRIBBLE_TEXT_W, None, center),
        None => set(&face.title, TITLE, SCRIBBLE_TEXT_W, Some(2), center),
    };
    let subtitle = face
        .subtitle
        .as_deref()
        .map(|s| one(s, SUBTITLE, SCRIBBLE_TEXT_W, center));
    let bottom = match &face.keys {
        Keys::Device { .. } => vec![one("DEFAULT", KEY_LABEL, KEY_TEXT_W, Place::Centered)],
        Keys::Stream { verb, target, .. } => {
            let left = Place::In(Align::Left);
            vec![
                one(&format!("{verb} ▾"), VERB, KEY_TEXT_W, left),
                one(target, TARGET, TARGET_W, left),
            ]
        }
    };
    // The readout's lines never truncate.
    let unbounded = f32::INFINITY;
    Snapshot {
        face: face.clone(),
        height,
        scale_factor: window.scale_factor(),
        lines: Lines {
            title,
            subtitle,
            setup: one("SETUP", SETUP_LABEL, KEY_TEXT_W, Place::Centered),
            mute: one("MUTE", KEY_LABEL, KEY_TEXT_W, Place::Centered),
            bottom,
            level: one(&face.level, LEVEL, unbounded, Place::Centered),
            percent: one(&face.percent, PERCENT, unbounded, Place::Centered),
        },
        typeface: Typeface {
            ui: svg_font(Lettering::ui(10.), window, cx),
            ui_bold: svg_font(Lettering::ui(10.).bold(), window, cx),
            mono: svg_font(Lettering::mono(10.), window, cx),
            mono_bold: svg_font(Lettering::mono(10.).bold(), window, cx),
        },
    }
}

fn text(rect: Rect, line: &Line, lettering: Lettering, color: gpui::Hsla, align: Align) -> Shape {
    Shape::Text(Text {
        dx: line.dx,
        ..Text::new(rect, line.text.clone(), lettering, color).align(align)
    })
}

/// A lit or dark key with its label centered, as `theme::backlit_button` draws it.
fn key(shapes: &mut Vec<Shape>, rect: Rect, lit: gpui::Hsla, on: bool) -> theme::Face {
    let face = theme::key_face(lit, on);
    if let Some(glow) = face.glow {
        shapes.push(Shape::Shadow {
            rect,
            radius: theme::KEY_RADIUS,
            color: glow,
            offset: (0., 0.),
            blur: theme::GLOW_BLUR,
        });
    }
    shapes.push(Shape::Rect {
        rect,
        radii: Radii::all(theme::KEY_RADIUS),
        fill: Fill::Vertical(face.top, face.bottom),
        border: Some(Border {
            width: BORDER,
            color: face.border,
        }),
    });
    face
}

/// A line box of `lettering` centered vertically in `rect`'s content.
fn centered(rect: Rect, lettering: Lettering) -> Rect {
    let line = lettering.line_height();
    Rect::new(rect.x, rect.y + (rect.h - line) / 2., rect.w, line)
}

fn label(shapes: &mut Vec<Shape>, rect: Rect, line: &Line, lettering: Lettering, ink: gpui::Hsla) {
    let inner = rect.inset(BORDER);
    let Shape::Text(text) = text(
        centered(inner, lettering),
        line,
        lettering,
        ink,
        Align::Center,
    ) else {
        return;
    };
    shapes.push(Shape::Text(Text {
        clip: Some(inner),
        ..text
    }));
}

/// The twin's display list: the whole card in card coordinates.
pub fn display(snapshot: &Snapshot) -> Vec<Shape> {
    let face = &snapshot.face;
    let lines = &snapshot.lines;
    let layout = StripLayout::new(face.kind(), snapshot.height);
    let card = theme::card_face();
    let mut shapes = vec![Shape::Rect {
        rect: layout.card,
        radii: Radii::all(CARD_RADIUS),
        fill: Fill::Vertical(card.top, card.bottom),
        border: Some(Border {
            width: BORDER,
            color: card.border,
        }),
    }];

    let plate = theme::plate_face(face.backlight);
    shapes.push(Shape::Rect {
        rect: layout.scribble,
        radii: Radii::all(PLATE_RADIUS),
        fill: Fill::Vertical(plate.top, plate.bottom),
        border: Some(Border {
            width: BORDER,
            color: plate.border,
        }),
    });
    let inner = layout.scribble.inset(BORDER);
    let rows = lines.title.len() + usize::from(lines.subtitle.is_some());
    let mut y = inner.y + (inner.h - rows as f32 * TITLE.line_height()) / 2.;
    let x = inner.x + PLATE_PAD_X;
    let mut write = |line: &Line, lettering: Lettering, color| {
        let rect = Rect::new(x, y, SCRIBBLE_TEXT_W, lettering.line_height());
        if let Shape::Text(t) = text(rect, line, lettering, color, Align::Center) {
            shapes.push(Shape::Text(Text {
                clip: Some(inner),
                ..t
            }));
        }
        y += lettering.line_height();
    };
    for line in &lines.title {
        write(line, TITLE, plate.ink);
    }
    if let Some(line) = &lines.subtitle {
        write(line, SUBTITLE, plate.ink.opacity(0.7));
    }

    if let (Some(rect), Keys::Device { setup_open, .. }) = (layout.setup, &face.keys) {
        let lit = key(&mut shapes, rect, theme::text_dim(), *setup_open);
        label(&mut shapes, rect, &lines.setup, SETUP_LABEL, lit.ink);
    }

    let scale_factor = snapshot.scale_factor;
    shapes.extend(knob::display(&face.knob, layout.knob, scale_factor));
    shapes.extend(fader::body(&face.fader, layout.fader, scale_factor));

    let readout = layout.readout;
    shapes.push(Shape::Rect {
        rect: readout,
        radii: Radii::all(READOUT_RADIUS),
        fill: Fill::Solid(theme::recess()),
        border: Some(Border {
            width: BORDER,
            color: theme::shadow(),
        }),
    });
    let top = readout.y + BORDER + READOUT_PAD_Y;
    let level = Rect::new(readout.x, top, readout.w, LEVEL.line_height());
    shapes.push(text(
        level,
        &lines.level,
        LEVEL,
        theme::lcd(),
        Align::Center,
    ));
    let percent = Rect::new(readout.x, level.bottom(), readout.w, PERCENT.line_height());
    let dim = theme::lcd().opacity(0.5);
    shapes.push(text(percent, &lines.percent, PERCENT, dim, Align::Center));

    let mute = key(&mut shapes, layout.mute, theme::mute(), face.muted);
    label(&mut shapes, layout.mute, &lines.mute, KEY_LABEL, mute.ink);

    let bottom = layout.bottom;
    match &face.keys {
        Keys::Device { is_default, .. } => {
            let lit = key(&mut shapes, bottom, theme::default(), *is_default);
            if let Some(line) = lines.bottom.first() {
                label(&mut shapes, bottom, line, KEY_LABEL, lit.ink);
            }
        }
        Keys::Stream { route_open, .. } => {
            let lit = key(&mut shapes, bottom, face.accent, *route_open);
            let inner = bottom.inset(BORDER);
            let height = VERB.line_height() + TARGET.line_height();
            let mut y = inner.y + (inner.h - height) / 2.;
            let x = inner.x + theme::KEY_PAD_X;
            for (line, lettering) in lines.bottom.iter().zip([VERB, TARGET]) {
                let rect = Rect::new(x, y, TARGET_W, lettering.line_height());
                if let Shape::Text(t) = text(rect, line, lettering, lit.ink, Align::Left) {
                    shapes.push(Shape::Text(Text {
                        clip: Some(inner),
                        ..t
                    }));
                }
                y += lettering.line_height();
            }
        }
    }
    shapes
}

/// The meter ladder of the twin, drawn apart from the SVG: it changes many times a second.
pub fn meter(snapshot: &Snapshot) -> Vec<Shape> {
    let layout = StripLayout::new(snapshot.face.kind(), snapshot.height);
    fader::meter_display(&snapshot.face.fader, layout.fader, snapshot.scale_factor)
}

/// The twin, except its meter, as an SVG document the size of the card.
pub fn svg(snapshot: &Snapshot) -> String {
    let mut svg = Svg::new(&snapshot.typeface, snapshot.scale_factor);
    svg.shapes(&display(snapshot));
    svg.finish(STRIP_W, snapshot.height)
}

pub fn parse(svg: &str) -> Option<usvg::Tree> {
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &options).ok()
}

/// A rasterized pose: the pixels, and where their top left corner sits relative to the grab
/// point, in device pixels.
pub struct Raster {
    pub pixmap: tiny_skia::Pixmap,
    pub origin: (i32, i32),
}

/// The shadow's reach beyond the card at full lift, in card pixels.
const SHADOW_REACH: f32 = 20.;
const SHADOW_LAYERS: usize = 5;

fn rounded(rect: Rect, radius: f32) -> Option<tiny_skia::Path> {
    let r = radius.clamp(0., rect.w.min(rect.h) / 2.);
    let (x, y, right, bottom) = (rect.x, rect.y, rect.right(), rect.bottom());
    let mut path = tiny_skia::PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(right - r, y);
    path.quad_to(right, y, right, y + r);
    path.line_to(right, bottom - r);
    path.quad_to(right, bottom, right - r, bottom);
    path.line_to(x + r, bottom);
    path.quad_to(x, bottom, x, bottom - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    path.finish()
}

/// Stacked, offset, faint rounded rectangles under the card: a blur filter costs too much.
fn shadow(pixmap: &mut tiny_skia::Pixmap, card: Rect, lift: f32, transform: tiny_skia::Transform) {
    if lift <= 0. {
        return;
    }
    let blur = 3. + 13. * lift;
    let drop = 1. + 9. * lift;
    let total = 0.55 * lift;
    let each = 1. - (1. - total).powf(1. / SHADOW_LAYERS as f32);
    let rgb = theme::shadow().to_rgb();
    let byte = |c: f32| (c.clamp(0., 1.) * 255.).round() as u8;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(byte(rgb.r), byte(rgb.g), byte(rgb.b), byte(each));
    for layer in 0..SHADOW_LAYERS {
        let spread = blur * (layer as f32 / (SHADOW_LAYERS - 1) as f32 - 0.5);
        let rect = Rect::new(
            card.x - spread,
            card.y + drop - spread,
            card.w + 2. * spread,
            card.h + 2. * spread,
        );
        if let Some(path) = rounded(rect, CARD_RADIUS + spread.max(0.)) {
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
        }
    }
}

/// Transparent device pixels around the flat card, so sampling it gives soft edges.
const TEXTURE_PAD: f32 = 2.;

/// The twin, parsed, and drawn flat once at lifted size: a tilted pose samples that image
/// instead of drawing every shape again. The meter is painted over a copy of the flat card, so
/// a new peak costs a few rectangles rather than a new parse.
pub struct Twin {
    tree: usvg::Tree,
    card: (f32, f32),
    scale_factor: f32,
    meter: Vec<Shape>,
    /// The card without its meter, `density` device pixels per card pixel.
    base: tiny_skia::Pixmap,
    /// `base` with the meter painted on.
    texture: tiny_skia::Pixmap,
    density: f32,
}

impl Twin {
    pub fn new(
        tree: usvg::Tree,
        card: (f32, f32),
        scale_factor: f32,
        meter: Vec<Shape>,
    ) -> Option<Twin> {
        let density = scale_factor * LIFTED_SCALE;
        let width = (card.0 * density + 2. * TEXTURE_PAD).ceil() as u32;
        let height = (card.1 * density + 2. * TEXTURE_PAD).ceil() as u32;
        let mut base = tiny_skia::Pixmap::new(width, height)?;
        resvg::render(&tree, Self::flat(density), &mut base.as_mut());
        let mut twin = Twin {
            tree,
            card,
            scale_factor,
            meter: Vec::new(),
            texture: base.clone(),
            base,
            density,
        };
        twin.set_meter(meter);
        Some(twin)
    }

    fn flat(density: f32) -> tiny_skia::Transform {
        tiny_skia::Transform::from_scale(density, density).post_translate(TEXTURE_PAD, TEXTURE_PAD)
    }

    /// Paints a new meter over the flat card.
    pub fn set_meter(&mut self, meter: Vec<Shape>) {
        self.texture.clone_from(&self.base);
        let flat = Self::flat(self.density);
        fill(&mut self.texture, &meter, self.scale_factor, flat);
        self.meter = meter;
    }

    /// Draws every shape of the card with `transform`, for poses that must match the real card.
    fn draw(&self, pixmap: &mut tiny_skia::Pixmap, transform: tiny_skia::Transform) {
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        fill(pixmap, &self.meter, self.scale_factor, transform);
    }
}

/// Paints solid, square-cornered rectangles snapped as GPUI snaps its quads; the meter ladder
/// is made of nothing else.
fn fill(
    pixmap: &mut tiny_skia::Pixmap,
    shapes: &[Shape],
    scale_factor: f32,
    transform: tiny_skia::Transform,
) {
    let byte = |c: f32| (c.clamp(0., 1.) * 255.).round() as u8;
    for shape in shapes {
        let &Shape::Rect {
            rect,
            fill: Fill::Solid(color),
            ..
        } = shape
        else {
            continue;
        };
        let rect = snap_rect(rect, scale_factor);
        let Some(rect) = tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.w, rect.h) else {
            continue;
        };
        let rgb = color.to_rgb();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(byte(rgb.r), byte(rgb.g), byte(rgb.b), byte(rgb.a));
        pixmap.fill_rect(rect, &paint, transform, None);
    }
}

/// Draws the card scaled by `scale` and tilted by `angle` degrees about `grab`, at `scale_factor`
/// device pixels per pixel, with a shadow as deep as `lift`. An upright, unscaled card is drawn
/// from its shapes, so it matches the real card it hands over to.
pub fn raster(twin: &Twin, grab: (f32, f32), pose: Pose, scale_factor: f32) -> Option<Raster> {
    let card = twin.card;
    let about_grab = tiny_skia::Transform::from_translate(-grab.0, -grab.1)
        .post_scale(pose.scale, pose.scale)
        .post_rotate(pose.angle)
        .post_scale(scale_factor, scale_factor);
    let reach = Rect::new(0., 0., card.0, card.1).inset(-SHADOW_REACH);
    let mut corners = [
        tiny_skia::Point::from_xy(reach.x, reach.y),
        tiny_skia::Point::from_xy(reach.right(), reach.y),
        tiny_skia::Point::from_xy(reach.right(), reach.bottom()),
        tiny_skia::Point::from_xy(reach.x, reach.bottom()),
    ];
    about_grab.map_points(&mut corners);
    let fold = |pick: fn(f32, f32) -> f32, axis: fn(&tiny_skia::Point) -> f32| {
        corners.iter().map(axis).fold(axis(&corners[0]), pick)
    };
    let left = fold(f32::min, |p| p.x).floor();
    let top = fold(f32::min, |p| p.y).floor();
    let right = fold(f32::max, |p| p.x).ceil();
    let bottom = fold(f32::max, |p| p.y).ceil();
    let mut pixmap = tiny_skia::Pixmap::new((right - left) as u32, (bottom - top) as u32)?;
    let transform = about_grab.post_translate(-left, -top);
    shadow(
        &mut pixmap,
        Rect::new(0., 0., card.0, card.1),
        pose.lift,
        transform,
    );
    if pose.angle == 0. && pose.scale == 1. {
        twin.draw(&mut pixmap, transform);
    } else {
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        let to_card = tiny_skia::Transform::from_translate(-TEXTURE_PAD, -TEXTURE_PAD)
            .post_scale(1. / twin.density, 1. / twin.density);
        let sampled = to_card.post_concat(transform);
        pixmap.draw_pixmap(0, 0, twin.texture.as_ref(), &paint, sampled, None);
    }
    Some(Raster {
        pixmap,
        origin: (left as i32, top as i32),
    })
}

/// GPUI wants straight-alpha BGRA; tiny-skia gives premultiplied RGBA.
fn image(pixmap: tiny_skia::Pixmap) -> Option<Arc<RenderImage>> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut data = pixmap.take();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u16::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let buffer = image::RgbaImage::from_raw(width, height, data)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Poses closer than this draw the same image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Quantized {
    angle: i32,
    scale: i32,
    lift: i32,
    scale_factor: u32,
}

impl Quantized {
    fn of(pose: Pose, scale_factor: f32) -> Quantized {
        Quantized {
            angle: (pose.angle * 10.).round() as i32,
            scale: (pose.scale * 500.).round() as i32,
            lift: (pose.lift * 50.).round() as i32,
            scale_factor: scale_factor.to_bits(),
        }
    }

    fn pose(self) -> Pose {
        Pose {
            pivot: (0., 0.),
            angle: self.angle as f32 / 10.,
            scale: self.scale as f32 / 500.,
            lift: self.lift as f32 / 50.,
        }
    }
}

/// A snapshot with its meter left out: what the parsed twin depends on.
#[derive(PartialEq)]
struct Body(Snapshot);

impl Body {
    fn of(snapshot: &Snapshot) -> Body {
        let mut body = snapshot.clone();
        body.face.fader.peak = 0.;
        Body(body)
    }
}

struct Shown {
    pose: Quantized,
    image: Arc<RenderImage>,
    origin: (i32, i32),
}

/// The carried card's twin and its current image, kept across frames.
#[derive(Default)]
pub struct Lifted {
    twin: Option<(Body, Twin)>,
    shown: Option<Shown>,
}

impl Lifted {
    /// Brings the image up to date with what the strip shows and how it is held.
    pub fn update(
        &mut self,
        snapshot: Snapshot,
        grab: (f32, f32),
        pose: Pose,
        window: &mut Window,
    ) {
        let scale_factor = window.scale_factor();
        let body = Body::of(&snapshot);
        match &mut self.twin {
            Some((old, twin)) if *old == body => {
                let meter = meter(&snapshot);
                if twin.meter != meter {
                    twin.set_meter(meter);
                    self.retire(window);
                }
            }
            _ => {
                let card = (STRIP_W, snapshot.height);
                let tree = parse(&svg(&snapshot));
                let twin = tree.and_then(|t| Twin::new(t, card, scale_factor, meter(&snapshot)));
                let Some(twin) = twin else {
                    return;
                };
                self.twin = Some((body, twin));
                self.retire(window);
            }
        }
        let quantized = Quantized::of(pose, scale_factor);
        if self.shown.as_ref().is_some_and(|s| s.pose == quantized) {
            return;
        }
        let Some((_, twin)) = &self.twin else {
            return;
        };
        let Some(raster) = raster(twin, grab, quantized.pose(), scale_factor) else {
            return;
        };
        let origin = raster.origin;
        let Some(image) = image(raster.pixmap) else {
            return;
        };
        self.retire(window);
        self.shown = Some(Shown {
            pose: quantized,
            image,
            origin,
        });
    }

    /// The image and where to paint it for a card held at `pivot`.
    pub fn placed(
        &self,
        pivot: (f32, f32),
        scale_factor: f32,
    ) -> Option<(Arc<RenderImage>, Bounds<Pixels>)> {
        let shown = self.shown.as_ref()?;
        let size_px = shown.image.size(0);
        let x = (pivot.0 * scale_factor).round() + shown.origin.0 as f32;
        let y = (pivot.1 * scale_factor).round() + shown.origin.1 as f32;
        let bounds = Bounds::new(
            point(px(x / scale_factor), px(y / scale_factor)),
            size(
                px(size_px.width.0 as f32 / scale_factor),
                px(size_px.height.0 as f32 / scale_factor),
            ),
        );
        Some((shown.image.clone(), bounds))
    }

    fn retire(&mut self, window: &mut Window) {
        if let Some(shown) = self.shown.take() {
            let _ = window.drop_image(shown.image);
        }
    }

    /// Forgets the twin and frees its image.
    pub fn clear(&mut self, window: &mut Window) {
        self.retire(window);
        self.twin = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::domain::model::{DeviceId, Direction, NodeId, StreamId};
    use crate::domain::view::Section;
    use crate::domain::volume::Volume;
    use crate::ui::fader::Fader;
    use crate::ui::format;
    use crate::ui::knob::Knob;
    use crate::ui::paint;

    const OUT: &str = "/tmp/opencode/darkfader-lift/twin";

    /// Ascent and descent the way swash reads them: typographic when the font asks, else hhea.
    fn sfnt_metrics(data: &[u8]) -> Option<Metrics> {
        let u16_at = |at: usize| Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
        let u32_at = |at: usize| {
            Some(u32::from_be_bytes([
                *data.get(at)?,
                *data.get(at + 1)?,
                *data.get(at + 2)?,
                *data.get(at + 3)?,
            ]))
        };
        let table = |tag: &[u8; 4]| {
            (0..usize::from(u16_at(4)?)).find_map(|i| {
                let record = 12 + 16 * i;
                (data.get(record..record + 4)? == tag).then(|| u32_at(record + 8))?
            })
        };
        let head = table(b"head")? as usize;
        let hhea = table(b"hhea")? as usize;
        let em = f32::from(u16_at(head + 18)?);
        let signed = |at| u16_at(at).map(|v| f32::from(v as i16));
        let typo = table(b"OS/2")
            .map(|os2| os2 as usize)
            .filter(|&os2| u16_at(os2 + 62).is_some_and(|flags| flags & 0x80 != 0));
        let (ascent, descent) = match typo {
            Some(os2) => (signed(os2 + 68)?, signed(os2 + 70)?),
            None => (signed(hhea + 4)?, signed(hhea + 6)?),
        };
        Some(Metrics {
            ascent: ascent / em,
            descent: -descent / em,
        })
    }

    fn find(family: &str, weight: u16) -> Option<Metrics> {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family)],
            weight: usvg::fontdb::Weight(weight),
            ..Default::default()
        };
        let id = FONTS.query(&query)?;
        FONTS
            .with_face_data(id, |data, _| sfnt_metrics(data))
            .flatten()
    }

    /// Resolves a lettering as GPUI does: the configured family, else the first fallback found,
    /// at regular weight.
    fn resolve(lettering: Lettering) -> SvgFont {
        let family = match lettering.family {
            paint::Family::Ui => theme::ui_font().map_or("IBM Plex Sans".into(), |f| f.to_string()),
            paint::Family::Mono => theme::mono_font().to_string(),
        };
        let weight = if lettering.bold { 700 } else { 400 };
        if let Some(metrics) = find(&family, weight) {
            return SvgFont::new(&family, weight, metrics);
        }
        crate::ui::svg::FALLBACKS
            .iter()
            .find_map(|family| Some(SvgFont::new(family, 400, find(family, 400)?)))
            .unwrap_or_else(|| {
                SvgFont::new(
                    "sans-serif",
                    400,
                    Metrics {
                        ascent: 0.93,
                        descent: 0.24,
                    },
                )
            })
    }

    fn typeface() -> Typeface {
        let typeface = Typeface {
            ui: resolve(Lettering::ui(10.)),
            ui_bold: resolve(Lettering::ui(10.).bold()),
            mono: resolve(Lettering::mono(10.)),
            mono_bold: resolve(Lettering::mono(10.).bold()),
        };
        println!("{typeface:?}");
        typeface
    }

    fn device() -> Snapshot {
        let node = NodeId::Device(DeviceId {
            direction: Direction::Output,
            index: 1,
        });
        let accent = theme::accent(Section::Outputs);
        let level = Volume::from_db(-6.0);
        let face = Face {
            node,
            section: Section::Outputs,
            key: "alsa_output.hyperx".into(),
            accent,
            backlight: accent,
            title: "HyperX Cloud III Wireless".into(),
            subtitle: None,
            tooltip: String::new(),
            knob: Knob {
                node,
                balance: Some(0.2),
                channels: 2,
                accent,
            },
            fader: Fader {
                node,
                position: Some(level.fader_position()),
                peak: 0.1,
                muted: false,
                accent,
            },
            level: format!("{} dB", format::db(level)),
            percent: format::percent(level),
            muted: false,
            keys: Keys::Device {
                setup_open: false,
                is_default: true,
            },
        };
        Snapshot {
            lines: Lines {
                title: vec![Line::new("HyperX Cloud"), Line::new("III Wireless")],
                subtitle: None,
                setup: Line::new("SETUP"),
                mute: Line::new("MUTE"),
                bottom: vec![Line::new("DEFAULT")],
                level: Line::new(face.level.clone()),
                percent: Line::new(face.percent.clone()),
            },
            face,
            height: 551.,
            scale_factor: 1.,
            typeface: typeface(),
        }
    }

    fn stream() -> Snapshot {
        let mut snapshot = device();
        let node = NodeId::Stream(StreamId {
            direction: Direction::Output,
            index: 7,
        });
        let accent = theme::accent(Section::Playback);
        let face = &mut snapshot.face;
        face.node = node;
        face.section = Section::Playback;
        face.accent = accent;
        face.backlight = accent;
        face.title = "Firefox".into();
        face.subtitle = Some("Lofi beats to code to".into());
        face.knob.accent = accent;
        face.fader.accent = accent;
        face.keys = Keys::Stream {
            verb: "PLAYS ON",
            hint: "Plays on",
            target: "HyperX Cloud III Wireless".into(),
            route_open: false,
        };
        snapshot.lines.title = vec![Line::new("Firefox")];
        // As GPUI truncates them to the label widths.
        snapshot.lines.subtitle = Some(Line::new("Lofi beats to c…"));
        snapshot.lines.bottom = vec![Line::new("PLAYS ON ▾"), Line::new("HyperX Clou…")];
        snapshot
    }

    const GRAY_CARD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="88" height="200"><rect width="88" height="200" fill="#808080"/></svg>"##;

    fn pose(scale: f32, angle: f32, lift: f32) -> Pose {
        Pose {
            pivot: (0., 0.),
            scale,
            angle,
            lift,
        }
    }

    fn gray_twin(scale_factor: f32) -> Twin {
        let twin = parse(GRAY_CARD).and_then(|t| Twin::new(t, (88., 200.), scale_factor, vec![]));
        let Some(twin) = twin else {
            panic!("the test card does not parse");
        };
        twin
    }

    #[test]
    fn a_tilted_card_drawn_from_its_texture_matches_its_shapes() {
        let snapshot = device();
        let card = (STRIP_W, snapshot.height);
        let twin = parse(&svg(&snapshot)).and_then(|t| Twin::new(t, card, 1., meter(&snapshot)));
        let Some(twin) = twin else {
            panic!("the twin does not parse");
        };
        let held = pose(LIFTED_SCALE, 3., 0.);
        let Some(sampled) = raster(&twin, (30., 16.), held, 1.) else {
            panic!("the raster does not fit");
        };
        let mut drawn = sampled.pixmap.clone();
        drawn.fill(tiny_skia::Color::TRANSPARENT);
        let transform = tiny_skia::Transform::from_translate(-30., -16.)
            .post_scale(LIFTED_SCALE, LIFTED_SCALE)
            .post_rotate(3.)
            .post_translate(-sampled.origin.0 as f32, -sampled.origin.1 as f32);
        twin.draw(&mut drawn, transform);
        let (a, b) = (sampled.pixmap.data(), drawn.data());
        let total: u64 = a
            .iter()
            .zip(b)
            .map(|(x, y)| u64::from(x.abs_diff(*y)))
            .sum();
        let mean = total as f64 / a.len() as f64;
        assert!(mean < 2.5, "mean channel difference {mean:.2}");
    }

    #[test]
    fn a_new_peak_shows_as_if_the_twin_were_built_with_it() {
        let quiet = device();
        let mut loud = device();
        loud.face.fader.peak = 0.9;
        let card = (STRIP_W, quiet.height);
        let build = |snapshot: &Snapshot| {
            let twin = parse(&svg(snapshot)).and_then(|t| Twin::new(t, card, 1., meter(snapshot)));
            let Some(twin) = twin else {
                panic!("the twin does not parse");
            };
            twin
        };
        let mut updated = build(&quiet);
        updated.set_meter(meter(&loud));
        let held = pose(LIFTED_SCALE, -4., 1.);
        let pixels = |twin: &Twin| raster(twin, (30., 16.), held, 1.).map(|r| r.pixmap);
        assert!(pixels(&updated) == pixels(&build(&loud)));
        assert!(pixels(&updated) != pixels(&build(&quiet)));
    }

    #[test]
    fn a_seated_card_lands_with_its_grab_point_on_the_pivot() {
        let twin = gray_twin(2.);
        let Some(raster) = raster(&twin, (30., 15.), pose(1., 0., 0.), 2.) else {
            panic!("the raster does not fit");
        };
        let reach = (SHADOW_REACH * 2.) as i32;
        assert_eq!(raster.origin, (-30 * 2 - reach, -15 * 2 - reach));
        let at = |x: u32, y: u32| raster.pixmap.pixel(x, y).map(|p| p.alpha());
        let corner = (reach as u32, reach as u32);
        assert_eq!(at(corner.0, corner.1), Some(255));
        assert_eq!(at(corner.0 - 1, corner.1 - 1), Some(0));
    }

    #[test]
    fn a_lifted_card_casts_a_shadow_below_it() {
        let twin = gray_twin(1.);
        let below = |lift| {
            let Some(raster) = raster(&twin, (44., 15.), pose(1., 0., lift), 1.) else {
                panic!("the raster does not fit");
            };
            let x = (-raster.origin.0) as u32;
            let y = (200 - 15 - raster.origin.1 + 4) as u32;
            raster.pixmap.pixel(x, y).map_or(0, |p| p.alpha())
        };
        assert_eq!(below(0.), 0);
        assert!(below(1.) > 40, "{}", below(1.));
    }

    fn save(name: &str, snapshot: &Snapshot, pose: Pose, scale_factor: f32) {
        let snapshot = &Snapshot {
            scale_factor,
            ..snapshot.clone()
        };
        let started = Instant::now();
        let svg = svg(snapshot);
        let built = started.elapsed();
        let card = (STRIP_W, snapshot.height);
        let twin = parse(&svg).and_then(|t| Twin::new(t, card, scale_factor, meter(snapshot)));
        let Some(twin) = twin else {
            panic!("the twin does not parse");
        };
        let parsed = started.elapsed();
        let grab = (30., 16.);
        let Some(raster) = raster(&twin, grab, pose, scale_factor) else {
            panic!("the raster does not fit");
        };
        let rastered = started.elapsed();
        let (w, h) = (raster.pixmap.width(), raster.pixmap.height());
        let image = image(raster.pixmap.clone());
        let converted = started.elapsed();
        let flat = Pose { lift: 0., ..pose };
        let unshadowed = Instant::now();
        let _ = super::raster(&twin, grab, flat, scale_factor);
        let unshadowed = unshadowed.elapsed();
        println!(
            "{name}: svg {built:?}, parse and flat draw {:?}, raster {:?} ({w}x{h}, {unshadowed:?} without \
             shadow), to BGRA {:?}",
            parsed - built,
            rastered - parsed,
            converted - rastered,
        );
        assert!(image.is_some());
        if let Err(err) = std::fs::write(format!("{OUT}/{name}.svg"), &svg) {
            panic!("{name}.svg: {err}");
        }
        if let Err(err) = raster.pixmap.save_png(format!("{OUT}/{name}.png")) {
            panic!("{name}.png: {err}");
        }
    }

    /// Writes the twin of demo strips next to each other for comparing with docs/outputs.png.
    #[test]
    #[ignore = "writes PNGs to /tmp/opencode/darkfader-lift/twin for a visual check"]
    fn render_twins() {
        if let Err(err) = std::fs::create_dir_all(OUT) {
            panic!("{OUT}: {err}");
        }
        let started = Instant::now();
        LazyLock::force(&FONTS);
        println!("fonts loaded in {:?}", started.elapsed());
        let device = device();
        save("device-rest", &device, pose(1., 0., 0.), 1.);
        let mut like_docs = device.clone();
        let level = Volume::from_db(-13.3);
        like_docs.face.fader.position = Some(level.fader_position());
        like_docs.face.fader.peak = 0.042;
        like_docs.face.knob.balance = Some(0.);
        like_docs.lines.level = Line::new(format!("{} dB", format::db(level)));
        like_docs.lines.percent = Line::new(format::percent(level));
        save("device-like-docs", &like_docs, pose(1., 0., 0.), 1.);
        save("device-rest-2x", &device, pose(1., 0., 0.), 2.);
        save("device-lifted", &device, pose(LIFTED_SCALE, 2.5, 1.), 2.);
        save("stream-lifted", &stream(), pose(LIFTED_SCALE, -6., 1.), 2.);
    }
}

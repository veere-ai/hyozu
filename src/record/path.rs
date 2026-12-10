use crate::core::{Point, Rectangle};
use crate::widget::renderer::geometry::path::lyon_path;
use crate::widget::renderer::geometry::{self, LineCap, LineJoin, Style, fill};

use super::Affine;

/// A filled or stroked outline, in the recording's coordinates.
#[derive(Debug, Clone)]
pub struct Path {
    segments: Vec<Segment>,
    paint: Paint,
}

/// One step of a [`Path`] outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// Starts a new subpath at the point.
    Move(Point),
    /// A straight line to the point.
    Line(Point),
    /// A quadratic Bézier curve.
    Quadratic { control: Point, to: Point },
    /// A cubic Bézier curve.
    Cubic { first: Point, second: Point, to: Point },
    /// Closes the current subpath back to its start.
    Close,
}

/// How a [`Path`] is painted.
#[derive(Debug, Clone)]
pub enum Paint {
    Fill(Fill),
    Stroke(Stroke),
}

/// The interior of a [`Path`], painted with a color or a gradient.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    style: Style,
    rule: fill::Rule,
}

/// The outline of a [`Path`], painted with a color or a gradient.
#[derive(Debug, Clone)]
pub struct Stroke {
    style: Style,
    width: f32,
    cap: LineCap,
    join: LineJoin,
    dash: Vec<f32>,
}

impl Path {
    /// Records `path` drawn through `affine`, the way the screen
    /// tessellates it: the outline moves with the transform, its paint
    /// with the gradient's points.
    pub(super) fn new(path: &geometry::Path, affine: &Affine, paint: Paint) -> Self {
        let point = |p: lyon_path::math::Point| {
            let p = affine.transform_point(p);
            Point::new(p.x, p.y)
        };
        let mut segments = Vec::new();
        for event in path.raw().iter() {
            match event {
                lyon_path::Event::Begin { at } => segments.push(Segment::Move(point(at))),
                lyon_path::Event::Line { to, .. } => segments.push(Segment::Line(point(to))),
                lyon_path::Event::Quadratic { ctrl, to, .. } => segments.push(Segment::Quadratic {
                    control: point(ctrl),
                    to: point(to),
                }),
                lyon_path::Event::Cubic { ctrl1, ctrl2, to, .. } => segments.push(Segment::Cubic {
                    first: point(ctrl1),
                    second: point(ctrl2),
                    to: point(to),
                }),
                lyon_path::Event::End { close: true, .. } => segments.push(Segment::Close),
                lyon_path::Event::End { close: false, .. } => {}
            }
        }
        Self {
            segments,
            paint: paint.moved(affine),
        }
    }

    /// The outline, in drawing order.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// How the outline is painted.
    pub fn paint(&self) -> &Paint {
        &self.paint
    }

    /// The smallest rectangle holding every point of the outline,
    /// control points included.
    pub fn bounds(&self) -> Rectangle {
        let points = self.segments.iter().flat_map(|segment| match *segment {
            Segment::Move(p) | Segment::Line(p) => vec![p],
            Segment::Quadratic { control, to } => vec![control, to],
            Segment::Cubic { first, second, to } => vec![first, second, to],
            Segment::Close => Vec::new(),
        });
        let (min, max) = points.fold(
            (
                Point::new(f32::INFINITY, f32::INFINITY),
                Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
            ),
            |(min, max), p| {
                (
                    Point::new(min.x.min(p.x), min.y.min(p.y)),
                    Point::new(max.x.max(p.x), max.y.max(p.y)),
                )
            },
        );
        if min.x > max.x {
            return Rectangle::default();
        }
        Rectangle::new(min, crate::core::Size::new(max.x - min.x, max.y - min.y))
    }

    /// Moves the path by a renderer transformation applied after the frame
    /// that drew it. The screen scales a stroke's tessellated width with it.
    pub(super) fn transformed(self, affine: &Affine) -> Self {
        let point = |p: Point| {
            let p = affine.transform_point(lyon_path::math::point(p.x, p.y));
            Point::new(p.x, p.y)
        };
        let segments = self
            .segments
            .into_iter()
            .map(|segment| match segment {
                Segment::Move(p) => Segment::Move(point(p)),
                Segment::Line(p) => Segment::Line(point(p)),
                Segment::Quadratic { control, to } => Segment::Quadratic {
                    control: point(control),
                    to: point(to),
                },
                Segment::Cubic { first, second, to } => Segment::Cubic {
                    first: point(first),
                    second: point(second),
                    to: point(to),
                },
                Segment::Close => Segment::Close,
            })
            .collect();
        let paint = match self.paint.moved(affine) {
            Paint::Stroke(stroke) => Paint::Stroke(stroke.scaled(super::scale(affine))),
            fill => fill,
        };
        Self { segments, paint }
    }
}

impl Paint {
    /// Moves a gradient's points as the screen does before shading.
    fn moved(self, affine: &Affine) -> Self {
        match self {
            Paint::Fill(fill) => Paint::Fill(Fill {
                style: moved(fill.style, affine),
                ..fill
            }),
            Paint::Stroke(stroke) => Paint::Stroke(Stroke {
                style: moved(stroke.style, affine),
                ..stroke
            }),
        }
    }
}

impl Fill {
    pub(super) fn new(fill: geometry::Fill) -> Self {
        Self {
            style: fill.style,
            rule: fill.rule,
        }
    }

    /// The color or gradient.
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// Which regions of a self-intersecting outline count as inside.
    pub fn rule(&self) -> fill::Rule {
        self.rule
    }
}

impl Stroke {
    /// Records `stroke` as the screen draws it through `affine`: the
    /// width stays in device pixels while the dash pattern, walked before
    /// the transform, scales with it.
    pub(super) fn new(stroke: geometry::Stroke<'_>, affine: &Affine) -> Self {
        let segments = stroke.line_dash.segments;
        // An odd pattern repeats twice so dashes and gaps alternate, and
        // the walk starts with a dash at `offset`.
        let doubled = if segments.len() % 2 == 1 {
            [segments, segments].concat()
        } else {
            segments.to_vec()
        };
        let start = if doubled.is_empty() {
            0
        } else {
            stroke.line_dash.offset % doubled.len()
        };
        let scale = super::scale(affine);
        let dash = doubled[start..]
            .iter()
            .chain(&doubled[..start])
            .map(|interval| interval * scale)
            .collect();
        Self {
            style: stroke.style,
            width: stroke.width,
            cap: stroke.line_cap,
            join: stroke.line_join,
            dash,
        }
    }

    fn scaled(self, scale: f32) -> Self {
        Self {
            width: self.width * scale,
            dash: self.dash.into_iter().map(|interval| interval * scale).collect(),
            ..self
        }
    }

    /// The color or gradient.
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The line width, in the recording's units.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The shape at the ends of open subpaths.
    pub fn cap(&self) -> LineCap {
        self.cap
    }

    /// The shape at corners.
    pub fn join(&self) -> LineJoin {
        self.join
    }

    /// Alternating dash and gap lengths, starting with a dash; empty for
    /// a solid line. The screen walks the pattern on across subpaths.
    pub fn dash(&self) -> &[f32] {
        &self.dash
    }
}

fn moved(style: Style, affine: &Affine) -> Style {
    use crate::widget::renderer::geometry::Gradient;

    let point = |p: Point| {
        let p = affine.transform_point(lyon_path::math::point(p.x, p.y));
        Point::new(p.x, p.y)
    };
    match style {
        Style::Solid(color) => Style::Solid(color),
        Style::Gradient(Gradient::Linear(mut linear)) => {
            linear.start = point(linear.start);
            linear.end = point(linear.end);
            Style::Gradient(Gradient::Linear(linear))
        }
        Style::Gradient(Gradient::Radial(mut radial)) => {
            let edge = point(Point::new(radial.center.x + radial.radius, radial.center.y));
            radial.center = point(radial.center);
            radial.radius = radial.center.distance(edge);
            Style::Gradient(Gradient::Radial(radial))
        }
        Style::Gradient(Gradient::Conic(mut conic)) => {
            conic.center = point(conic.center);
            Style::Gradient(Gradient::Conic(conic))
        }
    }
}

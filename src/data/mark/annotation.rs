//! Rich annotations for chart data points.
//!
//! # Overview
//!
//! Annotations attach contextual information to specific data points in a chart.
//! They follow the **Subject-Connector-Note** pattern (established by d3-annotation
//! and adopted by Semiotic):
//!
//! - **Subject**: The thing being annotated — a point or a small region around
//!   it. Rendered as a circle, rectangle, crosshair, threshold or invisible
//!   anchor.
//! - **Connector**: A visual link from the subject to the note — a straight line,
//!   elbow, or curve, optionally with an arrowhead or dot at the subject end.
//! - **Note**: The label content — a title, body text, or both, with alignment,
//!   wrapping and an optional background. Positioned relative to the subject
//!   via a pixel offset.
//!
//! # Positioning
//!
//! Annotations are positioned in **data space**, not pixel space. The chart's
//! coordinate system resolves data values to screen positions through each
//! axis's [`crate::scale::Mapping`], so annotations land correctly on log and
//! reversed axes and survive resizing and axis rescaling.
//!
//! ```
//! use hyozu::annotation::{self, Subject};
//!
//! // Annotation at category index 2, value 95.0
//! let peak = hyozu::annotation(2.0, 95.0)
//!     .subject(Subject::circle(8.0))
//!     .note("Peak quarter")
//!     .offset(40.0, -30.0);
//! ```
//!
//! # Targeting
//!
//! Annotations target data in two ways:
//!
//! - **Coordinates**: Explicit `(x, y)` in data space, via [`annotation`].
//! - **Entry**: A datum index within a series of another mark in the same
//!   plotting area (e.g. "bar 3 of series 0 of mark 0"), via [`entry`]. The
//!   annotation reads the rendered position of that datum, so it follows
//!   stacking, grouping and the datum itself when the data changes.
//!
//! An entry target resolves against lines, areas, bars, scatter and tick
//! marks. Targets that don't resolve (an out-of-range index, or a mark
//! without addressable points) draw nothing.
//!
//! # Subjects
//!
//! The subject marks the region of interest:
//!
//! - [`Subject::Point`] — invisible anchor (just positions the connector origin)
//! - [`Subject::Circle`] — highlight circle around a datum
//! - [`Subject::Rect`] — highlight rectangle centered on a datum
//! - [`Subject::Guide`] — a dashed projection from the point to one axis edge
//! - [`Subject::Crosshair`] — horizontal + vertical hairlines through the point
//! - [`Subject::Threshold`] — a short horizontal segment centered on the datum,
//!   scoped to one category band (unlike `Rule` which spans the whole axis)
//!
//! Subjects are rendered in the annotation's color, filled at reduced opacity.
//!
//! # Connectors
//!
//! The connector links the subject to the note. It starts on the subject's
//! edge, not its center:
//!
//! - [`Connector::None`] — note floats without a visible link
//! - [`Connector::Line`] — straight line from subject edge to note
//! - [`Connector::Elbow`] — right-angle bend (horizontal then vertical)
//! - [`Connector::Curve`] — smooth quadratic Bézier
//!
//! The subject end can be styled with [`End::None`], [`End::Arrow`] or
//! [`End::Dot`].
//!
//! # Notes
//!
//! The note is the text content, offset from the subject by `(dx, dy)` in
//! pixels. The offset point is where the connector meets the note; the note
//! box grows away from the subject from there.
//!
//! - `title` — bold heading (optional)
//! - `body` — descriptive text (optional)
//! - [`text_size`](Annotation::text_size) — shared title and body size in logical pixels
//! - `icon` — a vector symbol beside the text, in the title color
//! - `wrap` — maximum text width before wrapping
//! - `align` — text alignment within the note box
//! - `background` — optional background fill with rounded corners
//!
//! A note that would leave the plot area is nudged back inside it, and the
//! connector follows.
//!
//! # Interaction with other marks
//!
//! Annotations render **above** all other marks and their data labels, but
//! below tooltips. An annotation whose target falls outside the visible data
//! range is clipped: it draws nothing. Subjects are clipped to the data
//! rectangle.
//!
//! Annotations do not contribute to axis bounds, palette slots, legends or
//! default axes. If an annotation's target is outside the data range, it won't
//! force the axis to expand.
//!
//! # Composing with Tick marks
//!
//! For the common case of per-datum reference lines (targets, thresholds),
//! prefer the `Tick` mark — it's simpler and data-driven. Use annotations
//! when you need a callout with text, a connector, or a highlight shape.
//!
//! ```
//! use hyozu::annotation::{self, Connector, Subject};
//!
//! // Simple: per-bar target lines → use Tick
//! let targets = hyozu::tick([(0, 80.0), (1, 95.0), (2, 75.0)]);
//!
//! // Rich: callout pointing at bar 1 of the first mark's first series
//! let callout = annotation::entry(0, 0, 1)
//!     .subject(Subject::circle(12.0))
//!     .connector(Connector::Elbow)
//!     .note("Record quarter")
//!     .offset(50.0, -40.0);
//! ```
//!
//! # Future work
//!
//! - Predicate targets (e.g. "the maximum of series 0")
//! - Draggable annotations (interactive repositioning via mouse)
//! - Annotation groups with shared styling
//! - Smart label placement to avoid overlapping annotations
//! - Animation support (annotations appearing/moving on data updates)
mod icon;

pub use crate::record::Segment;

use crate::color::Color;
use crate::data::Datum;
use crate::mark::text::TextAlign;

/// A callout attached to a datum: subject, connector and note.
///
/// Build one with [`annotation`] (data coordinates) or [`entry`] (a datum of
/// another mark), then add it to the chart's marks alongside the data it
/// describes.
#[derive(Debug, Clone)]
pub struct Annotation {
    pub(crate) target: Target,
    pub(crate) subject: Subject,
    pub(crate) connector: Connector,
    pub(crate) end: End,
    pub(crate) note: Note,
    pub(crate) offset: (f32, f32),
    pub(crate) color: Option<Color>,
}

/// What an [`Annotation`] points at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// Explicit data coordinates, mapped through the plot's axes.
    Coordinates(Datum),
    /// A datum of another mark in the same plotting area (primary or
    /// secondary), addressed the way [`crate::Target::Entry`] addresses it.
    Entry {
        /// Index of the mark in its area's marks list.
        mark: usize,
        /// Series within the mark (0 for single-series marks).
        series: usize,
        /// Datum within the series.
        index: usize,
    },
}

/// The highlight drawn at the annotated datum.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Subject {
    /// Invisible anchor. The connector starts at the datum itself.
    #[default]
    Point,
    /// A circle of `radius` pixels around the datum.
    Circle {
        /// Radius in pixels.
        radius: f32,
    },
    /// A `width` × `height` pixel rectangle centered on the datum.
    Rect {
        /// Width in pixels.
        width: f32,
        /// Height in pixels.
        height: f32,
    },
    /// A dashed projection from the datum to the given plot edge.
    /// For example, `Guide(Orientation::Bottom)` points to the x label below.
    Guide(crate::Orientation),
    /// Hairlines through the datum spanning the whole data rectangle.
    Crosshair,
    /// A horizontal segment `span` pixels wide, centered on the datum.
    Threshold {
        /// Width in pixels.
        span: f32,
    },
}

/// The link drawn between the subject and the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Connector {
    /// No visible link.
    None,
    /// A straight line from the subject edge to the note.
    #[default]
    Line,
    /// A right-angle bend: horizontal from the subject, then vertical into
    /// the note.
    Elbow,
    /// A quadratic Bézier that leaves the subject horizontally and arrives
    /// at the note vertically.
    Curve,
}

/// Decoration at the subject end of the connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum End {
    /// Plain line termination.
    #[default]
    None,
    /// An arrowhead pointing at the subject.
    Arrow,
    /// A small filled circle.
    Dot,
}

/// The content of an annotation.
#[derive(Debug, Clone, Default)]
pub(crate) struct Note {
    pub(crate) title: Option<String>,
    pub(crate) body: Option<String>,
    text_size: Option<Size>,
    pub(crate) icon: Option<Box<icon::Icon>>,
    pub(crate) wrap: Option<f32>,
    pub(crate) align: TextAlign,
    pub(crate) background: Option<Color>,
}

#[derive(Debug, Clone, Copy)]
struct Size(f32);

impl Size {
    fn new(value: f32) -> Option<Self> {
        (value.is_finite() && value > 0.0).then_some(Self(value))
    }
}

/// Creates an annotation at data coordinates `(x, y)`.
///
/// # Examples
///
/// ```
/// use hyozu::annotation::Subject;
///
/// let peak = hyozu::annotation(2.0, 95.0)
///     .subject(Subject::circle(8.0))
///     .title("Peak")
///     .note("Best quarter on record");
/// ```
pub fn annotation(x: impl Into<f64>, y: impl Into<f64>) -> Annotation {
    Annotation::new(Target::Coordinates(Datum::new(x.into(), y.into())))
}

/// Creates an annotation targeting datum `index` of `series` within the
/// `mark`-th mark of the same plotting area.
///
/// # Examples
///
/// ```
/// use hyozu::annotation;
///
/// // The fourth bar of the first series of the first mark.
/// let callout = annotation::entry(0, 0, 3).note("Launch");
/// ```
pub fn entry(mark: usize, series: usize, index: usize) -> Annotation {
    Annotation::new(Target::Entry { mark, series, index })
}

impl Subject {
    /// A highlight circle of `radius` pixels.
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// A highlight rectangle of `width` × `height` pixels.
    pub fn rect(width: f32, height: f32) -> Self {
        Self::Rect { width, height }
    }

    /// A horizontal threshold segment `span` pixels wide.
    pub fn threshold(span: f32) -> Self {
        Self::Threshold { span }
    }
}

impl Annotation {
    fn new(target: Target) -> Self {
        Self {
            target,
            subject: Subject::default(),
            connector: Connector::default(),
            end: End::default(),
            note: Note::default(),
            offset: (30.0, -30.0),
            color: None,
        }
    }

    /// Sets the subject drawn at the target.
    pub fn subject(mut self, subject: Subject) -> Self {
        self.subject = subject;
        self
    }

    /// Sets how the subject links to the note.
    pub fn connector(mut self, connector: Connector) -> Self {
        self.connector = connector;
        self
    }

    /// Sets the decoration at the subject end of the connector.
    pub fn end(mut self, end: End) -> Self {
        self.end = end;
        self
    }

    /// Sets the note's body text.
    pub fn note(mut self, body: impl Into<String>) -> Self {
        self.note.body = Some(body.into());
        self
    }

    /// Sets the note's bold title, drawn above the body.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.note.title = Some(title.into());
        self
    }

    /// The heading before wrapping and shaping.
    #[must_use]
    pub fn title_text(&self) -> Option<&str> {
        self.note.title.as_deref()
    }

    /// Sets the bold title and body to the same size in logical pixels.
    /// Nonpositive and nonfinite values leave the current sizes unchanged.
    #[must_use]
    pub fn text_size(mut self, value: f32) -> Self {
        if let Some(size) = Size::new(value) {
            self.note.text_size = Some(size);
        }
        self
    }

    /// The title size in logical pixels, defaulting to 12.
    #[must_use]
    pub fn title_size(&self) -> f32 {
        self.note.text_size.map_or(12.0, |size| size.0)
    }

    /// The body size in logical pixels, defaulting to 11.
    #[must_use]
    pub fn body_size(&self) -> f32 {
        self.note.text_size.map_or(11.0, |size| size.0)
    }

    /// Places a vector symbol to the left of the text, in the title color.
    ///
    /// Start with a move and use up to 128 absolute segments in a 24 × 24
    /// frame, including control points. The frame spans `size` pixels (4–64).
    /// Use `None` for a fill or a width of 0.1–6 frame units for a stroke
    /// with round caps and joins. Invalid input leaves the note without an icon.
    pub fn icon(mut self, segments: Vec<Segment>, stroke: Option<f32>, size: f32) -> Self {
        self.note.icon = icon::Icon::new(segments, stroke, size).map(Box::new);
        self
    }

    /// Wraps note text at `width` pixels.
    pub fn wrap(mut self, width: f32) -> Self {
        self.note.wrap = Some(width);
        self
    }

    /// Aligns note text within the note box. Defaults to center.
    pub fn align(mut self, align: TextAlign) -> Self {
        self.note.align = align;
        self
    }

    /// Fills the note box with `color` behind rounded corners.
    pub fn background(mut self, color: impl Into<Color>) -> Self {
        self.note.background = Some(color.into());
        self
    }

    /// Places the note `(dx, dy)` pixels from the target. Positive `dy`
    /// points down. Defaults to `(30, -30)`: up and to the right.
    pub fn offset(mut self, dx: f32, dy: f32) -> Self {
        self.offset = (dx, dy);
        self
    }

    /// Sets the color of the subject, connector, icon and title. Defaults to the
    /// design's text color. With a filled note, the subject and connector adapt
    /// if this ink has less than 3:1 contrast against the plot.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Returns the highlight drawn at the target.
    pub fn subject_shape(&self) -> Subject {
        self.subject
    }

    /// Returns what this annotation points at.
    pub fn target(&self) -> Target {
        self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_target_keeps_data_values() {
        let a = annotation(2, 95.5);
        assert_eq!(a.target(), Target::Coordinates(Datum::new(2.0, 95.5)));
    }

    #[test]
    fn annotation_text_size_accepts_only_positive_finite_pixels() {
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let note = annotation(0, 0).text_size(invalid);
            assert_eq!((note.title_size(), note.body_size()), (12.0, 11.0));
            let note = note.text_size(23.5).text_size(invalid);
            assert_eq!((note.title_size(), note.body_size()), (23.5, 23.5));
        }
    }

    #[test]
    fn entry_target_addresses_mark_series_and_index() {
        let a = entry(1, 2, 3);
        assert_eq!(a.target(), Target::Entry {
            mark: 1,
            series: 2,
            index: 3
        });
    }
}

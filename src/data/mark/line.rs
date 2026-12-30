pub mod connector;
pub mod group;
pub mod interpolation;
pub mod label;
pub mod marker;
pub mod nulls;

pub use connector::Connector;
pub use group::{Group, UpDown, group};
pub use interpolation::{Interpolation, Step};
pub use nulls::Nulls;

use crate::color::Color;
use crate::data::axis::{self, Axis, Kind, Orientation, Placement};
use crate::data::{Datum, IntoDatums, Mark};

/// Trait for types that can be converted into a Line mark.
/// Used by the `lines!` macro to accept both raw data and Line builders.
pub trait IntoLines {
    fn into_lines(self) -> Mark;
}

impl IntoLines for Line {
    fn into_lines(self) -> Mark {
        Mark::Line(self)
    }
}

impl<T: IntoDatums> IntoLines for T {
    fn into_lines(self) -> Mark {
        Mark::Line(line(self))
    }
}

/// Dash pattern for a line.
///
/// Patterns other than `Solid` are rendered using the underlying iced
/// `Stroke::line_dash` field.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum LineStyle {
    /// Solid, continuous line (default).
    #[default]
    Solid,
    /// Dashed pattern (`[8.0, 4.0]`).
    Dashed,
    /// Dotted pattern (`[1.0, 3.0]` with round caps for a dot look).
    Dotted,
    /// User-provided dash segments (alternating lengths of lines and gaps).
    Custom { segments: Vec<f32> },
}

/// Exactly one reference for the fill under a line.
#[derive(Debug, Clone)]
pub(crate) enum Fill {
    Peer {
        target: String,
        above: Color,
        below: Color,
    },
    Bottom {
        opacity: f32,
        fade: bool,
    },
    Zero {
        above: Option<Color>,
        below: Option<Color>,
        fade: bool,
    },
}

/// Line chart specification.
#[derive(Debug, Clone)]
pub struct Line {
    pub(crate) points: Vec<Datum>,
    pub(crate) color: Option<Color>,
    pub(crate) width: f32,
    /// Data label configuration
    pub(crate) label: Option<label::Label>,
    /// Marker configuration
    pub(crate) marker: Option<marker::Marker>,
    /// Override at samples with a visible label.
    pub(crate) label_marker: Option<marker::Marker>,
    /// Only an untouched line infers anchors from its placed labels.
    pub(crate) mark_labels: bool,
    /// Optional name for this line (used in legends).
    pub(crate) name: Option<String>,
    id: Option<String>,
    pub(crate) fill: Option<Box<Fill>>,
    /// Dash pattern for the line stroke.
    pub(crate) style: LineStyle,
    /// Path shape between points.
    pub(crate) interpolation: Interpolation,
    /// What the path does at a missing value.
    pub(crate) nulls: Nulls,
    /// Excel drop lines from each point to the plot floor.
    pub(crate) drop_lines: Option<Connector>,
    /// High-low lines and up/down bars of the [`Group`] this line leads.
    /// Only [`Group::into_marks`] sets it, from every series in the group.
    pub(crate) group: Option<Box<group::Decorations>>,
}

/// Creates a line chart mark from data points.
///
/// Accepts the same natural data formats as bars:
/// - Point tuples: `[(0, 100), (1, 200)]`
/// - Point arrays: `[[0, 100], [1, 200]]`
/// - Just values (auto-enumerated): `[100, 200, 300]`
///
/// # Examples
///
/// ```
/// use hyozu::line;
///
/// // Explicit points
/// let mark = line([(0.0, 2.0), (1.0, 3.0), (2.0, 4.0)]);
///
/// // Auto-enumerated values
/// let mark = line([2, 3, 4, 3, 2]);
/// ```
pub fn line(data: impl IntoDatums) -> Line {
    Line {
        points: data.into_datums(),
        color: None,
        width: 2.0,
        label: None,
        marker: None,
        label_marker: None,
        mark_labels: true,
        name: None,
        id: None,
        fill: None,
        style: LineStyle::Solid,
        interpolation: Interpolation::Linear,
        nulls: Nulls::Gap,
        drop_lines: None,
        group: None,
    }
}

/// Creates line marks from one or more data series.
///
/// # Examples
///
/// ```
/// use hyozu::{lines, line, data};
///
/// // Multiple series from raw data
/// let chart = data(lines![
///     [1, 2, 3, 4],
///     [2, 4, 3, 5],
/// ]);
///
/// // Multiple series with individual styling
/// let chart = data(lines![
///     line([1, 2, 3, 4]).color(0xFF5733),
///     line([2, 4, 3, 5]).color(0x33C3FF),
/// ]);
/// ```
#[macro_export]
macro_rules! lines {
    // Single line
    ($data:expr) => {
        vec![$crate::mark::line::IntoLines::into_lines($data)]
    };
    // Multiple lines
    ($($x:expr),+ $(,)?) => {
        vec![$($crate::mark::line::IntoLines::into_lines($x)),+]
    };
}

impl Line {
    /// Sets the color for the line.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Sets the line width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Sets the dash pattern for this line.
    pub fn style(mut self, style: LineStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets how the path travels between points.
    ///
    /// ```
    /// use hyozu::line::{self, Interpolation, Step};
    ///
    /// let smooth = line::line([1, 4, 2, 5]).interpolation(Interpolation::Monotone);
    /// let stairs = line::line([1, 4, 2, 5]).interpolation(Step::After);
    /// ```
    pub fn interpolation(mut self, interpolation: impl Into<Interpolation>) -> Self {
        self.interpolation = interpolation.into();
        self
    }

    /// Sets what the path does at a missing (non-finite) value.
    pub fn nulls(mut self, nulls: Nulls) -> Self {
        self.nulls = nulls;
        self
    }

    /// Draws Excel drop lines from each point down to the plot floor.
    pub fn drop_lines(mut self, connector: impl Into<Option<Connector>>) -> Self {
        self.drop_lines = connector.into();
        self
    }

    /// Returns the path interpolation.
    pub fn interpolation_value(&self) -> Interpolation {
        self.interpolation
    }

    /// Returns the missing-value policy.
    pub fn nulls_value(&self) -> Nulls {
        self.nulls
    }

    /// Returns the drop line stroke, if drop lines are drawn.
    pub fn drop_lines_value(&self) -> Option<&Connector> {
        self.drop_lines.as_ref()
    }

    /// Identifies this line for comparisons independently of its legend name.
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Returns the comparison ID, if assigned.
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Shade the space to another straight line on the same axes. Use
    /// `above` where this line's value is higher and `below` where lower.
    /// Both paths must progress monotonically in x. Gaps and hidden
    /// series leave the space empty, as does an absent or ambiguous ID.
    ///
    /// ```
    /// use hyozu::{data, line, lines};
    /// let chart = data(lines![
    ///     line([1, 4, 3]).fill_to("plan", 0x98E5BB, 0xFEC5AB),
    ///     line([3, 2, 5]).with_id("plan"),
    /// ]);
    /// ```
    pub fn fill_to(mut self, target: impl Into<String>, above: impl Into<Color>, below: impl Into<Color>) -> Self {
        self.fill = Some(Box::new(Fill::Peer {
            target: target.into(),
            above: above.into(),
            below: below.into(),
        }));
        self
    }

    /// The target ID and the colors for higher and lower values, respectively.
    pub fn fill_to_value(&self) -> Option<(&str, Color, Color)> {
        match self.fill.as_deref()? {
            Fill::Peer { target, above, below } => Some((target, *above, *below)),
            Fill::Zero { .. } | Fill::Bottom { .. } => None,
        }
    }

    /// Shade a straight line down or up to zero. A missing color leaves
    /// that side clear. With `fade`, the fill is transparent at zero and
    /// reaches its chosen opacity at the corresponding end of the axis.
    /// Logarithmic value axes have no zero and draw no fill.
    /// This replaces any previous fill. Two absent colors clear it.
    ///
    /// ```
    /// use hyozu::{Color, line};
    /// let shortfall = line([3., -1., 2.]).fill_to_zero(None, Some(Color::Danger), true);
    /// ```
    pub fn fill_to_zero(mut self, above: Option<Color>, below: Option<Color>, fade: bool) -> Self {
        self.fill = above.or(below).map(|_| Box::new(Fill::Zero { above, below, fade }));
        self
    }

    /// The positive and negative colors and whether they fade toward zero.
    pub fn fill_to_zero_value(&self) -> Option<(Option<Color>, Option<Color>, bool)> {
        match self.fill.as_deref()? {
            Fill::Zero { above, below, fade } => Some((*above, *below, *fade)),
            Fill::Peer { .. } | Fill::Bottom { .. } => None,
        }
    }

    /// Fade the stroke's own ink to transparent at the bottom of the plot.
    /// The opacity at the top is a fraction of the stroke opacity. The axis
    /// domain is unchanged, including when the line crosses zero.
    /// This replaces any previous fill. Zero or non-finite opacity clears it.
    pub fn set_fade_to_bottom(&mut self, opacity: f32) {
        self.set_bottom(opacity, true);
    }

    /// Fill to the lower plot edge at a constant fraction of the stroke opacity.
    /// Replaces any previous fill. Nonpositive or non-finite opacity clears it.
    pub fn set_fill_to_bottom(&mut self, opacity: f32) {
        self.set_bottom(opacity, false);
    }

    fn set_bottom(&mut self, opacity: f32, fade: bool) {
        self.fill = (opacity.is_finite() && opacity > 0.).then(|| {
            Box::new(Fill::Bottom {
                opacity: opacity.min(1.),
                fade,
            })
        });
    }

    /// The maximum opacity fraction of a fade to the bottom of the plot.
    pub fn fade_to_bottom(&self) -> Option<f32> {
        match self.fill.as_deref()? {
            Fill::Bottom { opacity, fade: true } => Some(*opacity),
            _ => None,
        }
    }

    /// The constant opacity fraction of a solid fill to the lower plot edge.
    pub fn fill_to_bottom(&self) -> Option<f32> {
        match self.fill.as_deref()? {
            Fill::Bottom { opacity, fade: false } => Some(*opacity),
            _ => None,
        }
    }

    /// Sets the name for this line (used in legends).
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Returns the name of this line.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Configure data labels for the line points.
    pub fn data_labels(mut self, label: impl Into<Option<label::Label>>) -> Self {
        self.label = label.into();
        self
    }

    /// Returns a mutable reference to the label configuration.
    pub fn label_mut(&mut self) -> Option<&mut label::Label> {
        self.label.as_mut()
    }

    /// Configure markers for the line points. By default, visible labels
    /// get a circle in the line color where adjacent anchors have room.
    /// An explicit configuration replaces this behavior. Pass `None` to
    /// hide ordinary and inferred markers. An explicit [`Line::label_markers`]
    /// style remains independent.
    ///
    /// # Examples
    ///
    /// ```
    /// use hyozu::line;
    /// use hyozu::line::marker::{Shape, Show};
    ///
    /// // All points with circle markers
    /// let mark = line([1, 2, 3, 4]).markers(Shape::Circle);
    ///
    /// // Only first and last with diamond markers
    /// let mark = line([1, 2, 3, 4]).markers(Shape::Diamond + Show::FirstAndLast);
    /// ```
    pub fn markers(mut self, marker: impl Into<Option<marker::Marker>>) -> Self {
        self.mark_labels = false;
        self.marker = marker.into();
        self
    }

    /// Replace the ordinary marker at each point with a placed data label.
    /// The marker's [`marker::Show`] selects among the original samples.
    /// Only selected samples whose labels were placed get this style.
    /// Pass `None` to restore the behavior of [`Line::markers`].
    ///
    /// ```
    /// use hyozu::line;
    /// use hyozu::line::{label, marker::Marker};
    ///
    /// let series = line([5, 8, 2, 6])
    ///     .markers(Marker::new().size(5.))
    ///     .data_labels(label::Position::Above + label::Show::MinMaxFirst)
    ///     .label_markers(Marker::new().size(10.));
    /// ```
    pub fn label_markers(mut self, marker: impl Into<Option<marker::Marker>>) -> Self {
        self.label_marker = marker.into();
        self
    }

    /// Returns a mutable reference to the marker configuration.
    pub fn marker_mut(&mut self) -> Option<&mut marker::Marker> {
        self.marker.as_mut()
    }

    // === Axis factory methods ===

    /// Creates the appropriate x-axis for a line chart.
    ///
    /// Line charts (when using auto-enumerated data) have index x-axes with:
    /// - `Kind::Index` for proper bounds (integer-aligned, no fractional padding)
    /// - Labels placed on ticks
    /// - Continuous tick style
    pub fn x_axis() -> Axis {
        Axis::new(Orientation::Bottom)
            .with_kind(Kind::Index)
            .labels(Placement::OnTicks)
            .with_ticks(axis::tick::Ticks::continuous())
    }

    /// Creates a time-based x-axis for line charts with timestamp data.
    ///
    /// - `Kind::Time` for timestamp bounds
    /// - Smart label formatting based on scale (HH:MM, Jun 15, Jun 2024, etc.)
    /// - Continuous tick style
    pub fn time_axis() -> Axis {
        Axis::new(Orientation::Bottom)
            .with_kind(Kind::Time)
            .labels(Placement::OnTicks)
            .with_ticks(axis::tick::Ticks::continuous())
    }

    /// Creates the appropriate y-axis for a line chart.
    ///
    /// Line charts have scalar y-axes with:
    /// - `Kind::Scalar` for proper bounds (padding, nice numbers)
    /// - Does NOT anchor at zero (unlike bar charts)
    /// - Continuous tick style
    pub fn y_axis() -> Axis {
        Axis::new(Orientation::Left)
            .with_kind(Kind::Scalar)
            .with_ticks(axis::tick::Ticks::continuous())
    }
}

impl From<Line> for crate::Data {
    fn from(line: Line) -> Self {
        use crate::data::IntoData;
        line.into_data()
    }
}

impl<const N: usize> From<[Line; N]> for crate::Data {
    fn from(lines: [Line; N]) -> Self {
        crate::Data::from(lines.into_iter().map(crate::Mark::Line).collect::<Vec<_>>())
    }
}

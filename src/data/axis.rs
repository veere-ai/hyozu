use crate::color::Color;
use crate::core::{Font, Pixels, font};
use crate::{LineStyle, text};

pub mod breaks;
pub mod label;
mod row;
pub mod tick;

pub use breaks::Break;
pub use label::{Angle, Labels, Placement, TextAlign};
pub use row::Row;
pub use tick::{Alignment, Ticks};

/// Orientation of an axis relative to the data area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Bottom,
    Left,
    Top,
    Right,
}

/// Ordering direction for an axis-like categorical domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Forward,
    Reverse,
}

impl Order {
    pub(crate) fn index(self, len: usize, index: usize) -> usize {
        match self {
            Order::Forward => index,
            Order::Reverse => len.saturating_sub(1).saturating_sub(index),
        }
    }
}

/// Where an axis line sits across the plot.
///
/// [`Crossing::Edge`] draws the axis on its own edge of the plot area (a
/// bottom axis along the bottom). [`Crossing::Value`] draws the line, tick
/// marks and tick labels where the perpendicular axis equals the value, as
/// Excel's "axis crosses at" and Matplotlib's data-positioned spines do: a
/// bottom axis that crosses at `0.0` runs along `y = 0`. A value outside
/// the perpendicular domain pins the axis to the nearer edge. The axis
/// keeps its gutter either way, so moving it doesn't resize the plot.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Crossing {
    /// On the axis's own plot edge.
    #[default]
    Edge,
    /// Where the perpendicular axis takes this data value.
    Value(f64),
}

/// The semantic kind of an axis - determines bounds computation and formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// Continuous numeric values that should fit the data range.
    /// - Bounds: data range + padding, snapped to nice round numbers
    /// - No zero-anchoring (use ScalarAnchored for that)
    /// - Best for: line charts, scatter plots, time series
    #[default]
    Scalar,

    /// Continuous numeric values anchored at zero.
    /// - Bounds: 0 to nice max (for non-negative data)
    /// - Best for: bar charts where bars must start from baseline
    ScalarAnchored,

    /// Discrete categories with no numeric relationship
    /// - Bounds: position ± 0.5 for centering
    /// - No padding beyond centering
    Categorical,

    /// Integer indices or counts (e.g., sample numbers 0, 1, 2, ...)
    /// - Bounds: 0 to ceil(max), integer-aligned
    /// - No fractional padding
    Index,

    /// Unix timestamps (seconds since epoch as f32).
    /// - Bounds: exact data range (no padding for time)
    /// - Ticks snap to nice time intervals (1min, 5min, 15min, 1hr, etc.)
    /// - Best for: time series with actual timestamps
    Time,
}

impl Kind {
    /// Compute normalized axis bounds from a data range.
    ///
    /// This is the primary way to create `Bounds` - it applies kind-appropriate
    /// transformations (padding, nice numbers, zero-anchoring) automatically.
    pub fn bounds(self, data_min: f64, data_max: f64) -> Bounds {
        match self {
            Kind::Scalar => {
                let range = data_max - data_min;
                if range <= 0.0 {
                    return Bounds {
                        min: data_min - 1.0,
                        max: data_max + 1.0,
                    };
                }

                // Add 5% padding
                let padded_min = data_min - range * 0.05;
                let padded_max = data_max + range * 0.05;

                // Snap to nice round numbers
                let padded_range = padded_max - padded_min;
                let step = crate::scale::transform::nice_step(padded_range, 5);
                let mut nice_min = (padded_min / step).floor() * step;
                let nice_max = (padded_max / step).ceil() * step;

                // Don't cross zero if original data didn't
                if data_min >= 0.0 && nice_min < 0.0 {
                    nice_min = 0.0;
                }

                Bounds {
                    min: nice_min,
                    max: nice_max,
                }
            }
            // For losses, zero is the top of the bars. Mirror the positive
            // domain so the step is computed from a positive span.
            Kind::ScalarAnchored if data_max <= 0.0 && data_min < 0.0 => {
                let magnitude = self.bounds(-data_max, -data_min);
                Bounds {
                    min: -magnitude.max,
                    max: 0.0,
                }
            }
            Kind::ScalarAnchored => {
                let range = data_max - data_min;
                if range <= 0.0 {
                    return Bounds {
                        min: 0.0,
                        max: data_max + 1.0,
                    };
                }

                // Add 5% padding on top only
                let padded_max = data_max + range * 0.05;

                // Snap to nice round numbers
                let step = crate::scale::transform::nice_step(padded_max, 5);
                let nice_max = (padded_max / step).ceil() * step;

                // Zero anchor for non-negative, otherwise compute nice min
                let final_min = if data_min >= 0.0 {
                    0.0
                } else {
                    let padded_min = data_min - range * 0.05;
                    (padded_min / step).floor() * step
                };

                Bounds {
                    min: final_min,
                    max: nice_max,
                }
            }
            Kind::Categorical => {
                // ±0.5 centering for categories
                Bounds {
                    min: data_min - 0.5,
                    max: data_max + 0.5,
                }
            }
            Kind::Index => {
                // Integer alignment, start from 0 if near 0
                Bounds {
                    min: data_min.floor().min(0.0),
                    max: data_max.ceil(),
                }
            }
            Kind::Time => {
                // Exact bounds for time - no padding, just the data range
                // Ticks will snap to nice time intervals separately
                Bounds {
                    min: data_min,
                    max: data_max,
                }
            }
        }
    }
}

/// Axis bounds - an opaque type representing the visual range of an axis.
///
/// Create bounds through `Kind::bounds()` which applies appropriate normalization:
/// ```ignore
/// let bounds = Kind::Scalar.bounds(data_min, data_max);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    min: f64,
    max: f64,
}

impl Bounds {
    /// Create exact bounds without normalization.
    /// Use for user-specified explicit bounds that shouldn't be adjusted.
    pub(crate) fn exact(min: f64, max: f64) -> Self {
        Self { min, max }
    }

    /// Get the minimum bound.
    pub fn min(&self) -> f64 {
        self.min
    }

    /// Get the maximum bound.
    pub fn max(&self) -> f64 {
        self.max
    }

    /// Convert to tuple.
    pub fn as_tuple(&self) -> (f64, f64) {
        (self.min, self.max)
    }
}

/// Axis guide that generates tick marks, labels, grid lines, and axis line.
#[derive(Debug, Clone)]
pub struct Axis {
    orientation: Orientation,
    kind: Kind,

    // Tick configuration
    pub(crate) ticks: tick::Ticks,
    pub(crate) labels: label::Labels,
    pub(crate) subtitles: Vec<Option<String>>,
    pub(crate) rows: Vec<Row>,

    // Bounds (if set, override calculated bounds)
    pub(crate) lower_bound: Option<f64>,
    pub(crate) upper_bound: Option<f64>,

    /// Direction of the domain along the axis.
    order: Order,
    /// Where the axis line crosses the perpendicular axis.
    crossing: Crossing,
    /// A range of values the axis leaves out.
    gap: Option<Break>,

    // Display options
    title: Option<String>,
    /// Typography for the title. Unset fields fall back to the tick-label
    /// style, then to [`crate::Design::axis_text`].
    title_style: text::Style,
    show_line: bool,
    /// Tick-mark visibility. `None` follows `show_line` (ticks belong to the
    /// spine, so hiding the line hides them); `Some(_)` overrides for the
    /// rare ticks-without-line or line-without-ticks cases.
    show_ticks: Option<bool>,
    show_labels: bool,
    /// Whether to label the tick where the perpendicular axis crosses this
    /// one at a value. See [`Axis::show_origin_label`].
    show_origin_label: bool,
    show_grid: bool,
    show_minor_grid: bool,

    // Style overrides
    axis_color: Option<Color>,
    label_color: Option<Color>,
    grid_color: Option<Color>,
    minor_grid_color: Option<Color>,
    pub(crate) grid_style: Option<LineStyle>,
    pub(crate) minor_grid_style: Option<LineStyle>,
    /// Typography for tick labels. Any field left unset falls back to
    /// [`crate::Design::axis_text`].
    pub(crate) text: text::Style,
}

impl Axis {
    /// A distribution has one category per entry. Preserve the entry's
    /// position when only some groups have names.
    pub(crate) fn groups<'a>(orientation: Orientation, names: impl Iterator<Item = Option<&'a str>>) -> Self {
        let labels = names
            .enumerate()
            .map(|(index, name)| name.map_or_else(|| index.to_string(), str::to_owned))
            .collect::<Vec<_>>();
        Self::new(orientation)
            .with_kind(Kind::Categorical)
            .labels(Placement::OnTicks)
            .labels(labels)
            .with_ticks(Ticks::categorical())
    }

    /// Hides all visual elements of this axis while preserving its kind
    /// and bounds computation.
    ///
    /// Disables the axis line, labels, ticks, and grid lines so the axis
    /// allocates no space, but the data range is still computed correctly
    /// (e.g. `ScalarAnchored` for bars, `Scalar` for lines).
    pub fn none(mut self) -> Self {
        self.show_line = false;
        self.show_labels = false;
        self.show_grid = false;
        self.show_minor_grid = false;
        self.ticks = tick::Style::None.into();
        self
    }

    /// Create a new axis with the given orientation.
    ///
    /// All styling is optional and will fallback to the design system if not specified.
    pub fn new(orientation: Orientation) -> Self {
        Self {
            orientation,
            kind: Kind::default(),
            ticks: tick::Ticks::default(),
            labels: label::Labels::default(),
            subtitles: Vec::new(),
            rows: Vec::new(),
            lower_bound: None,
            upper_bound: None,
            order: Order::Forward,
            crossing: Crossing::Edge,
            gap: None,
            title: None,
            title_style: text::Style::new(),
            show_line: true,
            show_ticks: None,
            show_labels: true,
            show_origin_label: true,
            show_grid: true,
            show_minor_grid: false,
            axis_color: None,
            label_color: None,
            grid_color: None,
            minor_grid_color: None,
            grid_style: None,
            minor_grid_style: None,
            text: text::Style::new(),
        }
    }

    /// Set the axis kind.
    pub fn with_kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Override the axis orientation (e.g. to flip a default bottom axis to
    /// the top for use as a secondary axis).
    pub fn with_orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Returns the kind of this axis.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Set tick configuration.
    pub fn with_ticks(mut self, ticks: impl Into<tick::Ticks>) -> Self {
        self.ticks = ticks.into();
        self
    }

    /// Set custom labels for this axis.
    ///
    /// An explicit formatter overrides displayed tick text even when category
    /// values are set. Grouped hover retains the full category value as its label.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// // Categorical labels
    /// axis.labels(["Jan", "Feb", "Mar", "Apr", "May", "Jun"])
    ///
    /// // With placement
    /// axis.labels(Placement::BetweenTicks + ["Jan", "Feb", "Mar"])
    ///
    /// // Formatted numeric labels
    /// axis.labels(|v| format!("${:.0}", v))
    /// ```
    pub fn labels(mut self, labels: impl Into<label::Labels>) -> Self {
        let new_labels = labels.into();
        // Merge with existing labels to preserve any previously set properties
        if new_labels.placement.is_some() {
            self.labels.placement = new_labels.placement;
        }
        if new_labels.values.is_some() {
            self.labels.values = new_labels.values;
        }
        if new_labels.format.is_some() {
            self.labels.format = new_labels.format;
        }
        if new_labels.align.is_some() {
            self.labels.align = new_labels.align;
        }
        if new_labels.angle.is_some() {
            self.labels.angle = new_labels.angle;
        }
        self
    }

    /// Add a quieter second line to each category or named position.
    ///
    /// Use the original category order even on reversed or thinned axes.
    /// Missing, empty, and `None` entries leave a single line. When space
    /// runs out the axis drops the secondary lines together before fitting
    /// the primary labels.
    pub fn label_subtitles(mut self, subtitles: impl IntoIterator<Item = Option<String>>) -> Self {
        self.subtitles = subtitles.into_iter().collect();
        self
    }

    /// Rotates tick labels by `angle` degrees, counterclockwise-positive.
    ///
    /// `45.0` gives the familiar slanted category labels that rise toward
    /// their tick; `-45.0` slants them the other way and `90.0` stands them
    /// upright. Angles clamp to `[-90, 90]` (see [`label::Angle`]). Applies
    /// to horizontal (bottom/top) axes; the guide reserves the rotated
    /// label's bounding box, so the axis grows to fit. Rotated labels
    /// aren't ellipsized or wrapped.
    pub fn label_angle(mut self, angle: impl Into<label::Angle>) -> Self {
        self.labels.angle = Some(angle.into());
        self
    }

    /// Reverses the axis so the domain maximum sits at the origin end: a
    /// reversed y-axis grows downward (depth, rank), a reversed x-axis grows
    /// leftward. Works for numeric, log, time and categorical axes; marks,
    /// gridlines and ticks all follow.
    pub fn reverse(self) -> Self {
        self.with_order(Order::Reverse)
    }

    /// Sets the axis direction explicitly.
    pub fn with_order(mut self, order: Order) -> Self {
        self.order = order;
        self
    }

    /// Returns the axis direction.
    pub fn order(&self) -> Order {
        self.order
    }

    /// Draws the axis where the perpendicular axis equals `value`, e.g.
    /// `x_axis(|a| a.crosses_at(0.0))` runs the x-axis along `y = 0`.
    /// See [`Crossing`].
    pub fn crosses_at(self, value: f64) -> Self {
        self.with_crossing(Crossing::Value(value))
    }

    /// Sets where the axis crosses the perpendicular axis.
    pub fn with_crossing(mut self, crossing: Crossing) -> Self {
        self.crossing = crossing;
        self
    }

    /// Returns where the axis crosses the perpendicular axis.
    pub fn crossing(&self) -> Crossing {
        self.crossing
    }

    /// Breaks the axis to leave out the values between `from` and `to`:
    /// both sides keep one scale and the range closes up into a narrow
    /// gap, marked with slashes on the spine. Marks are cut at the gap.
    /// An empty or non-finite range leaves the axis whole. Numeric axes on
    /// the bottom and left honor it; see [`Break`].
    pub fn broken(mut self, from: f64, to: f64) -> Self {
        self.gap = Break::new(from, to);
        self
    }

    /// Returns the range the axis leaves out, if it's broken. Categorical
    /// axes have nothing to leave out.
    pub fn get_break(&self) -> Option<Break> {
        self.gap.filter(|_| self.kind != Kind::Categorical)
    }

    /// Set label format function (deprecated - use labels() instead).
    pub fn with_label_format(mut self, format: fn(f64) -> String) -> Self {
        // Convert to Labels format for backward compatibility
        use std::sync::Arc;
        self.labels.format = Some(Arc::new(format));
        self
    }

    /// Set the overflow strategy for labels that exceed their column width.
    /// Defaults to [`label::Overflow::Ellipsize`]. Pass [`label::Overflow::Wrap`]
    /// to wrap at word boundaries on horizontal axes and on vertical category
    /// axes with enough height per row.
    pub fn label_overflow(mut self, overflow: label::Overflow) -> Self {
        self.labels.overflow = overflow;
        self
    }

    /// Apply explicit endpoints first, then round only the automatic ones.
    /// Single panels and shared facets both supply their observed range here.
    pub(crate) fn range_bounds(&self, data_min: f64, data_max: f64, nice: bool) -> Bounds {
        match (self.lower_bound, self.upper_bound) {
            (Some(lower), Some(upper)) => Bounds::exact(lower, upper),
            (lower, upper) => {
                let min = lower.unwrap_or(data_min);
                let max = upper.unwrap_or(data_max);
                if !nice {
                    return Bounds::exact(min, max);
                }

                let kind = match (self.kind(), upper) {
                    // A negative ceiling excludes the zero anchor. A flat
                    // zero with a fixed ceiling can only expand downward.
                    (Kind::ScalarAnchored, Some(ceiling)) if ceiling < 0.0 || ceiling == 0.0 && min == 0.0 => {
                        Kind::Scalar
                    }
                    (kind, _) => kind,
                };
                let auto = kind.bounds(min, max);
                Bounds::exact(lower.unwrap_or(auto.min()), upper.unwrap_or(auto.max()))
            }
        }
    }

    /// Set bounds for this axis.
    ///
    /// Pass `None` to auto-scale that bound from data.
    pub fn with_bounds(mut self, lower: impl Into<Option<f64>>, upper: impl Into<Option<f64>>) -> Self {
        self.lower_bound = lower.into();
        self.upper_bound = upper.into();
        self
    }

    /// Set the axis line color (overrides design system).
    pub fn with_axis_color(mut self, color: impl Into<Color>) -> Self {
        self.axis_color = Some(color.into());
        self
    }

    /// Set the label text color (overrides design system).
    pub fn with_label_color(mut self, color: impl Into<Color>) -> Self {
        self.label_color = Some(color.into());
        self
    }

    /// Set the grid line color (overrides design system).
    pub fn with_grid_color(mut self, color: impl Into<Color>) -> Self {
        self.grid_color = Some(color.into());
        self
    }

    /// Set the minor grid line color (overrides design system).
    pub fn with_minor_grid(mut self, color: impl Into<Color>) -> Self {
        self.minor_grid_color = Some(color.into());
        self
    }

    /// Override the design's major gridline dash pattern on this axis.
    pub fn with_grid_style(mut self, style: LineStyle) -> Self {
        self.grid_style = Some(style);
        self
    }

    /// Override the design's minor gridline dash pattern on this axis.
    pub fn with_minor_grid_style(mut self, style: LineStyle) -> Self {
        self.minor_grid_style = Some(style);
        self
    }

    /// Override the full text style for tick labels.
    ///
    /// Any field left unset on `style` falls back to
    /// [`crate::Design::axis_text`].
    pub fn with_text(mut self, style: text::Style) -> Self {
        self.text = style;
        self
    }

    /// Set the font family for tick labels (overrides design system).
    ///
    /// Accepts anything convertible to a [`Font`], so `"Inter"` and
    /// `Font::MONOSPACE` both work.
    pub fn with_font(mut self, font: impl Into<Font>) -> Self {
        self.text.family = Some(font.into());
        self
    }

    /// Set the tick label size (overrides design system).
    pub fn with_label_size(mut self, size: impl Into<Pixels>) -> Self {
        self.text.size = Some(size.into());
        self
    }

    /// Set the tick label font weight (e.g. `font::Weight::Bold`).
    pub fn with_label_weight(mut self, weight: font::Weight) -> Self {
        self.text.weight = Some(weight);
        self
    }

    /// Make tick labels italic.
    pub fn with_label_italic(mut self) -> Self {
        self.text.style = Some(font::Style::Italic);
        self
    }

    /// Check if grid is enabled.
    pub fn has_grid(&self) -> bool {
        self.show_grid
    }

    /// Show or hide the axis line.
    ///
    /// Tick marks follow the line by default (see [`show_ticks`](Self::show_ticks)),
    /// so hiding the line also hides its ticks unless they were set explicitly.
    pub fn show_line(mut self, show: bool) -> Self {
        self.show_line = show;
        self
    }

    /// Show or hide the tick marks (the short strokes on the spine).
    ///
    /// By default tick marks follow the axis line — a hidden line hides its
    /// ticks too, since an orphaned tick stub reads as a glitch. Call this to
    /// override: `show_ticks(false)` keeps the line but drops the ticks, and
    /// `show_ticks(true)` draws ticks even with the line hidden.
    pub fn show_ticks(mut self, show: bool) -> Self {
        self.show_ticks = Some(show);
        self
    }

    /// Show or hide tick labels.
    pub fn show_labels(mut self, show: bool) -> Self {
        self.show_labels = show;
        self
    }

    /// Show or hide the tick label where the perpendicular axis crosses
    /// this one at a value ([`Crossing::Value`]).
    ///
    /// Two axes that cross at the origin both label `0` there, on top of
    /// each other and of the other axis's line. Hiding one keeps a single
    /// origin label: `y_axis(|a| a.crosses_at(0.0).show_origin_label(false))`.
    /// The tick mark and gridline stay. Has no effect while the
    /// perpendicular axis sits on its edge.
    pub fn show_origin_label(mut self, show: bool) -> Self {
        self.show_origin_label = show;
        self
    }

    /// Returns whether the tick label at the perpendicular axis's crossing
    /// is shown.
    pub fn shows_origin_label(&self) -> bool {
        self.show_origin_label
    }

    /// Show or hide grid lines.
    pub fn show_grid(mut self, show: bool) -> Self {
        self.show_grid = show;
        self
    }

    /// Show or hide minor grid lines (subdivisions between major ticks).
    pub fn show_minor_grid(mut self, show: bool) -> Self {
        self.show_minor_grid = show;
        self
    }

    /// Sets the axis title, drawn beyond the tick labels on the axis's
    /// outer edge. Left and right titles turn to read bottom to top. The
    /// guide reserves room for the title, and a title longer than its axis
    /// is shortened with an ellipsis.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Overrides the title's typography. Fields left unset fall back to the
    /// tick-label style (see [`with_text`](Self::with_text)), then to
    /// [`crate::Design::axis_text`].
    pub fn title_style(mut self, style: text::Style) -> Self {
        self.title_style = style;
        self
    }

    /// Returns the axis title, if one is set.
    pub fn get_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Returns the title's resolved style overrides: its own, then the
    /// tick labels'.
    pub(crate) fn resolved_title_style(&self) -> text::Style {
        self.title_style.or(&self.labels.text.or(&self.text))
    }

    /// Check if tick marks are enabled.
    pub(crate) fn has_ticks(&self) -> bool {
        self.ticks.style != tick::Style::None
    }

    /// Check if tick labels are enabled.
    pub(crate) fn has_labels(&self) -> bool {
        self.show_labels
    }

    /// Returns the text style override for tick labels.
    pub(crate) fn text(&self) -> &text::Style {
        &self.text
    }

    /// Get the axis color, if specified.
    pub(crate) fn axis_color(&self) -> Option<Color> {
        self.axis_color
    }

    /// Get the label color, if specified.
    pub(crate) fn label_color(&self) -> Option<Color> {
        self.label_color
    }

    /// Returns the label placement (on ticks or between ticks).
    pub fn placement(&self) -> Option<Placement> {
        self.labels.placement
    }

    /// Returns the orientation of this axis.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Returns whether this axis is categorical.
    pub fn is_categorical(&self) -> bool {
        self.kind == Kind::Categorical
    }

    /// Fixed category captions with their optional second lines, in data order.
    /// Generated numeric ticks do not appear here.
    pub fn category_labels(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.labels
            .values
            .iter()
            .flatten()
            .enumerate()
            .map(|(index, text)| (text.as_str(), self.subtitles.get(index).and_then(Option::as_deref)))
    }

    /// Returns whether labels are shown.
    pub fn shows_labels(&self) -> bool {
        self.show_labels
    }

    /// Returns whether the axis line is shown.
    pub fn shows_line(&self) -> bool {
        self.show_line
    }

    /// Returns whether tick marks are drawn: the explicit `show_ticks`
    /// override if set, otherwise following the line, and always gated by a
    /// non-`None` tick style.
    pub fn shows_ticks(&self) -> bool {
        self.show_ticks.unwrap_or(self.show_line) && self.has_ticks()
    }

    /// Returns whether grid lines are shown.
    pub fn shows_grid(&self) -> bool {
        self.show_grid
    }

    /// Returns whether minor grid lines are shown.
    pub fn shows_minor_grid(&self) -> bool {
        self.show_minor_grid
    }

    /// Get the grid color override, if any.
    pub(crate) fn grid_color(&self) -> Option<Color> {
        self.grid_color
    }

    /// Get the minor grid color override, if any.
    pub(crate) fn minor_grid_color(&self) -> Option<Color> {
        self.minor_grid_color
    }

    /// Returns a mutable reference to the tick configuration.
    pub fn ticks_mut(&mut self) -> &mut tick::Ticks {
        &mut self.ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_sets_reverse_order() {
        let axis = Axis::new(Orientation::Left);
        assert_eq!(axis.order(), Order::Forward);
        assert_eq!(axis.reverse().order(), Order::Reverse);
    }

    #[test]
    fn crosses_at_records_value() {
        let axis = Axis::new(Orientation::Bottom);
        assert_eq!(axis.crossing(), Crossing::Edge);
        assert_eq!(axis.crosses_at(0.0).crossing(), Crossing::Value(0.0));
    }

    #[test]
    fn label_angle_survives_later_label_merges() {
        let axis = Axis::new(Orientation::Bottom).label_angle(45.0).labels(["a", "b"]);
        assert_eq!(axis.labels.angle, Some(Angle::degrees(45.0)));
        let axis = axis.label_subtitles([Some("first".to_owned())]);
        assert!(axis.category_labels().eq([("a", Some("first")), ("b", None)]));
    }
}

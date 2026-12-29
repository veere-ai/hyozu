use crate::color::Color;
use crate::data::axis::{self, Axis, Kind, Orientation};
use crate::data::mark::line::{label, marker};
use crate::data::{Datum, IntoDatums, legend};
use crate::encoding::{self, Encoding, channel};
use crate::feature;

pub use marker::Marker;

/// How each [`Datum`]'s `(x, y)` coordinate is interpreted by the renderer.
///
/// `Cartesian` (the default) routes points through the chart's primary
/// axes plane: `x` and `y` are values on whatever scales the axes carry.
///
/// `Geo` interprets `(x, y)` as `(longitude, latitude)` in degrees and
/// projects through the chart's geo plane (configured via
/// [`crate::Data::geo`] / [`crate::Data::geo_data`]). When no geo data
/// is configured, points project to the plot-area origin — the renderer
/// gates draw on `state.geo_plane.is_some()` so a misconfigured chart
/// shows no points rather than a NaN.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordKind {
    #[default]
    Cartesian,
    Geo,
}

/// How coincident circle markers divide their shared disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Overlap {
    /// Equal sectors per mark, clockwise from three o'clock.
    Equal,
    /// Sectors proportional to row counts, clockwise from twelve o'clock.
    Proportional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    Packed,
    Jitter,
    Spread,
}

#[derive(Debug, Clone)]
pub(super) struct Strip {
    names: Vec<String>,
    subtitles: Vec<Option<String>>,
    horizontal: bool,
    placement: Placement,
    keys: Vec<usize>,
    colors: Vec<Option<Color>>,
    summaries: Vec<Option<(f64, String)>>,
    summary_color: Option<Color>,
}

/// XY scatter chart specification.
///
/// Plots points on a two-dimensional coordinate system without connecting lines.
#[derive(Debug, Clone)]
pub struct Xy {
    pub(crate) points: Vec<Datum>,
    pub(super) strip: Option<Strip>,
    pub(crate) color: Option<Color>,
    pub(crate) marker: marker::Marker,
    pub(super) custom_marker: bool,
    pub(crate) overlap: Option<Overlap>,
    /// Visible Cartesian y-value labels, independent of geographic tooltip text.
    pub(super) label: Option<label::Label>,
    /// Optional name for this scatter series (used in legends).
    pub(crate) name: Option<String>,
    /// Optional size-channel encoding: binds each point's marker diameter to
    /// a closure over its datum. See [`crate::encoding::size_by`]. When set,
    /// the renderer uses the resolved per-point diameter instead of
    /// `marker.size`. This turns the scatter into a bubble chart.
    pub(crate) size_by: Option<Encoding<channel::Size>>,
    /// How `(x, y)` coordinates are interpreted. See [`CoordKind`].
    pub(crate) coord_kind: CoordKind,
    /// Marker fill opacity multiplier (0.0 = fully transparent, 1.0 =
    /// opaque). Multiplies the resolved fill color's alpha channel at
    /// draw time; defaults to `1.0` so cartesian scatter is unchanged.
    pub(crate) opacity: f32,
    pub(crate) spherical: bool,
    /// Optional per-point labels surfaced by the hover tooltip and (in
    /// the future) per-point text overlays. Either empty (no labels) or
    /// aligned 1:1 with [`Self::points`]. Populated by
    /// [`crate::bubble_map`] from each `MapPoint::label`; cartesian Xy
    /// charts leave it empty.
    pub(crate) labels: Vec<Option<String>>,
    /// Optional per-point values surfaced by the hover tooltip in place
    /// of `Datum.y`. Either empty (use `Datum.y`) or aligned 1:1 with
    /// [`Self::points`]. Populated by [`crate::bubble_map`] from each
    /// `MapPoint::value` so geo bubbles report their original magnitude
    /// instead of latitude.
    pub(crate) tooltip_values: Vec<Option<f64>>,
    /// Optional source-formatted values aligned with geographic bubble hits.
    pub(crate) details: Vec<Option<String>>,
    /// Optional per-point feature ids used by geographic point marks.
    /// Either empty (non-addressable points) or aligned 1:1 with
    /// [`Self::points`]. Populated by [`crate::bubble_map`] from each
    /// `MapPoint::id` so map clicks can emit the same
    /// [`crate::target::Target::Feature`] shape as choropleths.
    pub(crate) feature_ids: Vec<Option<feature::Id>>,
    pub(crate) entry_targets: bool,
    /// Size-key legend placement for [`Self::size_by`]. `None` (the
    /// default) draws no size key.
    pub(crate) size_legend: Option<legend::Config>,
    /// Title shown above the size key.
    pub(crate) size_legend_title: Option<String>,
}

/// Creates an XY scatter chart from point data.
///
/// # Examples
///
/// ```
/// use hyozu::xy;
///
/// // From tuples
/// let chart = xy([(1.0, 2.0), (3.0, 4.0), (5.0, 1.0)]);
///
/// // From auto-enumerated values
/// let chart = xy([10, 20, 15, 25]);
/// ```
pub fn xy(data: impl IntoDatums) -> Xy {
    Xy {
        points: data.into_datums(),
        strip: None,
        color: None,
        marker: marker::Marker::default(),
        custom_marker: false,
        overlap: None,
        label: None,
        name: None,
        size_by: None,
        coord_kind: CoordKind::Cartesian,
        opacity: 1.0,
        spherical: false,
        labels: Vec::new(),
        tooltip_values: Vec::new(),
        details: Vec::new(),
        feature_ids: Vec::new(),
        entry_targets: false,
        size_legend: None,
        size_legend_title: None,
    }
}

impl Xy {
    /// Share one marker at each exact data coordinate. Participating marks
    /// on the same axes with the same mode and base diameter take one sector
    /// each, in chart order. Each row keeps its original hover and click target.
    /// Strips, non-circles, geographic and size-encoded marks are unaffected.
    /// Pass `None` to restore ordinary overpainting (the default).
    ///
    /// ```
    /// use hyozu::{mark::xy::Overlap, xy};
    /// let a = xy([(110., 13.), (110., 13.)]).split_overlap(Overlap::Proportional);
    /// let b = xy([(110., 13.)]).split_overlap(Overlap::Proportional);
    /// let chart = hyozu::Data::from(vec![a.into(), b.into()]);
    /// ```
    pub fn split_overlap(mut self, mode: impl Into<Option<Overlap>>) -> Self {
        self.overlap = mode.into();
        self
    }

    /// The requested sector weighting for coincident markers, if enabled.
    pub fn overlap(&self) -> Option<Overlap> {
        self.overlap
    }

    /// Plot observations in named strips. Each x is a zero-based category
    /// index. Close observations spread sideways at layout time, leaving the
    /// original y values and point indices intact. Use the same category
    /// list on every strip series sharing an axis. Strip markers default
    /// to a diameter of 9 pixels. A supplied marker keeps its own size.
    ///
    /// ```
    /// let samples = hyozu::xy([(0., 3.), (0., 3.), (1., 5.)]).strip(["East", "West"]);
    /// ```
    pub fn strip(mut self, categories: impl IntoIterator<Item = impl Into<String>>) -> Self {
        if !self.custom_marker {
            self.marker.size = 9.;
        }
        self.strip = Some(Strip {
            names: categories.into_iter().map(Into::into).collect(),
            subtitles: Vec::new(),
            horizontal: false,
            placement: Placement::Packed,
            keys: Vec::new(),
            colors: Vec::new(),
            summaries: Vec::new(),
            summary_color: None,
        });
        self.coord_kind = CoordKind::Cartesian;
        self
    }

    /// Names in category order for a strip plot.
    pub fn strip_categories(&self) -> Option<&[String]> {
        self.strip.as_ref().map(|strip| strip.names.as_slice())
    }

    /// Use deterministic jitter along the category axis of a [strip](Self::strip).
    /// The measured value and source index stay unchanged.
    pub fn strip_jitter(mut self, enabled: bool) -> Self {
        if let Some(strip) = &mut self.strip {
            if enabled {
                strip.placement = Placement::Jitter;
            } else if strip.placement == Placement::Jitter {
                strip.placement = Placement::Packed;
            }
        }
        self
    }

    /// Whether the strip uses jitter instead of packing nearby observations.
    pub fn is_strip_jittered(&self) -> bool {
        self.strip
            .as_ref()
            .is_some_and(|strip| strip.placement == Placement::Jitter)
    }

    /// Swarm observations around the center of a [strip](Self::strip).
    /// Keep measured values fixed and leave a small gap where space permits.
    /// Enabling spread replaces jitter, and vice versa.
    pub fn strip_spread(mut self, enabled: bool) -> Self {
        if let Some(strip) = &mut self.strip {
            if enabled {
                strip.placement = Placement::Spread;
            } else if strip.placement == Placement::Spread {
                strip.placement = Placement::Packed;
            }
        }
        self
    }

    /// Whether the strip forms a swarm around the category center.
    pub fn is_strip_spread(&self) -> bool {
        self.strip
            .as_ref()
            .is_some_and(|strip| strip.placement == Placement::Spread)
    }

    /// Assign stable keys in point order after [strip](Self::strip) so each
    /// observation keeps its jitter offset when other rows are filtered out.
    pub fn strip_keys(mut self, keys: impl IntoIterator<Item = usize>) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.keys = keys.into_iter().take(self.points.len()).collect();
        }
        self
    }

    /// The point's jitter key, falling back to its index when omitted.
    pub fn strip_key(&self, index: usize) -> usize {
        self.strip
            .as_ref()
            .and_then(|s| s.keys.get(index))
            .copied()
            .unwrap_or(index)
    }

    /// Add secondary category labels after [`strip`](Self::strip), in the
    /// same order as the names. The lines follow the categories when
    /// [`horizontal`](Self::horizontal) swaps the axes.
    pub fn strip_subtitles(mut self, subtitles: impl IntoIterator<Item = Option<String>>) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.subtitles = subtitles.into_iter().take(strip.names.len()).collect();
        }
        self
    }

    /// The secondary line for a zero-based strip category, if supplied.
    pub fn strip_subtitle(&self, index: usize) -> Option<&str> {
        self.strip.as_ref()?.subtitles.get(index)?.as_deref()
    }

    /// Set marker fills by category after [`strip`](Self::strip). A missing
    /// or `None` entry keeps the marker or series color. Stroke and size
    /// remain independent of category.
    pub fn strip_colors(mut self, colors: impl IntoIterator<Item = Option<Color>>) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.colors = colors.into_iter().take(strip.names.len()).collect();
        }
        self
    }

    /// The explicit color for a zero-based strip category, if supplied.
    pub fn strip_color(&self, index: usize) -> Option<Color> {
        *self.strip.as_ref()?.colors.get(index)?
    }

    /// Draw one summary tick per category after [`strip`](Self::strip).
    /// The value is in data units. Supply its formatted label or an empty
    /// string for a tick alone. Missing and non-finite entries are skipped.
    ///
    /// ```
    /// let rows = hyozu::xy([(0., 1.), (0., 3.), (1., 7.)])
    ///     .strip(["East", "West"])
    ///     .strip_summaries([Some((2., "2 kg".into())), None])
    ///     .horizontal();
    /// ```
    pub fn strip_summaries(mut self, summaries: impl IntoIterator<Item = Option<(f64, String)>>) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.summaries = summaries
                .into_iter()
                .take(strip.names.len())
                .map(|entry| entry.filter(|(value, _)| value.is_finite()))
                .collect();
        }
        self
    }

    /// The summary value and formatted caption for a zero-based strip category.
    pub fn strip_summary(&self, index: usize) -> Option<(f64, &str)> {
        let (value, caption) = self.summaries().get(index)?.as_ref()?;
        Some((*value, caption))
    }

    /// Override the design's summary stroke after [`strip`](Self::strip).
    /// Keeps the caption and point colors independent.
    pub fn strip_summary_color(mut self, color: impl Into<Color>) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.summary_color = Some(color.into());
        }
        self
    }

    pub(crate) fn summary_color(&self) -> Option<Color> {
        self.strip.as_ref()?.summary_color
    }

    pub(crate) fn summaries(&self) -> &[Option<(f64, String)>] {
        self.strip.as_ref().map_or(&[], |strip| &strip.summaries)
    }

    pub(crate) fn point_color(&self, point: &Datum) -> Option<Color> {
        self.strip_color(point.x as usize).or(self.marker.color).or(self.color)
    }

    /// Lay out a [strip](Self::strip) in rows, first category at the top.
    /// Inputs remain `(category index, value)`. Close points spread vertically
    /// at their exact measured x position. Other scatter plots are unchanged.
    ///
    /// ```
    /// let rows = hyozu::xy([(0., 5.), (1., 12.)]).strip(["East", "West"]).horizontal();
    /// ```
    pub fn horizontal(mut self) -> Self {
        if let Some(strip) = &mut self.strip {
            strip.horizontal = true;
        }
        self
    }

    /// Whether the category axis runs down the side of the plot.
    pub fn is_horizontal_strip(&self) -> bool {
        self.strip.as_ref().is_some_and(|strip| strip.horizontal)
    }

    pub(crate) fn axes(&self) -> (Axis, Axis) {
        let Some(strip) = &self.strip else {
            return (Self::x_axis(), Self::y_axis());
        };
        let names = strip.names.iter().map(|name| Some(name.as_str()));
        let orientation = if strip.horizontal {
            Orientation::Left
        } else {
            Orientation::Bottom
        };
        let categories = Axis::groups(orientation, names).label_subtitles(strip.subtitles.iter().cloned());
        if strip.horizontal {
            (Self::x_axis(), categories.reverse())
        } else {
            (categories, Self::y_axis())
        }
    }

    /// Convert logical data to physical axis order for projection and bounds.
    pub(crate) fn coordinates(&self, point: Datum) -> Datum {
        if let Some(strip) = &self.strip {
            if point.x.fract() != 0. || point.x < 0. || point.x >= strip.names.len() as f64 {
                return Datum::new(f64::NAN, f64::NAN);
            }
            if strip.horizontal {
                return Datum::new(point.y, point.x);
            }
        }
        point
    }

    /// Out-of-range indices leave a gap at their source row.
    pub(crate) fn observations(&self) -> impl Iterator<Item = Datum> {
        self.points.iter().map(|&point| self.coordinates(point))
    }

    /// Include empty edge categories in the bounds without adding observations.
    pub(crate) fn extent(&self) -> impl Iterator<Item = Datum> {
        let edges = self.strip_categories().and_then(|names| names.len().checked_sub(1));
        self.observations().chain(
            edges
                .into_iter()
                .flat_map(|last| [0., last as f64])
                .map(|i| self.coordinates(Datum::new(i, f64::NAN))),
        )
    }

    /// Shade circular points as spheres. Data coordinates and encoded diameter
    /// use the same scales as a flat bubble chart.
    pub fn spherical(mut self, enabled: bool) -> Self {
        self.spherical = enabled;
        self
    }

    /// Sets the color for the scatter points.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Sets the marker shape and configuration.
    pub fn markers(mut self, marker: impl Into<marker::Marker>) -> Self {
        self.set_marker(marker.into());
        self
    }

    /// Label Cartesian points by y value. Missing coordinates retain their
    /// original indices but never produce a label. Pass `None` to clear.
    pub fn data_labels(mut self, label: impl Into<Option<label::Label>>) -> Self {
        self.label = label.into();
        self
    }

    /// Visible point label settings. Geographic marks use their map overlays.
    pub fn data_label(&self) -> Option<&label::Label> {
        match self.coord_kind {
            CoordKind::Cartesian => self.label.as_ref(),
            CoordKind::Geo => None,
        }
    }

    /// Encode the size channel: compute each point's marker diameter from
    /// its datum via the given [`Encoding`]. Replaces any previous encoding.
    ///
    /// Turns an XY scatter into a bubble chart. Resolved diameters fall back
    /// to `marker.size` for any point where the encoding returns `None`
    /// (typically a non-finite input).
    ///
    /// # Example
    ///
    /// ```
    /// use hyozu::{encoding, xy};
    ///
    /// let chart = xy([(1.0, 10.0), (2.0, 40.0), (3.0, 25.0)])
    ///     .size_by(encoding::size_by(|_, d| d.y).range(4.0..=24.0));
    /// ```
    pub fn size_by(mut self, encoding: Encoding<channel::Size>) -> Self {
        self.size_by = Some(encoding);
        self
    }

    /// Configures a size key for the [`Self::size_by`] encoding: a row
    /// (horizontal) or column (vertical) of circles at round values, each
    /// drawn at the diameter a point with that value gets.
    ///
    /// Pass a [`legend::Config`] to place it, or `None` to remove it. No
    /// key draws without a size encoding.
    ///
    /// # Example
    ///
    /// ```
    /// use hyozu::{encoding, legend, xy};
    ///
    /// let bubbles = xy([(1.0, 10.0), (2.0, 40.0), (3.0, 25.0)])
    ///     .size_by(encoding::size_by(|_, d| d.y).range(4.0..=24.0))
    ///     .size_legend(legend::Config::right())
    ///     .size_legend_title("Orders");
    /// ```
    pub fn size_legend(mut self, legend: impl Into<Option<legend::Config>>) -> Self {
        self.size_legend = legend.into();
        self
    }

    /// Sets the title shown above the size key.
    pub fn size_legend_title(mut self, title: impl Into<String>) -> Self {
        self.size_legend_title = Some(title.into());
        self
    }

    /// Returns the size-key legend configuration, if any.
    pub fn size_legend_config(&self) -> Option<&legend::Config> {
        self.size_legend.as_ref()
    }

    /// Returns the size-key title, if any.
    pub fn size_legend_title_value(&self) -> Option<&str> {
        self.size_legend_title.as_deref()
    }

    /// The size encoding's mapping over this mark's points, which the
    /// marks and the size key share. `None` without a size encoding or
    /// without a finite value to infer its domain from.
    pub(crate) fn diameters(&self) -> Option<encoding::Diameters> {
        self.size_by.as_ref()?.diameters(&self.points)
    }

    /// The widest circle the size encoding can draw, in pixels.
    pub(crate) fn largest_diameter(&self) -> Option<f32> {
        self.size_by.as_ref().map(Encoding::largest_diameter)
    }

    /// Sets `(x, y)` interpretation to `(longitude, latitude)`. Renders
    /// via the chart's geo plane (configured via [`crate::Data::geo`]).
    /// When no geo data is configured, points project to the plot-area
    /// origin `(0, 0)` — the renderer is gated on `state.geo_plane`, so
    /// a misconfigured chart shows no points rather than a NaN.
    ///
    /// Pairs with [`Xy::size_by`] for bubble-sized geographic scatter.
    pub fn on_geo(mut self) -> Self {
        if self.strip.is_some() && !self.custom_marker {
            self.marker.size = marker::DEFAULT_SIZE;
        }
        self.strip = None;
        self.coord_kind = CoordKind::Geo;
        self
    }

    /// Enable [entry](crate::Target::Entry) clicks and linked point hover
    /// on geographic markers without a [feature id](crate::MapPoint::id).
    /// The index is the original position in this mark, even for repeated
    /// names or coordinates. Cartesian markers always use entry targets.
    pub fn entry_targets(mut self, enabled: bool) -> Self {
        self.entry_targets = enabled;
        self
    }

    pub(crate) fn targets_entry(&self, index: usize) -> bool {
        self.coord_kind == CoordKind::Cartesian || (self.entry_targets && self.feature_id_at(index).is_none())
    }

    /// Sets the marker fill opacity (a multiplier on the resolved fill
    /// color's alpha channel; `0.0` = fully transparent, `1.0` = opaque).
    /// Inputs outside `[0.0, 1.0]` are clamped at draw time.
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity = o;
        self
    }

    /// Resolve the marker diameters in pixels, in source order. The size
    /// encoding reads each point once, including when it infers the domain.
    /// Pass `self.marker().size` to match the renderer on missing values and
    /// marks without a size encoding.
    pub fn resolved_sizes(&self, fallback: f32) -> Vec<f32> {
        match &self.size_by {
            Some(encoding) => encoding
                .resolve_size(&self.points)
                .into_iter()
                .map(|size| size.unwrap_or(fallback))
                .collect(),
            None => vec![fallback; self.points.len()],
        }
    }

    /// Resolve a single marker diameter, using `fallback` for missing points
    /// or sizes. For multiple points use [Self::resolved_sizes] to avoid
    /// recomputing the encoding for each index.
    pub fn resolved_size_at(&self, i: usize, fallback: f32) -> f32 {
        if let Some(enc) = &self.size_by
            && let Some(Some(s)) = enc.resolve_size(&self.points).get(i).copied()
        {
            s
        } else {
            fallback
        }
    }

    /// Sets the name for this scatter series (used in legends).
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    // === Property setters (in-place) ===

    /// Sets the series color in place.
    pub fn set_color(&mut self, color: Option<Color>) {
        self.color = color;
    }

    /// Replaces the marker configuration.
    pub fn set_marker(&mut self, marker: marker::Marker) {
        self.custom_marker = true;
        self.marker = marker;
    }

    /// Sets the marker shape in place.
    pub fn set_marker_shape(&mut self, shape: marker::Shape) {
        self.marker.set_shape(shape);
    }

    /// Sets the marker show mode in place.
    pub fn set_marker_show(&mut self, show: marker::Show) {
        self.marker.set_show(show);
    }

    /// Sets the marker size in place.
    pub fn set_marker_size(&mut self, size: f32) {
        self.custom_marker = true;
        self.marker.set_size(size);
    }

    /// Sets the marker fill color in place. `None` falls back to the series color.
    pub fn set_marker_color(&mut self, color: Option<Color>) {
        self.marker.set_color(color);
    }

    /// Sets the marker stroke color in place. `None` removes the outline.
    pub fn set_marker_stroke(&mut self, stroke: Option<Color>) {
        self.marker.set_stroke(stroke);
    }

    /// Sets the marker stroke width in place.
    pub fn set_marker_stroke_width(&mut self, width: f32) {
        self.marker.set_stroke_width(width);
    }

    /// Returns a mutable reference to the marker configuration.
    pub fn marker_mut(&mut self) -> &mut marker::Marker {
        self.custom_marker = true;
        &mut self.marker
    }

    // === Property getters ===

    /// Returns the name of this scatter series.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Returns the series color, if any.
    pub fn color_value(&self) -> Option<&Color> {
        self.color.as_ref()
    }

    /// Returns a reference to the marker configuration.
    pub fn marker(&self) -> &marker::Marker {
        &self.marker
    }

    /// Returns the points.
    pub fn points(&self) -> &[Datum] {
        &self.points
    }

    /// Returns the feature id for a point, if this XY mark carries
    /// addressable geographic points.
    pub fn feature_id_at(&self, index: usize) -> Option<&feature::Id> {
        self.feature_ids.get(index).and_then(Option::as_ref)
    }

    /// Creates the appropriate x-axis for a scatter chart (scalar).
    pub fn x_axis() -> Axis {
        Axis::new(Orientation::Bottom)
            .with_kind(Kind::Scalar)
            .labels(axis::Placement::OnTicks)
            .with_ticks(axis::tick::Ticks::continuous())
    }

    /// Creates the appropriate y-axis for a scatter chart (scalar).
    pub fn y_axis() -> Axis {
        Axis::new(Orientation::Left)
            .with_kind(Kind::Scalar)
            .with_ticks(axis::tick::Ticks::continuous())
    }
}

impl From<Xy> for crate::Data {
    fn from(xy: Xy) -> Self {
        use crate::data::IntoData;
        xy.into_data()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xy_defaults_to_cartesian() {
        let mark = xy([(1.0, 2.0)]);
        assert_eq!(mark.coord_kind, CoordKind::Cartesian);
    }

    #[test]
    fn strip_defaults_preserve_authored_markers_and_source_keys() {
        let plain = xy([(0., 2.), (0., 3.)]);
        let strip = plain.clone().strip(["A"]).strip_jitter(true).strip_keys([22]);
        assert!(strip.is_strip_jittered());
        let spread = strip.clone().strip_spread(true).strip_jitter(false);
        assert!(spread.is_strip_spread() && !spread.is_strip_jittered());
        assert!(!spread.strip_jitter(true).is_strip_spread());
        assert_eq!((strip.strip_key(0), strip.strip_key(1)), (22, 1));
        assert_eq!(strip.marker().size, 9.);
        assert_eq!(strip.radius(9.), 5.5);
        assert_eq!(strip.clone().on_geo().marker().size, plain.marker().size);
        let explicit = Marker::new().size(7.).stroke(0x112233).stroke_width(1.);
        for series in [
            plain.markers(explicit.clone()).strip(["A"]),
            strip.markers(explicit.clone()),
        ] {
            assert_eq!(series.marker(), &explicit);
            assert_eq!(series.radius(7.), 4.);
        }
    }

    #[test]
    fn on_geo_flips_coord_kind() {
        let mark = xy([(1.0, 2.0)]).on_geo();
        assert_eq!(mark.coord_kind, CoordKind::Geo);
    }

    #[test]
    fn resolved_sizes_keep_indices_and_fallbacks() {
        let mark = xy([(0., 1.), (1., f64::NAN), (2., 9.)]).on_geo();
        assert_eq!(mark.resolved_sizes(5.), [5.; 3]);
        let mark = mark.size_by(encoding::size_by(|_, d| d.y).range(3.0..=10.0));
        assert_eq!(mark.resolved_sizes(5.), [3., 5., 10.]);
    }

    #[test]
    fn opacity_defaults_to_one() {
        let mark = xy([(1.0, 2.0)]);
        assert_eq!(mark.opacity, 1.0);
    }

    #[test]
    fn opacity_setter_writes_through() {
        let mark = xy([(1.0, 2.0)]).opacity(0.5);
        assert_eq!(mark.opacity, 0.5);
    }
}

mod stack;

use super::{Domain, Insets, to_pixel};
use crate::animation;
use crate::chart::labels;
use crate::core::layout::Limits;
use crate::core::text::{self, paragraph};
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size};
use crate::data::Datum;
use crate::mark::bar::label::Position;
use crate::mark::bar::{Direction, Layout};
use crate::widget::canvas::{Frame, Path};
use crate::widget::renderer::geometry;

const INNER: crate::core::Color = crate::core::Color {
    a: 0.5,
    ..crate::core::Color::BLACK
};
const OUTER: crate::core::Color = crate::core::Color {
    a: 0.6,
    ..crate::core::Color::WHITE
};

/// Trace the filled rectangle for selected or linked bars, including floating steps.
pub(super) fn outline<R: geometry::Renderer>(
    frame: &mut Frame<R>,
    rect: &Rectangle,
    corners: crate::core::border::Radius,
    horizontal: bool,
    (far, near): (bool, bool),
) {
    use crate::widget::canvas::Stroke;

    // A zero-length mark still has a real value position. Keep its tick
    // within the bar's own lane, including on a floating waterfall step.
    if rect.width == 0. || rect.height == 0. {
        let center = rect.center();
        let half = if horizontal {
            crate::core::Vector::new(0., (rect.height * 0.5).min(6.))
        } else {
            crate::core::Vector::new((rect.width * 0.5).min(6.), 0.)
        };
        if half != crate::core::Vector::ZERO {
            let tick = Path::line(center - half, center + half);
            frame.stroke(&tick, Stroke::default().with_color(OUTER).with_width(3.));
            frame.stroke(&tick, Stroke::default().with_color(INNER).with_width(1.5));
        }
        return;
    }
    let outer = Rectangle {
        x: rect.x - 1.0,
        y: rect.y - 1.0,
        width: rect.width + 2.0,
        height: rect.height + 2.0,
    };
    for (bounds, color) in [(&outer, OUTER), (rect, INNER)] {
        let path = Path::new(|b| push_bar_path(b, bounds, corners, horizontal, far, near));
        frame.stroke(&path, Stroke::default().with_color(color).with_width(1.0));
    }
}

/// Builds a rectangle path with selectively rounded ends.
///
/// The flags name screen edges, so negative values and reversed axes can
/// round the opposite tip using the same per-corner radii. A bar on an
/// exposed track can round both ends. Shared stack edges stay square.
fn push_bar_path(
    builder: &mut crate::widget::canvas::path::Builder,
    rect: &Rectangle,
    corners: crate::core::border::Radius,
    is_horizontal: bool,
    round_top_or_right: bool,
    round_bottom_or_left: bool,
) {
    let w = rect.width;
    let h = rect.height;
    // NaN is the gap convention: a non-finite coordinate or dimension means
    // "missing value, draw nothing." Without this guard, NaN slips past the
    // `<=` comparison (NaN compares false) and into the lyon tessellator.
    if !rect.x.is_finite() || !rect.y.is_finite() || !w.is_finite() || !h.is_finite() {
        return;
    }
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let cap = (w.min(h)) * 0.5;

    // Mirror the top or right pair when the bar grows down or left.
    let (mut r_tl, mut r_tr, mut r_br, mut r_bl) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    if is_horizontal {
        if round_top_or_right {
            r_tr = corners.top_right;
            r_br = corners.bottom_right;
        }
        if round_bottom_or_left {
            r_tl = corners.top_right;
            r_bl = corners.bottom_right;
        }
    } else {
        if round_top_or_right {
            r_tl = corners.top_left;
            r_tr = corners.top_right;
        }
        if round_bottom_or_left {
            r_bl = corners.top_left;
            r_br = corners.top_right;
        }
    }
    let r_tl = r_tl.clamp(0.0, cap);
    let r_tr = r_tr.clamp(0.0, cap);
    let r_br = r_br.clamp(0.0, cap);
    let r_bl = r_bl.clamp(0.0, cap);

    if r_tl <= 0.0 && r_tr <= 0.0 && r_br <= 0.0 && r_bl <= 0.0 {
        builder.rectangle(Point::new(rect.x, rect.y), Size::new(w, h));
        return;
    }

    // General rounded rectangle, clockwise from just past TL on the top
    // edge. `arc_to(corner, edge_point, radius)` matches the tangent form
    // used elsewhere; a zero-radius corner skips its arc, so the preceding
    // `line_to` lands square on the corner.
    let x = rect.x;
    let y = rect.y;
    let tl = Point::new(x, y);
    let tr = Point::new(x + w, y);
    let br = Point::new(x + w, y + h);
    let bl = Point::new(x, y + h);

    builder.move_to(Point::new(x + r_tl, y));
    builder.line_to(Point::new(tr.x - r_tr, tr.y));
    if r_tr > 0.0 {
        builder.arc_to(tr, Point::new(tr.x, tr.y + r_tr), r_tr);
    }
    builder.line_to(Point::new(br.x, br.y - r_br));
    if r_br > 0.0 {
        builder.arc_to(br, Point::new(br.x - r_br, br.y), r_br);
    }
    builder.line_to(Point::new(bl.x + r_bl, bl.y));
    if r_bl > 0.0 {
        builder.arc_to(bl, Point::new(bl.x, bl.y - r_bl), r_bl);
    }
    builder.line_to(Point::new(tl.x, tl.y + r_tl));
    if r_tl > 0.0 {
        builder.arc_to(tl, Point::new(tl.x + r_tl, tl.y), r_tl);
    }
    builder.close();
}

impl crate::mark::bar::Direction {
    pub(crate) fn end_radius(self, corners: crate::core::border::Radius) -> f32 {
        match self {
            Self::Horizontal => corners.top_right.max(corners.bottom_right),
            Self::Vertical => corners.top_left.max(corners.top_right),
        }
    }
}

/// State for Bars - stores positioned bar rectangles
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Position of the zero baseline for signed stack ends.
    zero: Point,
    /// Pixel rectangles for each series, outer vec is series, inner vec is bars
    pub series_rects: Vec<Vec<Rectangle>>,
    /// Data-label paragraphs, shaped once in `layout` and rendered in `draw`
    /// via [`crate::core::text::Renderer::fill_paragraph`]. Keyed the same as
    /// `series_rects` (outer: series, inner: bar index) so the draw pass can
    /// index a bar's label directly. Shaping the text in `layout` keeps `draw`
    /// O(1) per label and gives the inset measure a real `min_bounds()` to
    /// query instead of a character-width estimate.
    pub labels: Vec<Vec<paragraph::Plain<P>>>,
    /// Pixel rectangles for each label, outer vec is series, inner vec is bars
    pub label_rects: Vec<Vec<Option<Rectangle>>>,
    /// Includes the gap from the value axis and the fill padding.
    column: f32,
    pub(crate) column_clipped: bool,
    /// A fixed value above a passing stroke needs its own surface under the glyphs.
    pub(super) crossed: std::collections::HashSet<(usize, usize)>,
    /// Theme-independent fill encoding plans, one per series. `None` for
    /// series with no `color_by` encoding. Computed in `layout` so the
    /// encoding's expensive walk (extractor calls, distinct-key indexing)
    /// only runs when the data changes, not on every repaint.
    pub series_fill_plans: Vec<Option<crate::encoding::FillPlan>>,
    /// Bar rectangles from the most recent layout before the current one,
    /// captured by [`crate::chart::Chart::diff`] when data changes so the
    /// next sweep can interpolate from previous bounds to current bounds.
    /// Empty on a fresh mount, in which case the animation collapses to a
    /// baseline-anchored grow-in.
    pub previous_series_rects: Vec<Vec<Rectangle>>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
    /// The plot area's pixel rectangle (layout-relative, matching
    /// `series_rects`) captured at layout time. The track rail spans this
    /// extent along the value axis behind each bar.
    pub plot_bounds: Rectangle,
}

/// A Bars series that renders vertical bar charts.
///
/// Like Guide and Title, this is widget-like but doesn't implement Widget.
pub struct Bars<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    pub(crate) data: &'a crate::bar::Bars,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out geometry.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Bars<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    /// Create a new Bars borrowing data
    pub fn new(data: &'a crate::bar::Bars) -> Self {
        Self {
            data,
            animate: true,
            _marker: std::marker::PhantomData,
        }
    }

    /// Sets whether the mount/data-change sweep should run. Wired by
    /// [`super::PlotArea::with_animate`] from [`crate::Data::animate`].
    pub(crate) fn set_animate(&mut self, animate: bool) {
        self.animate = animate;
    }

    /// Returns the initial tree state for this Bars
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                zero: Point::ORIGIN,
                series_rects: Vec::new(),
                labels: Vec::new(),
                label_rects: Vec::new(),
                column: 0.,
                column_clipped: false,
                crossed: Default::default(),
                series_fill_plans: Vec::new(),
                previous_series_rects: Vec::new(),
                tick: animation::Tick::new(),
                plot_bounds: Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                },
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Bars state
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    /// Reserve the shaped label's extent beyond the signed tip. Negative
    /// values need space on the left or bottom, positive values on the
    /// right or top. A short bar can promote an inside label to outside.
    pub(super) fn min_insets(
        &self,
        state: &State<Renderer::Paragraph>,
        plot_size: Size,
        x_bounds: (f64, f64),
        y_bounds: (f64, f64),
    ) -> Insets {
        let mut insets = Insets::default();
        let is_horizontal = self.data.direction == Direction::Horizontal;

        // Which axis bounds drive the bar end? For horizontal bars, the bar
        // length is plotted along x (from x_min); for vertical, along y.
        let (min_v, max_v) = if is_horizontal { x_bounds } else { y_bounds };
        let range = max_v - min_v;
        if range <= 0.0 {
            return insets;
        }

        let extent = if is_horizontal {
            plot_size.width
        } else {
            plot_size.height
        };
        let pad = 4.0_f32;

        for (series_idx, series) in self.data.series.iter().enumerate() {
            let Some(label_config) = &series.label else {
                continue;
            };
            if label_config.inside_only
                || label_config.position == Position::Column
                || label_config.contained(self.data.layout).is_some()
            {
                continue;
            }
            let is_above = label_config.position == Position::Above;

            let Some(labels) = state.labels.get(series_idx) else {
                continue;
            };

            for (bar_idx, point) in series.points.iter().enumerate() {
                // point.y carries the bar length in both orientations
                let value = point.y;
                let negative = value < 0.;
                // Measure from the opposite edge towards this value's tip.
                let distance = if negative { max_v - value } else { value - min_v };
                let v = (distance / range) as f32;
                if !v.is_finite() || v <= 0.0 {
                    continue;
                }

                let Some(label) = labels.get(bar_idx).filter(|p| !p.content().is_empty()) else {
                    continue;
                };
                let bounds = label.min_bounds();
                if bounds.width <= 0.0 {
                    continue;
                }
                // Measure along the value axis and include the label padding.
                let label_extent_along_value_axis = if is_horizontal {
                    bounds.width + 6.0
                } else {
                    bounds.height + 4.0
                };

                // For inside positions, only reserve inset space when the
                // label won't fit inside its bar (it will be promoted to
                // Above at draw time).
                if !is_above {
                    let bar_value_pixels = (value.abs() / range) as f32 * extent;
                    if label_extent_along_value_axis <= bar_value_pixels {
                        continue;
                    }
                }

                let required = extent - (extent - pad - label_extent_along_value_axis) / v;
                let required = required.max(0.0);

                let edge = match (is_horizontal, negative) {
                    (true, true) => &mut insets.left,
                    (true, false) => &mut insets.right,
                    (false, true) => &mut insets.bottom,
                    (false, false) => &mut insets.top,
                };
                *edge = edge.max(required);
            }
        }

        // Leave at least as much width for the bars as for the values.
        if insets.left + insets.right + 2. * state.column <= plot_size.width {
            insets.right += state.column;
        }
        insets
    }

    /// Layout the bars - calculates bar positions and sizes
    pub fn layout(
        &self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &Limits,
        domain: &Domain,
        rect: Rectangle,
        design: Option<&dyn crate::design::Design>,
    ) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();

        state.crossed.clear();
        state.column_clipped = false;
        // Determine number of bins (positions) - use max points across all series
        let num_bins = self.data.series.iter().map(|s| s.points.len()).max().unwrap_or(0);

        if num_bins == 0 {
            state.series_rects.clear();
            state.label_rects.clear();
            state.series_fill_plans.clear();
            return;
        }

        let bar_length = self.data.size.get();
        let spacing_prop = self.data.spacing.get();
        let num_series = self.data.series.len();

        match self.data.direction {
            Direction::Horizontal => {
                self.layout_horizontal(state, domain, rect, num_bins, num_series, bar_length, spacing_prop);
            }
            Direction::Vertical => {
                self.layout_vertical(state, domain, rect, num_bins, num_series, bar_length, spacing_prop);
            }
        }

        // Capture the plot extent so the draw pass can span the track rail
        // across the full value axis behind each bar.
        state.plot_bounds = rect;
        state.zero = to_pixel(domain, rect, Datum::new(0., 0.));

        // Compute label rects for hit-testing
        let edge = limits.max.width;
        state.column_clipped =
            state.column > 0. && (rect.width < state.column || rect.x + rect.width + state.column > edge + 0.01);
        state.label_rects = self.compute_label_rects(state, design, edge);
        // Font sizes can vary by point. Check the actual occupied rows, not
        // the bar thickness, which can be small even in an airy chart.
        if state.column > 0. && !state.column_clipped {
            let mut rows = Vec::new();
            for (series, labels) in self.data.series.iter().zip(&state.label_rects) {
                if series.label.as_ref().is_some_and(|l| l.position == Position::Column) {
                    rows.extend(labels.iter().flatten().copied());
                }
            }
            rows.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
            if rows.windows(2).any(|pair| pair[0].y + pair[0].height > pair[1].y) {
                state.column_clipped = true;
                for (series, labels) in self.data.series.iter().zip(&mut state.label_rects) {
                    if series.label.as_ref().is_some_and(|l| l.position == Position::Column) {
                        labels.fill(None);
                    }
                }
            }
        }

        // The data-label paragraphs are shaped once in the measurement pass
        // (`PlotArea::shape_labels`, which `min_insets` then measures); this
        // final pass reuses them, so it must not reshape here.

        // Pre-plan fill encodings, one per series. The plan is theme-free
        // and stable across repaints — only re-runs when layout invalidates
        // (data change, resize). Materialization to actual colors happens
        // in `draw` once the theme seed is available.
        state.series_fill_plans = self
            .data
            .series
            .iter()
            .map(|s| s.color_by.as_ref().map(|enc| enc.plan_fill(&s.points)))
            .collect();

        // Bars take no space - they're rendered within the plane
    }

    fn layout_stacked(&self, domain: &Domain, rect: Rectangle, thickness: f32) -> Vec<Vec<Rectangle>> {
        let mut stacks: Vec<_> = self
            .data
            .series
            .iter()
            .map(|s| Vec::with_capacity(s.points.len()))
            .collect();
        self.data.visit_segments(|index, base, tip| {
            let start = to_pixel(domain, rect, base);
            let end = to_pixel(domain, rect, tip);
            stacks[index].push(match self.data.direction {
                Direction::Vertical => Rectangle {
                    x: start.x - thickness / 2.0,
                    y: start.y.min(end.y),
                    width: thickness,
                    height: (end.y - start.y).abs(),
                },
                Direction::Horizontal => Rectangle {
                    x: start.x.min(end.x),
                    y: start.y - thickness / 2.0,
                    width: (end.x - start.x).abs(),
                    height: thickness,
                },
            });
        });
        stacks
    }

    /// Layout bars vertically (default) - bars grow upward from baseline.
    #[allow(clippy::too_many_arguments)]
    fn layout_vertical(
        &self,
        state: &mut State<Renderer::Paragraph>,
        domain: &Domain,
        rect: Rectangle,
        num_bins: usize,
        num_series: usize,
        bar_length: f32,
        spacing_prop: f32,
    ) {
        // Calculate zero line position
        let zero_y = to_pixel(domain, rect, Datum::ORIGIN).y;

        match self.data.layout {
            Layout::Grouped => {
                // Total width for all bins (categories)
                let total_width = rect.width;
                let bin_width = total_width / num_bins as f32;

                // Within each bin, calculate bar width based on:
                // - bar_length: proportion of bin width to use for bars
                // - spacing: spacing between bars as proportion of bar width
                // Total bar units: N bars + spacing * (N - 1) gaps
                let total_bar_units = num_series as f32 + spacing_prop * (num_series as f32 - 1.0);
                let bar_width = if total_bar_units > 0.0 {
                    (bin_width * bar_length) / total_bar_units
                } else {
                    bin_width * bar_length
                };
                let spacing_px = bar_width * spacing_prop;

                // Calculate rectangles for each series
                state.series_rects = self
                    .data
                    .series
                    .iter()
                    .enumerate()
                    .map(|(series_idx, series)| {
                        let visual_series_idx = self.data.visual_series_index(series_idx);
                        series
                            .points
                            .iter()
                            .map(|point| {
                                let pixel_point = to_pixel(domain, rect, *point);
                                let bar_height = (zero_y - pixel_point.y).abs();

                                // Use plane to transform data coordinate to pixel
                                // For grouped layout, position bars within the group with spacing
                                let bar_center_x = to_pixel(domain, rect, Datum::x(point.x)).x;
                                let total_group_width = bin_width * bar_length;
                                let group_start = bar_center_x - total_group_width / 2.0;
                                let x = group_start + visual_series_idx as f32 * (bar_width + spacing_px);

                                Rectangle {
                                    x,
                                    y: pixel_point.y.min(zero_y),
                                    width: bar_width,
                                    height: bar_height,
                                }
                            })
                            .collect()
                    })
                    .collect();
            }
            Layout::Stacked => {
                let width = rect.width / num_bins as f32 * bar_length;
                state.series_rects = self.layout_stacked(domain, rect, width);
            }
            Layout::Overlaid => {
                // For overlaid: same position for all series (spacing has no effect)
                let total_width = rect.width;
                let bin_width = total_width / num_bins as f32;
                let bar_width = bin_width * bar_length;

                state.series_rects = self
                    .data
                    .series
                    .iter()
                    .map(|series| {
                        series
                            .points
                            .iter()
                            .map(|point| {
                                let pixel_point = to_pixel(domain, rect, *point);
                                let bar_height = (zero_y - pixel_point.y).abs();

                                // Use plane to transform data coordinate to pixel
                                let bar_center_x = to_pixel(domain, rect, Datum::x(point.x)).x;
                                let x = bar_center_x - bar_width / 2.0;

                                Rectangle {
                                    x,
                                    y: pixel_point.y.min(zero_y),
                                    width: bar_width,
                                    height: bar_height,
                                }
                            })
                            .collect()
                    })
                    .collect();
            }
        }
    }

    /// Layout bars horizontally - bars grow rightward from baseline.
    #[allow(clippy::too_many_arguments)]
    fn layout_horizontal(
        &self,
        state: &mut State<Renderer::Paragraph>,
        domain: &Domain,
        rect: Rectangle,
        num_bins: usize,
        num_series: usize,
        bar_length: f32,
        spacing_prop: f32,
    ) {
        // Calculate zero line position (x where value = 0)
        let zero_x = to_pixel(domain, rect, Datum::ORIGIN).x;

        match self.data.layout {
            Layout::Grouped => {
                let total_height = rect.height;
                let bin_height = total_height / num_bins as f32;

                let total_bar_units = num_series as f32 + spacing_prop * (num_series as f32 - 1.0);
                let bar_height = if total_bar_units > 0.0 {
                    (bin_height * bar_length) / total_bar_units
                } else {
                    bin_height * bar_length
                };
                let spacing_px = bar_height * spacing_prop;

                state.series_rects = self
                    .data
                    .series
                    .iter()
                    .enumerate()
                    .map(|(series_idx, series)| {
                        let visual_series_idx = self.data.visual_series_index(series_idx);
                        series
                            .points
                            .iter()
                            .map(|point| {
                                // point.x = category index, point.y = value
                                let value_x = to_pixel(domain, rect, Datum::new(point.y, 0.0)).x;
                                let bar_width = (value_x - zero_x).abs();
                                let x = value_x.min(zero_x);

                                // Position category along y-axis
                                let bar_center_y = to_pixel(domain, rect, Datum::new(0.0, point.x)).y;
                                let total_group_height = bin_height * bar_length;
                                let group_start = bar_center_y - total_group_height / 2.0;
                                let y = group_start + visual_series_idx as f32 * (bar_height + spacing_px);

                                Rectangle {
                                    x,
                                    y,
                                    width: bar_width,
                                    height: bar_height,
                                }
                            })
                            .collect()
                    })
                    .collect();
            }
            Layout::Stacked => {
                let height = rect.height / num_bins as f32 * bar_length;
                state.series_rects = self.layout_stacked(domain, rect, height);
            }
            Layout::Overlaid => {
                let total_height = rect.height;
                let bin_height = total_height / num_bins as f32;
                let bar_height = bin_height * bar_length;

                state.series_rects = self
                    .data
                    .series
                    .iter()
                    .map(|series| {
                        series
                            .points
                            .iter()
                            .map(|point| {
                                let value_x = to_pixel(domain, rect, Datum::new(point.y, 0.0)).x;
                                let bar_width = (value_x - zero_x).abs();
                                let x = value_x.min(zero_x);

                                let bar_center_y = to_pixel(domain, rect, Datum::new(0.0, point.x)).y;
                                let y = bar_center_y - bar_height / 2.0;

                                Rectangle {
                                    x,
                                    y,
                                    width: bar_width,
                                    height: bar_height,
                                }
                            })
                            .collect()
                    })
                    .collect();
            }
        }
    }

    /// Computes label bounding rectangles for hit-testing.
    fn compute_label_rects(
        &self,
        state: &State<Renderer::Paragraph>,
        design: Option<&dyn crate::design::Design>,
        edge: f32,
    ) -> Vec<Vec<Option<Rectangle>>> {
        let is_horizontal = self.data.direction == crate::mark::bar::Direction::Horizontal;

        let default_size = design
            .and_then(|d| d.data_label_text().size)
            .map(|p| p.0)
            .unwrap_or(12.0);

        // For equal-width stacks, narrow digits should not imply emphasis.
        // Reuse the shaped counts. Authored formats and point labels fit independently.
        let count = |series: &crate::mark::bar::Series, index: usize, label: &paragraph::Plain<Renderer::Paragraph>| {
            use crate::core::text::Paragraph;

            let value = series.points[index].y;
            (value > 0. && value.fract() == 0. && series.point_label(index).is_none()).then(|| {
                (
                    label.raw().font(),
                    label.raw().size().0.to_bits(),
                    label.content().len(),
                )
            })
        };
        let mut widths = std::collections::HashMap::new();
        if !is_horizontal && self.data.layout == crate::mark::bar::Layout::Stacked {
            for (series, labels) in self.data.series.iter().zip(&state.labels) {
                if !series.label.as_ref().is_some_and(|l| l.inside_only && !l.custom_format) {
                    continue;
                }
                for (index, label) in labels.iter().enumerate() {
                    if !label.content().is_empty()
                        && let Some(key) = count(series, index, label)
                    {
                        let width = widths.entry(key).or_insert(0_f32);
                        *width = width.max(label.min_width());
                    }
                }
            }
        }

        self.data
            .series
            .iter()
            .zip(state.series_rects.iter())
            .enumerate()
            .map(|(series_idx, (series, rects))| {
                let Some(label_config) = &series.label else {
                    return rects.iter().map(|_| None).collect();
                };

                let label_size = label_config.text.size.map(|p| p.0).unwrap_or(default_size);
                let contained = label_config.contained(self.data.layout);

                rects
                    .iter()
                    .zip(series.points.iter())
                    .enumerate()
                    .map(|(bar_idx, (rect, point))| {
                        let label = state.labels.get(series_idx)?.get(bar_idx)?;
                        if label.content().is_empty() {
                            return None;
                        }

                        // Resolve per-point size override
                        let size = series
                            .point_label(bar_idx)
                            .and_then(|l| l.size())
                            .map(|p| p.0)
                            .unwrap_or(label_size);

                        // Use the same shaped glyphs as draw. UTF-8 byte lengths
                        // overestimate currency signs and the minus glyph.
                        let bounds = label.min_bounds();
                        let mut text_width = bounds.width + 6.;
                        let text_height = bounds.height + 4.;
                        if label_config.position == Position::Column {
                            return (!state.column_clipped && state.column > 0.).then_some(Rectangle {
                                x: edge - text_width,
                                y: rect.center_y() - text_height / 2.,
                                width: text_width,
                                height: text_height,
                            });
                        }
                        if label_config.inside_only || contained.is_some() {
                            if !widths.is_empty()
                                && !label_config.custom_format
                                && let Some(key) = count(series, bar_idx, label)
                                && let Some(width) = widths.get(&key)
                            {
                                text_width = width + 2. * CROSS_SLACK;
                            }
                            let center = rect.center();
                            let mut padded = Rectangle {
                                x: center.x - text_width / 2.,
                                y: center.y - text_height / 2.,
                                width: text_width,
                                height: text_height,
                            };
                            if let Some(position) = contained {
                                stack::align(&mut padded, rect, position, self.data.direction, state.zero);
                            }
                            return (padded.is_within(rect) && padded.is_within(&state.plot_bounds)).then_some(padded);
                        }
                        let label_extent = if is_horizontal { bounds.width } else { bounds.height };
                        let label_cross = if is_horizontal { bounds.height } else { bounds.width };
                        let (lx, ly, align_x, align_y, _) = label_position(
                            rect,
                            label_config.position,
                            is_horizontal,
                            point.y < 0.,
                            0.0,
                            label_extent,
                            label_cross,
                            size,
                        );

                        // Convert alignment + position to top-left origin rect
                        let x = match align_x {
                            crate::core::alignment::Horizontal::Left => lx,
                            crate::core::alignment::Horizontal::Center => lx - text_width / 2.0,
                            crate::core::alignment::Horizontal::Right => lx - text_width,
                        };
                        let y = match align_y {
                            crate::core::alignment::Vertical::Top => ly,
                            crate::core::alignment::Vertical::Center => ly - text_height / 2.0,
                            crate::core::alignment::Vertical::Bottom => ly - text_height,
                        };

                        Some(Rectangle {
                            x,
                            y,
                            width: text_width,
                            height: text_height,
                        })
                    })
                    .collect()
            })
            .collect()
    }

    /// Shapes the data-label paragraphs, one per drawn bar, keyed `[series][bar]`
    /// to mirror `series_rects` so `draw` can index a bar's label directly.
    ///
    /// The font is resolved theme-free — the label's own family/weight/style
    /// layered on [`crate::core::text::Renderer::font`] — so that
    /// `layout` stays independent of the active theme (a theme that overrides
    /// the data-label *font family* will not affect these metrics; color stays
    /// a draw-time concern). An empty paragraph preserves the source slot
    /// without reserving space or contributing a hit target.
    pub(super) fn shape_labels(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        design: Option<&dyn crate::design::Design>,
        hidden: &std::collections::HashSet<String>,
    ) {
        use crate::core::alignment;

        let default_font = design
            .map(|d| d.data_label_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let default_size = design
            .and_then(|d| d.data_label_text().size)
            .map(|p| p.0)
            .unwrap_or(12.0);
        let hint_factor = renderer.hint_factor();

        state.labels.resize_with(self.data.series.len(), Vec::new);
        state.column = 0.;

        for (series_idx, series) in self.data.series.iter().enumerate() {
            let labels = &mut state.labels[series_idx];

            let Some(label_config) = &series.label else {
                labels.clear();
                continue;
            };

            let column = label_config.position == Position::Column;
            if column
                && (self.data.direction != Direction::Horizontal
                    || self.data.layout != Layout::Grouped
                    || series.name().is_some_and(|name| hidden.contains(name)))
            {
                labels.clear();
                continue;
            }

            labels.resize_with(series.points.len(), paragraph::Plain::default);
            let config_size = label_config.text.size.map(|p| p.0).unwrap_or(default_size);

            let slots = label_config.slots(&series.points).enumerate();
            for (bar_idx, point) in slots {
                let paragraph = &mut labels[bar_idx];
                let content = point
                    .map(|point| label_config.format_slot(bar_idx, point.y))
                    .unwrap_or_default();
                if content.is_empty() {
                    if !paragraph.content().is_empty() {
                        *paragraph = paragraph::Plain::default();
                    }
                    continue;
                }

                let point_label = series.point_label(bar_idx);
                let size: crate::core::Pixels = point_label
                    .and_then(|l| l.size())
                    .map(|p| p.0)
                    .unwrap_or(config_size)
                    .into();
                let mut font = label_config.text.resolved_font(default_font);
                if let Some(w) = point_label.and_then(|l| l.weight()).or(label_config.text.weight) {
                    font.weight = w;
                }
                if let Some(s) = point_label.and_then(|l| l.style()).or(label_config.text.style) {
                    font.style = s;
                }

                let _ = paragraph.update(text::Text {
                    content: &content,
                    bounds: Size::INFINITE,
                    size,
                    line_height: text::LineHeight::default(),
                    font,
                    align_x: text::Alignment::Left,
                    align_y: alignment::Vertical::Top,
                    shaping: text::Shaping::Basic,
                    wrapping: text::Wrapping::None,
                    ellipsis: text::Ellipsis::default(),
                    hint_factor,
                    font_features: Vec::new(),
                    font_variations: Vec::new(),
                    letter_spacing: Default::default(),
                    weight: None,
                });
                if column {
                    // Three pixels on each side of a painted label and a four-pixel gap.
                    state.column = state.column.max(paragraph.min_width() + 10.);
                }
            }
        }
    }

    /// Draws the bars using pre-calculated rectangles
    #[allow(clippy::too_many_arguments)]
    pub fn draw<Theme>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &crate::core::renderer::Style,
        _layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        _viewport: &crate::core::Rectangle,
        color_offset: usize,
        palette: &crate::palette::Resolved,
        chart_user_palette: Option<&crate::palette::Palette>,
        mark_index: usize,
        selection: &Option<crate::target::Target>,
        corners: crate::core::border::Radius,
        track: Option<crate::core::Color>,
        baseline_exposed: bool,
        hidden_series: &std::collections::HashSet<String>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let mut labels = crate::chart::labels::Layer::new(crate::chart::labels::Space::new(_layout.bounds()));
        self.draw_with_labels(
            tree,
            renderer,
            theme,
            _style,
            _layout,
            _cursor,
            _viewport,
            color_offset,
            palette,
            chart_user_palette,
            mark_index,
            selection,
            &Default::default(),
            corners,
            track,
            baseline_exposed,
            hidden_series,
            &mut labels,
        );
        labels.draw(renderer, _viewport);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_with_labels<'p, Theme>(
        &self,
        tree: &'p crate::core::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &crate::core::renderer::Style,
        _layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        _viewport: &crate::core::Rectangle,
        color_offset: usize,
        palette: &crate::palette::Resolved,
        chart_user_palette: Option<&crate::palette::Palette>,
        mark_index: usize,
        selection: &Option<crate::target::Target>,
        peers: &crate::chart::point::Entries,
        corners: crate::core::border::Radius,
        track: Option<crate::core::Color>,
        baseline_exposed: bool,
        hidden_series: &std::collections::HashSet<String>,
        labels: &mut crate::chart::labels::Layer<'p, Renderer::Paragraph>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();

        let hidden = |index: usize| {
            self.data.series[index]
                .name()
                .is_some_and(|name| hidden_series.contains(name))
        };
        let background = theme.background_color();
        let text_pair = theme.text_pair();

        // Get the layout bounds to offset the bars to their actual screen position
        let layout_bounds = _layout.bounds();

        // Single frame for all bar series
        let mut bar_frame = Frame::new(renderer, layout_bounds.size());
        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);

        // Resolve all bar colors via the full priority chain:
        // point_colors > color_by encoding > series.color > palette fallback.
        // See GOG.md § 7.
        let mut all_bar_colors: Vec<Vec<crate::core::Color>> = Vec::new();

        let is_horizontal = self.data.direction == crate::mark::bar::Direction::Horizontal;
        // The value-end corner radii (top for columns, right for bars). A
        // single resolved `Radius` flows in from the chart's `Style.corners`
        // (theme default, overridable per chart via `.style()`); only the
        // value-end pair applies to bars.
        let max_end_radius = self.data.direction.end_radius(corners);

        // Sweep: each bar's rectangle interpolates from its previous-layout
        // rect (or from a column-shared baseline on fresh mount) toward its
        // current rect. The mount anchor is the bottom-most edge of the
        // column for vertical layouts (or leftmost for horizontal) — for
        // stacked layouts every segment in the column collapses to the
        // same edge, keeping the stack flush against itself instead of
        // opening gaps between segments. With `animate = false` progress
        // pins to `1.0` and the animated rect equals
        // `state.series_rects[s][i]`, reproducing today's geometry exactly.
        let progress = if !self.animate { 1.0 } else { state.tick.progress() };
        let animating = progress < 1.0 - f32::EPSILON;
        let n_columns = state.series_rects.iter().map(|s| s.len()).max().unwrap_or(0);
        let baselines: Vec<f32> = (0..n_columns)
            .map(|col| {
                let init = if is_horizontal {
                    f32::INFINITY
                } else {
                    f32::NEG_INFINITY
                };
                state
                    .series_rects
                    .iter()
                    .filter_map(|s| s.get(col))
                    .fold(init, |acc, r| {
                        if is_horizontal {
                            acc.min(r.x)
                        } else {
                            acc.max(r.y + r.height)
                        }
                    })
            })
            .collect();
        let animated_series_rects: Vec<Vec<Rectangle>> = state
            .series_rects
            .iter()
            .enumerate()
            .map(|(s, rects)| {
                rects
                    .iter()
                    .enumerate()
                    .map(|(i, cur)| {
                        let prev = state.previous_series_rects.get(s).and_then(|v| v.get(i)).copied();
                        let baseline =
                            baselines
                                .get(i)
                                .copied()
                                .unwrap_or(if is_horizontal { cur.x } else { cur.y + cur.height });
                        animate_rect(*cur, prev, progress, is_horizontal, baseline)
                    })
                    .collect()
            })
            .collect();

        // Legend visibility is known at draw time. Use the final layout for
        // adjacency so corners remain stable as the rectangles animate.
        let is_stacked = self.data.layout == crate::mark::bar::Layout::Stacked;
        let round_stack = is_stacked && max_end_radius > 0.;
        let mut stack = stack::Stack::default();
        if round_stack {
            for (index, rects) in state.series_rects.iter().enumerate() {
                if !hidden(index) {
                    for rect in rects {
                        stack.include(rect, is_horizontal);
                    }
                }
            }
        }

        // The design's palette seed is used by fill encodings to build a
        // categorical sub-palette sized to the distinct-key count. Theme is
        // invariant across series, so compute the seed once per draw.
        let seed = theme.seed();
        let roles = theme.semantic_seed(seed);

        // Track rail: a faint full-extent pill behind every bar showing the
        // axis range the bar grows within (Recharts `<Bar background>`).
        // Drawn first so bars paint on top, and built as one combined path
        // filled once — a single blend keeps the translucent color from
        // doubling up where bands overlap (stacked / overlaid share a band).
        // Uses the laid-out `series_rects` (not the animated rects) so the
        // rail stays put while bars grow into it.
        if let Some(track_color) = track {
            let plot = state.plot_bounds;
            let track_path = Path::new(|builder| {
                for (index, rects) in state.series_rects.iter().enumerate() {
                    if hidden(index) {
                        continue;
                    }
                    for r in rects {
                        if !(r.x.is_finite() && r.y.is_finite() && r.width.is_finite() && r.height.is_finite()) {
                            continue;
                        }
                        let track_rect = if is_horizontal {
                            Rectangle {
                                x: plot.x,
                                y: r.y,
                                width: plot.width,
                                height: r.height,
                            }
                        } else {
                            Rectangle {
                                x: r.x,
                                y: plot.y,
                                width: r.width,
                                height: plot.height,
                            }
                        };
                        // The far (value) end is always rounded; the baseline
                        // end rounds only when its axis spine is hidden, so a
                        // visible spine keeps the rail flush against it.
                        push_bar_path(builder, &track_rect, corners, is_horizontal, true, baseline_exposed);
                    }
                }
            });
            bar_frame.fill(&track_path, track_color);
        }

        // An explicit track can make a pill. Hiding an axis alone should
        // leave the bar flush at zero. Use layout coordinates so reversed
        // axes, signed values, selection outlines and fills agree.
        let pill = track.is_some() && baseline_exposed;
        let rounded = |rect: &Rectangle| {
            let (top_or_right, bottom_or_left) = if round_stack {
                stack.corners(rect, is_horizontal)
            } else {
                (true, true)
            };
            let grows_up_or_right = if is_horizontal {
                rect.x >= state.zero.x
            } else {
                rect.y < state.zero.y
            };
            (
                top_or_right && (pill || grows_up_or_right),
                bottom_or_left && (pill || !grows_up_or_right),
            )
        };

        // Draw each series
        for (series_idx, (series, rects)) in self.data.series.iter().zip(animated_series_rects.iter()).enumerate() {
            if hidden(series_idx) {
                all_bar_colors.push(Vec::new());
                continue;
            }
            // Determine base color for this series
            let base_color = if let Some(series_color) = series.color {
                series_color.resolve(background, text_pair, &roles, None)
            } else {
                palette
                    .get(color_offset + series_idx)
                    .resolve(background, text_pair, &seed, None)
            };

            // Materialize the cached fill plan for this series. The expensive
            // walk (extractor + distinct-key indexing) happened in `layout`;
            // here we only build the palette from the seed and look up by
            // pre-computed index. See GOG.md § 7 for priority and § 8a for
            // the integration contract.
            let fill_colors = state
                .series_fill_plans
                .get(series_idx)
                .and_then(|p| p.as_ref())
                .map(|plan| plan.materialize(&seed, chart_user_palette));

            // Resolve per-bar colors following the priority chain:
            // point_colors > color_by > series.color > palette fallback.
            let fallback = palette.get(color_offset + series_idx);
            let mut bar_colors: Vec<crate::core::Color> = rects
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    let encoded = fill_colors.as_ref().and_then(|v| v[i]);
                    let (color, colors) = series.fill(i, encoded, fallback, &seed, &roles);
                    color.resolve(background, text_pair, colors, None)
                })
                .collect();

            let push = |builder: &mut crate::widget::canvas::path::Builder, index: usize| {
                let (far, near) = rounded(&state.series_rects[series_idx][index]);
                push_bar_path(builder, &rects[index], corners, is_horizontal, far, near);
            };

            // Draw bars: per-bar fill if any per-point override OR any fill
            // encoding is present; otherwise batch into a single Path.
            if let Some(pattern) = &series.pattern {
                // A hatch derives its colors from each bar's resolved color,
                // so overrides and encodings still show through it.
                for (index, color) in bar_colors.iter_mut().enumerate() {
                    let path = Path::new(|builder| push(builder, index));
                    let ink = crate::pattern::Ink::resolve(pattern, *color, background, text_pair, &seed);
                    pattern.fill(&mut bar_frame, &path, ink);
                    // The series color paints the strokes. The surface under a
                    // label is the pattern background over the chart instead.
                    *color = labels::over(ink.background, background);
                }
            } else if series.has_point_colors() || series.color_by.is_some() {
                for (index, &color) in bar_colors.iter().enumerate() {
                    let path = Path::new(|builder| push(builder, index));
                    bar_frame.fill(&path, color);
                }
            } else {
                let path = Path::new(|builder| {
                    for index in 0..rects.len() {
                        push(builder, index);
                    }
                });
                bar_frame.fill(&path, base_color);
            }

            all_bar_colors.push(bar_colors);
        }

        // A label above a stack segment may sit on a later segment. All
        // visible fills, including color encodings and hatches, are now known.
        for (series_idx, (series, rects)) in self.data.series.iter().zip(&animated_series_rects).enumerate() {
            if hidden(series_idx) {
                continue;
            }
            // Draw labels for this series if configured. Suppressed
            // mid-sweep so they don't pop in over bars that haven't
            // grown into their final positions yet.
            if let Some(label_config) = &series.label
                && !animating
            {
                let is_horizontal = self.data.direction == crate::mark::bar::Direction::Horizontal;

                let contained = label_config.contained(self.data.layout);
                let fixed =
                    label_config.inside_only || label_config.position == Position::Column || contained.is_some();
                for (bar_idx, (rect, point)) in rects.iter().zip(series.points.iter()).enumerate() {
                    let Some(slot) = state.label_rects[series_idx][bar_idx] else {
                        if contained.is_some() && !state.labels[series_idx][bar_idx].content().is_empty() {
                            crate::record::Recorder::bar_readings_overflow(renderer);
                        }
                        continue;
                    };
                    let paragraph = &state.labels[series_idx][bar_idx];
                    let bounds = paragraph.min_bounds();
                    let point_label = series.point_label(bar_idx);
                    let (glyphs, position, anchor) = if fixed {
                        // Fit and picking use the same slot, including its padding.
                        let at = Point::new(
                            slot.center_x() - bounds.width / 2.,
                            slot.center_y() - bounds.height / 2.,
                        );
                        (
                            Rectangle::new(at, bounds) + translation,
                            contained.unwrap_or(label_config.position),
                            at,
                        )
                    } else {
                        let (extent, cross) = if is_horizontal {
                            (bounds.width, bounds.height)
                        } else {
                            (bounds.height, bounds.width)
                        };
                        let font_size = point_label
                            .and_then(|l| l.size())
                            .or(label_config.text.size)
                            .or_else(|| theme.data_label_text().size)
                            .map_or(12., |p| p.0);
                        let (x, y, align_x, align_y, position) = label_position(
                            rect,
                            label_config.position,
                            is_horizontal,
                            point.y < 0.,
                            max_end_radius,
                            extent,
                            cross,
                            font_size,
                        );
                        use crate::core::alignment::{Horizontal, Vertical};
                        let anchor = Point::new(x, y);
                        let x = match align_x {
                            Horizontal::Left => x,
                            Horizontal::Center => x - bounds.width / 2.,
                            Horizontal::Right => x - bounds.width,
                        };
                        let y = match align_y {
                            Vertical::Top => y,
                            Vertical::Center => y - bounds.height / 2.,
                            Vertical::Bottom => y - bounds.height,
                        };
                        let glyphs = labels.place(Rectangle::new(Point::new(x, y), bounds) + translation);
                        (glyphs, position, anchor)
                    };

                    // An explicit inside request may have been promoted to
                    // an outside label. Report the actual painted placement.
                    if is_stacked
                        && !fixed
                        && matches!(label_config.position, Position::End | Position::Base | Position::Center)
                        && !(glyphs - translation).is_within(rect)
                    {
                        crate::record::Recorder::bar_readings_overflow(renderer);
                    }
                    let mut crossed = state.crossed.contains(&(series_idx, bar_idx));
                    let bar = if position == Position::Column {
                        None
                    } else if position != Position::Above {
                        Some((series_idx, all_bar_colors[series_idx][bar_idx]))
                    } else if !is_stacked {
                        all_bar_colors
                            .iter()
                            .zip(&animated_series_rects)
                            .take(series_idx + 1)
                            .enumerate()
                            .find_map(|(index, (colors, other))| {
                                other
                                    .iter()
                                    .zip(colors)
                                    .find(|(segment, _)| segment.contains(anchor))
                                    .map(|(_, color)| (index, *color))
                            })
                    } else {
                        let local = glyphs - translation;
                        all_bar_colors
                            .iter()
                            .zip(&animated_series_rects)
                            .enumerate()
                            .rev()
                            .find_map(|(index, (colors, other))| {
                                other.iter().zip(colors).rev().find_map(|(segment, color)| {
                                    if local.is_within(segment) {
                                        Some((index, *color))
                                    } else {
                                        // An explicit outside label can span two surfaces.
                                        // Give the glyph box one clear ground in that case.
                                        crossed |= segment.intersection(&local).is_some();
                                        None
                                    }
                                })
                            })
                    };
                    let color = point_label.and_then(|l| l.color().copied()).or(label_config.color);
                    let readable = matches!(
                        color,
                        Some(crate::Color::Readable(_) | crate::Color::ReadableSuccess | crate::Color::ReadableDanger)
                    );
                    let surface = bar.map_or(background, |(_, color)| {
                        if is_stacked || label_config.inside_only || readable {
                            labels::over(color, background)
                        } else {
                            color
                        }
                    });
                    let fill = point_label
                        .and_then(|l| l.fill().copied())
                        .or(label_config.fill)
                        .map(|color| color.resolve(background, text_pair, &seed, None))
                        .or_else(|| crossed.then_some(surface))
                        .or_else(|| {
                            bar.filter(|(i, _)| self.data.series[*i].pattern.is_some())
                                .map(|_| surface)
                        });
                    let under = fill.map_or(surface, |color| labels::over(color, surface));
                    let ink = color.unwrap_or(crate::color::Color::CONTRAST).resolve(
                        under,
                        text_pair,
                        if readable { &roles } else { &seed },
                        bar.map(|_| background),
                    );
                    let ink = if color.is_none() && (is_stacked || label_config.inside_only) {
                        labels::point_ink(ink, under, None, text_pair)
                    } else {
                        ink
                    };
                    labels.placed(paragraph.raw(), glyphs, ink, fill);
                }
            }
        }

        // Draw selection highlights — only painted once the mount sweep
        // completes so the highlight doesn't ride along with bars that
        // haven't grown into their final positions yet.
        let mut selection_frame = Frame::new(renderer, layout_bounds.size());

        if !animating && (selection.is_some() || !peers.is_empty()) {
            use crate::target::Target;
            let should_highlight = |series_idx: usize, bar_idx: usize| -> bool {
                match selection {
                    Some(Target::Mark(m)) => *m == mark_index,
                    Some(Target::Series { mark, series }) => *mark == mark_index && *series == series_idx,
                    Some(Target::Entry { mark, series, index }) => {
                        *mark == mark_index && *series == series_idx && *index == bar_idx
                    }
                    _ => false,
                }
            };

            let should_highlight_label = |series_idx: usize, bar_idx: usize| -> bool {
                match selection {
                    Some(Target::SeriesLabel { mark, series }) => *mark == mark_index && *series == series_idx,
                    Some(Target::EntryLabel { mark, series, index }) => {
                        *mark == mark_index && *series == series_idx && *index == bar_idx
                    }
                    _ => false,
                }
            };

            for (series_idx, rects) in state.series_rects.iter().enumerate() {
                if hidden(series_idx) {
                    continue;
                }
                for (bar_idx, rect) in rects.iter().enumerate() {
                    let rect_finite =
                        rect.x.is_finite() && rect.y.is_finite() && rect.width.is_finite() && rect.height.is_finite();
                    let linked = peers.contains(&crate::chart::point::Entry::new(mark_index, series_idx, bar_idx));
                    if (should_highlight(series_idx, bar_idx) || linked) && rect_finite {
                        outline(&mut selection_frame, rect, corners, is_horizontal, rounded(rect));
                    }

                    // Label selection highlight
                    if should_highlight_label(series_idx, bar_idx)
                        && let Some(Some(lr)) = state.label_rects.get(series_idx).and_then(|rects| rects.get(bar_idx))
                    {
                        labels.outline(
                            *lr + crate::core::Vector::new(layout_bounds.x, layout_bounds.y),
                            OUTER,
                            INNER,
                        );
                    }
                }
            }
        }

        // Draw all bars, then all labels, then selection on top
        let bar_geometry = bar_frame.into_geometry();
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(bar_geometry);
        });

        let selection_geometry = selection_frame.into_geometry();
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(selection_geometry);
        });
    }
}

const CROSS_SLACK: f32 = 1.0;

/// Computes label position and alignment for a bar rectangle.
///
/// Returns the anchor point, text alignment, and the effective position
/// (which may differ from `position` when the label doesn't fit inside the
/// bar and gets promoted to `Above`).
#[allow(clippy::too_many_arguments)]
fn label_position(
    rect: &Rectangle,
    position: Position,
    is_horizontal: bool,
    negative: bool,
    corner_radius: f32,
    label_extent: f32,
    label_cross: f32,
    font_size: f32,
) -> (
    f32,
    f32,
    crate::core::alignment::Horizontal,
    crate::core::alignment::Vertical,
    Position,
) {
    let bar_cross = if is_horizontal { rect.height } else { rect.width };
    let bar_value = if is_horizontal { rect.width } else { rect.height };
    let effective_r = corner_radius.min(bar_cross / 2.0).max(font_size * 0.25);

    let fits_value = label_extent + effective_r * 2.0 <= bar_value;
    let fits_cross = label_cross + CROSS_SLACK * 2.0 <= bar_cross;
    let fits_inside = fits_value && fits_cross;

    let effective = match position {
        Position::Above => Position::Above,
        other if fits_inside => other,
        _ => Position::Above,
    };

    anchor(rect, effective, is_horizontal, negative, effective_r)
}

/// Place an already resolved bar or waterfall label on its physical edge.
pub(super) fn anchor(
    rect: &Rectangle,
    effective: Position,
    is_horizontal: bool,
    negative: bool,
    effective_r: f32,
) -> (
    f32,
    f32,
    crate::core::alignment::Horizontal,
    crate::core::alignment::Vertical,
    Position,
) {
    use crate::core::alignment::{Horizontal, Vertical};
    const OUTSIDE: f32 = 4.0;

    // End and Base follow the value's direction. Reflect only their
    // geometry so the requested placement and contrast stay intact.
    let slot = match (negative, effective) {
        (true, Position::Base) => Position::End,
        (true, Position::End) => Position::Base,
        _ => effective,
    };

    if is_horizontal {
        match slot {
            Position::Above if negative => (
                rect.x - OUTSIDE,
                rect.y + rect.height / 2.,
                Horizontal::Right,
                Vertical::Center,
                effective,
            ),
            Position::Above | Position::Column => (
                rect.x + rect.width + OUTSIDE,
                rect.y + rect.height / 2.0,
                Horizontal::Left,
                Vertical::Center,
                effective,
            ),
            Position::End => (
                rect.x + rect.width - effective_r,
                rect.y + rect.height / 2.0,
                Horizontal::Right,
                Vertical::Center,
                effective,
            ),
            Position::Center => (
                rect.x + rect.width / 2.0,
                rect.y + rect.height / 2.0,
                Horizontal::Center,
                Vertical::Center,
                effective,
            ),
            Position::Base => (
                rect.x + effective_r,
                rect.y + rect.height / 2.0,
                Horizontal::Left,
                Vertical::Center,
                effective,
            ),
        }
    } else {
        match slot {
            Position::Above if negative => (
                rect.x + rect.width / 2.,
                rect.y + rect.height + OUTSIDE,
                Horizontal::Center,
                Vertical::Top,
                effective,
            ),
            Position::Above | Position::Column => (
                rect.x + rect.width / 2.0,
                rect.y - OUTSIDE,
                Horizontal::Center,
                Vertical::Bottom,
                effective,
            ),
            Position::End => (
                rect.x + rect.width / 2.0,
                rect.y + effective_r,
                Horizontal::Center,
                Vertical::Top,
                effective,
            ),
            Position::Center => (
                rect.x + rect.width / 2.0,
                rect.y + rect.height / 2.0,
                Horizontal::Center,
                Vertical::Center,
                effective,
            ),
            Position::Base => (
                rect.x + rect.width / 2.0,
                rect.y + rect.height - effective_r,
                Horizontal::Center,
                Vertical::Bottom,
                effective,
            ),
        }
    }
}

/// Computes the on-screen rectangle for a bar at the current sweep
/// progress. With a `prev` rect (data change), x/y/width/height each
/// lerp linearly from `prev` to `cur`. Without one (fresh mount), the
/// bar grows from the column-shared `baseline`:
///
/// - Vertical bars: top edge slides up from `baseline` toward `cur.y`,
///   bottom edge slides up at the same speed. Height scales by
///   `progress`. For stacked segments sharing a column, every segment
///   collapses to the same `baseline` edge at `progress = 0` and pulls
///   apart proportionally as `progress` advances, so adjacent segments
///   stay flush against each other.
/// - Horizontal bars: left edge slides right from `baseline` toward
///   `cur.x`, right edge tracks at the same rate. Width scales by
///   `progress`.
///
/// At `progress == 1.0` the result equals `cur` exactly in every
/// branch, so disabling animation reproduces today's geometry.
pub(super) fn animate_rect(
    cur: Rectangle,
    prev: Option<Rectangle>,
    progress: f32,
    is_horizontal: bool,
    baseline: f32,
) -> Rectangle {
    if let Some(prev) = prev {
        let x = prev.x + (cur.x - prev.x) * progress;
        let y = prev.y + (cur.y - prev.y) * progress;
        let width = prev.width + (cur.width - prev.width) * progress;
        let height = prev.height + (cur.height - prev.height) * progress;
        Rectangle { x, y, width, height }
    } else if is_horizontal {
        Rectangle {
            x: baseline + (cur.x - baseline) * progress,
            y: cur.y,
            width: cur.width * progress,
            height: cur.height,
        }
    } else {
        Rectangle {
            x: cur.x,
            y: baseline - (baseline - cur.y) * progress,
            width: cur.width,
            height: cur.height * progress,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::alignment::{Horizontal, Vertical};

    fn place(
        position: Position,
        horizontal: bool,
        negative: bool,
        length: f32,
    ) -> (f32, f32, Horizontal, Vertical, Position) {
        let rect = Rectangle {
            x: 100.,
            y: 200.,
            width: if horizontal { length } else { 32. },
            height: if horizontal { 32. } else { length },
        };
        label_position(&rect, position, horizontal, negative, 4., 22., 12., 12.)
    }

    #[test]
    fn outside_labels_follow_the_signed_tip() {
        use Position::Above;
        assert_eq!(
            place(Above, true, false, 80.),
            (184., 216., Horizontal::Left, Vertical::Center, Above)
        );
        assert_eq!(
            place(Above, true, true, 80.),
            (96., 216., Horizontal::Right, Vertical::Center, Above)
        );
        assert_eq!(
            place(Above, false, false, 80.),
            (116., 196., Horizontal::Center, Vertical::Bottom, Above)
        );
        assert_eq!(
            place(Above, false, true, 80.),
            (116., 284., Horizontal::Center, Vertical::Top, Above)
        );
    }

    #[test]
    fn inside_ends_and_bases_reflect_but_keep_their_placement() {
        use Position::{Base, Center, End};
        for (negative, end, base) in [(false, 76., 4.), (true, 4., 76.)] {
            for (slot, offset) in [(End, end), (Base, base), (Center, 40.)] {
                let bar = place(slot, true, negative, 80.);
                let column = place(slot, false, negative, 80.);
                assert_eq!((bar.0, bar.4), (100. + offset, slot));
                assert_eq!((column.1, column.4), (280. - offset, slot));
            }
        }
    }

    #[test]
    fn short_marks_move_labels_outside_the_same_end() {
        for horizontal in [false, true] {
            for negative in [false, true] {
                assert_eq!(
                    place(Position::End, horizontal, negative, 6.),
                    place(Position::Above, horizontal, negative, 6.)
                );
            }
        }
    }
}

use super::obstacles::Field;
use super::{Domain, required, to_pixel};
use crate::animation;
use crate::chart::labels;
use crate::core::Size;
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::design::Design;
use crate::line::LineStyle;
use crate::widget::canvas::{Frame, LineCap, LineDash, Path, Stroke};

use crate::core::text::{self, paragraph};
use crate::widget::renderer::geometry;

use crate::core::{Point, Rectangle};
use crate::data::Datum;
use crate::line::label::{Label, Position, Show};
use crate::line::{Connector, Interpolation, Nulls, marker};

// Match the visible core to a default point after the centered surface stroke.
const HALO_WIDTH: f32 = 2.;
const DOT_RADIUS: f32 = (marker::DEFAULT_SIZE + HALO_WIDTH) / 2.;
const OUTER_RADIUS: f32 = DOT_RADIUS + HALO_WIDTH / 2.;

pub(super) struct Footprint {
    pub center: Point,
    pub radius: f32,
    pub shape: marker::Shape,
}

/// State for a Line - stores positioned line points and label info
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Pixel coordinates of line points (relative to plane origin), one per
    /// datum, non-finite where a value is missing. Hover, markers and labels
    /// read these.
    pub pixel_points: Vec<Point>,
    /// The drawn path: the runs the missing-value policy keeps, each traced
    /// by the line's interpolation.
    pub path: Vec<Vec<Point>>,
    pub(super) interval: Option<super::interval::Fill>,
    /// Pixel y of the value zero, where [`Nulls::Zero`] drops a missing
    /// value. Falls back to the plot floor when the scale has no zero.
    pub zero_y: f32,
    /// Pixel y of the plot floor, where drop lines end.
    pub floor_y: f32,
    /// Group decorations at each x position, in pixels.
    pub columns: Vec<Column>,
    /// Width of one up/down bar in pixels.
    pub bar_width: f32,
    /// Label texts for points that have labels
    pub label_texts: Vec<String>,
    /// Original datum for each measured label, including noncontiguous selections.
    pub label_indices: Vec<usize>,
    /// Source indices in paint order. A labeled sample gets only one marker.
    markers: Vec<usize>,
    label_markers: Vec<usize>,
    /// Connectors for labels displaced from their natural anchor.
    pub leaders: Vec<(Point, Point)>,
    /// Data-label paragraphs, shaped once in `layout` and rendered in `draw`
    /// via [`crate::core::text::Renderer::fill_paragraph`]. Keyed the same as
    /// `label_texts`/`label_rects` (one entry per drawn label, in placement
    /// order) so the draw pass indexes a label's paragraph directly.
    pub labels: Vec<paragraph::Plain<P>>,
    /// Resolved positions for each label (after hit-testing)
    pub label_positions: Vec<Position>,
    /// Pixel rectangles for each label (for drawing)
    pub label_rects: Vec<Rectangle>,
    /// Pixel points from the most recent layout before the current one,
    /// captured by [`crate::chart::Chart::diff`] when data changes so the
    /// next sweep can interpolate from previous positions to current
    /// positions. Empty on a fresh mount, in which case the animation
    /// collapses to a left-to-right path sweep.
    pub previous_pixel_points: Vec<Point>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
}

/// A group summary column placed on the plot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// Pixel x of the position.
    x: f32,
    /// Pixel y of the low and high values.
    range: Option<(f32, f32)>,
    /// Pixel y of the first and last series' values, and whether the last
    /// ends above the first.
    ends: Option<(f32, f32, bool)>,
}

/// A Line series that renders connected line segments.
///
/// Like Guide and Title, this is widget-like but doesn't implement Widget.
pub struct Line<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(crate) data: &'a crate::line::Line,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out geometry.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

// Cartesian scatter uses just the point labels. Its XY coordinates remain
// in the original XY state so hit-testing and animations use the same slots.
impl<P: text::Paragraph + 'static> State<P> {
    pub(super) fn tree() -> Tree {
        Tree {
            tag: tree::Tag::of::<State<P>>(),
            state: tree::State::new(State::<P> {
                pixel_points: Vec::new(),
                path: Vec::new(),
                interval: None,
                zero_y: 0.0,
                floor_y: 0.0,
                columns: Vec::new(),
                bar_width: 0.0,
                label_texts: Vec::new(),
                label_indices: Vec::new(),
                markers: Vec::new(),
                label_markers: Vec::new(),
                leaders: Vec::new(),
                labels: Vec::new(),
                label_positions: Vec::new(),
                label_rects: Vec::new(),
                previous_pixel_points: Vec::new(),
                tick: animation::Tick::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Shape the chosen labels ahead of the axis inset pass. The same paragraphs
    /// supply the collision boxes and the glyphs in the chart layer.
    pub(super) fn shape_labels(
        &mut self,
        points: &[Datum],
        label: Option<&Label>,
        renderer: &impl text::Renderer<Paragraph = P>,
        design: Option<&dyn Design>,
    ) {
        self.label_texts.clear();
        self.label_indices.clear();
        self.markers.clear();
        self.label_markers.clear();
        self.leaders.clear();
        self.label_positions.clear();
        self.label_rects.clear();
        let Some(label_config) = label else {
            self.labels.clear();
            return;
        };
        let default_font = design
            .map(|d| d.data_label_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let default_size = design
            .and_then(|d| d.data_label_text().size)
            .map(|p| p.0)
            .unwrap_or(12.0);
        let label_size = label_config.text.resolved_size(default_size);
        let label_font = label_config.text.resolved_font(default_font);
        let hint_factor = renderer.hint_factor();

        for (datum, point) in selected(points, label_config.show) {
            let label_text = (label_config.format)(point.y);
            if label_text.trim().is_empty() {
                continue;
            }
            self.label_indices.push(datum);
            let index = self.label_texts.len();
            if index == self.labels.len() {
                self.labels.push(paragraph::Plain::default());
            }
            let paragraph = &mut self.labels[index];
            let _ = paragraph.update(text::Text {
                content: &label_text,
                bounds: Size::INFINITE,
                size: label_size.into(),
                line_height: text::LineHeight::default(),
                font: label_font,
                align_x: text::Alignment::Left,
                align_y: crate::core::alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::default(),
                hint_factor,
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });
            self.label_texts.push(label_text);
        }
        self.labels.truncate(self.label_texts.len());
    }

    /// Reserve only the part of a fixed label that needs space beyond the data
    /// region. Automatic labels already search inside that region.
    pub(super) fn min_insets(
        &self,
        coordinates: impl Fn(usize) -> Datum,
        label: Option<&Label>,
        size: Size,
        domain: &Domain,
        clearance: impl Fn(usize) -> f32,
    ) -> super::Insets {
        let mut insets = super::Insets::default();
        let Some(config) = label else {
            return insets;
        };
        if config.position == Position::Auto {
            return insets;
        }
        let unit = Rectangle::with_size(Size::new(1., 1.));
        for (&datum, paragraph) in self.label_indices.iter().zip(&self.labels) {
            let point = to_pixel(domain, unit, coordinates(datum));
            let bounds = paragraph.min_bounds();
            if !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) || bounds.width == 0.0 {
                continue;
            }
            let rect = anchored(Point::ORIGIN, bounds, config.position, clearance(datum));
            insets.left = insets.left.max(required(size.width, 1. - point.x, -rect.x));
            insets.right = insets.right.max(required(size.width, point.x, rect.x + rect.width));
            insets.top = insets.top.max(required(size.height, 1. - point.y, -rect.y));
            insets.bottom = insets.bottom.max(required(size.height, point.y, rect.y + rect.height));
        }
        insets
    }

    pub(super) fn place(
        &mut self,
        label: Option<&Label>,
        field: &mut Field,
        projected: Option<&[Point]>,
        clearance: impl Fn(&Self, usize) -> f32,
    ) {
        let points = projected.unwrap_or(&self.pixel_points);
        let Some(config) = label else {
            return;
        };
        for index in 0..self.label_indices.len() {
            let datum = self.label_indices[index];
            let point = points[datum];
            let Some(clip) = field.clip(point) else {
                continue;
            };
            let bounds = self.labels[index].min_bounds();
            if bounds.width <= 0. || bounds.height <= 0. {
                continue;
            }
            let clearance = clearance(self, datum);
            let (position, label) = match config.position {
                Position::Auto => {
                    let Some(data) = clip.intersection(&field.data) else {
                        continue;
                    };
                    automatic(point, bounds, clearance, |rect| field.available(rect, data), Some(data))
                }
                position => {
                    let start = anchored(point, bounds, position, clearance);
                    (position, fixed(field, clip, start, position))
                }
            };

            let natural = anchored(point, bounds, position, clearance);
            if natural != label {
                let edge = Point::new(
                    point.x.clamp(label.x, label.x + label.width),
                    point.y.clamp(label.y, label.y + label.height),
                );
                field.stroke(point, edge, 1.);
                self.leaders.push((point, edge));
            }
            field.label(label);

            // A gap in projected coordinates must not shift later paragraphs
            // onto the wrong points.
            let slot = self.label_rects.len();
            self.labels.swap(index, slot);
            self.label_texts.swap(index, slot);
            self.label_indices.swap(index, slot);
            self.label_positions.push(position);
            self.label_rects.push(label);
        }
        self.labels.truncate(self.label_rects.len());
        self.label_texts.truncate(self.label_rects.len());
        self.label_indices.truncate(self.label_rects.len());
    }

    pub(super) fn enqueue<'p>(
        &'p self,
        label_config: &Label,
        theme: &(impl Design + ?Sized),
        color: crate::core::Color,
        layout_bounds: Rectangle,
        labels: &mut labels::Layer<'p, P>,
    ) {
        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let roles = theme.semantic_seed(theme.seed());
        let label_fill_color = label_config
            .fill
            .map(|spec| spec.resolve(background, text_pair, &roles, None));
        let label_color = if let Some(label_color_spec) = label_config.color {
            label_color_spec.resolve(background, text_pair, &roles, None)
        } else {
            labels::point_ink(color, background, label_fill_color, text_pair)
        };

        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);
        for (rect, paragraph) in self.label_rects.iter().zip(&self.labels) {
            labels.placed(paragraph.raw(), *rect + translation, label_color, label_fill_color);
        }
    }
}

impl<'a, Message, Renderer> Line<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new Line borrowing data
    pub fn new(data: &'a crate::line::Line) -> Self {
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

    pub(super) fn state(&self) -> Tree {
        State::<Renderer::Paragraph>::tree()
    }

    /// Reconcile the tree with current Line state
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    pub(super) fn shape_labels(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        design: Option<&dyn Design>,
    ) {
        state.shape_labels(&self.data.points, self.data.label.as_ref(), renderer, design);
        let indices =
            |marker: &marker::Marker| selected(&self.data.points, marker_selection(marker.show)).map(|(i, _)| i);
        if let Some(marker) = &self.data.marker {
            state.markers.extend(indices(marker));
        }
        if let Some(marker) = &self.data.label_marker
            && !state.label_indices.is_empty()
        {
            if marker.show == marker::Show::Any {
                state.label_markers.extend_from_slice(&state.label_indices);
            } else {
                state
                    .label_markers
                    .extend(indices(marker).filter(|i| state.label_indices.binary_search(i).is_ok()));
            }
        }
    }

    fn marker_sets<'s>(
        &'s self,
        state: &'s State<Renderer::Paragraph>,
    ) -> impl Iterator<Item = (&'s marker::Marker, &'s [usize])> {
        [
            (&self.data.marker, state.markers.as_slice()),
            (&self.data.label_marker, state.label_markers.as_slice()),
        ]
        .into_iter()
        .filter_map(|(style, indices)| Some((style.as_ref()?, indices)))
    }

    /// After placement, a label marker may replace a regular marker or
    /// disappear with its label. Use the same final indices as the painter.
    pub(super) fn footprints<'s>(
        &'s self,
        state: &'s State<Renderer::Paragraph>,
    ) -> impl Iterator<Item = Footprint> + 's {
        let visible = |ink| !matches!(ink, crate::Color::Fixed(c) if c.a <= 0.);
        let explicit = self.marker_sets(state).flat_map(move |(marker, indices)| {
            let stroke = marker.stroke.is_some_and(visible) && marker.stroke_width > 0.;
            let fill = (marker.shape != marker::Shape::X || marker.stroke.is_none())
                && marker.color.or(self.data.color).is_none_or(visible);
            let radius = if stroke || marker.stroke.is_none() {
                marker_radius(marker)
            } else {
                marker.size / 2.
            };
            let selected = if marker.size > 0. && (stroke || fill) {
                indices
            } else {
                &[]
            };
            selected.iter().map(move |&i| Footprint {
                center: state.pixel_points[i],
                radius,
                shape: marker.shape,
            })
        });
        let dots = if self.data.label_marker.is_none() {
            &state.label_markers[..]
        } else {
            &[]
        };
        explicit.chain(dots.iter().map(|&i| Footprint {
            center: state.pixel_points[i],
            radius: OUTER_RADIUS,
            shape: marker::Shape::Circle,
        }))
    }

    pub(super) fn min_insets(
        &self,
        state: &State<Renderer::Paragraph>,
        size: Size,
        domain: &Domain,
        zoomed: bool,
    ) -> super::Insets {
        let mut insets = state.min_insets(
            |i| self.data.points[i],
            self.data.label.as_ref(),
            size,
            domain,
            |i| self.clearance(state, i),
        );
        if zoomed {
            return insets;
        }
        let unit = Rectangle::with_size(Size::new(1., 1.));
        for (marker, indices) in self.marker_sets(state) {
            let radius = marker_radius(marker);
            for &i in indices {
                insets.marker(size, to_pixel(domain, unit, self.data.points[i]), radius);
            }
        }
        if self.data.mark_labels && self.data.label_marker.is_none() {
            for &i in &state.label_indices {
                insets.marker(size, to_pixel(domain, unit, self.data.points[i]), OUTER_RADIUS);
            }
        }
        insets
    }

    /// Standalone marks shape their own labels. A chart shapes them before
    /// measuring the plot margins.
    #[allow(clippy::too_many_arguments)]
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &Limits,
        domain: &Domain,
        rect: Rectangle,
        obstacles: &[Rectangle],
        design: Option<&dyn crate::design::Design>,
    ) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        self.shape_labels(state, renderer, design);
        self.project(state, domain, rect);
        let bounds = Rectangle::with_size(limits.bounds());
        let mut field = Field::new(rect, bounds, vec![bounds], obstacles);
        self.reserve(state, &mut field);
        self.place(state, &mut field);
    }

    pub(super) fn project(&self, state: &mut State<Renderer::Paragraph>, domain: &Domain, rect: Rectangle) {
        state.pixel_points = self.data.points.iter().map(|p| to_pixel(domain, rect, *p)).collect();
        let finite = |&i: &usize| {
            let p = state.pixel_points[i];
            p.x.is_finite() && p.y.is_finite()
        };
        state.markers.retain(finite);
        state.label_markers.retain(finite);
        state.floor_y = floor_y(domain, rect);
        let zero = to_pixel(domain, rect, Datum::ORIGIN).y;
        state.zero_y = if zero.is_finite() { zero } else { state.floor_y };
        state.interval = None;
        state.path = trace(
            &state.pixel_points,
            state.zero_y,
            self.data.nulls,
            self.data.interpolation,
        );
        (state.columns, state.bar_width) = match self.data.group.as_deref() {
            Some(group) => place_columns(group, domain, rect),
            None => (Vec::new(), 0.0),
        };
    }

    pub(super) fn reserve(&self, state: &State<Renderer::Paragraph>, field: &mut Field) {
        field.path(&state.path, self.data.width);
        for (marker, indices) in self.marker_sets(state) {
            let radius = marker_radius(marker);
            for &i in indices {
                field.reserve(Rectangle::new(state.pixel_points[i], Size::ZERO).expand(radius));
            }
        }
        if let Some(connector) = &self.data.drop_lines {
            for &point in &state.pixel_points {
                field.stroke(point, Point::new(point.x, state.floor_y), connector.width_value());
            }
        }
    }

    fn clearance(&self, state: &State<Renderer::Paragraph>, datum: usize) -> f32 {
        let radius = if let Some(marker) = &self.data.label_marker
            && state.label_markers.binary_search(&datum).is_ok()
        {
            marker_radius(marker)
        } else if self.data.mark_labels && self.data.label_marker.is_none() {
            OUTER_RADIUS
        } else if let Some(marker) = &self.data.marker
            && state.markers.binary_search(&datum).is_ok()
        {
            marker_radius(marker)
        } else {
            0.
        };
        // Side labels need a visible gap from the outside of the stroke.
        // Above and below, the paragraph already contributes vertical leading.
        let gap = match self.data.label.as_ref().map(|label| label.position) {
            Some(Position::Left | Position::Right) => 4.,
            _ => 1.,
        };
        (radius + gap).max(self.data.width / 2. + 1.).max(PADDING)
    }

    pub(super) fn place(&self, state: &mut State<Renderer::Paragraph>, field: &mut Field) {
        state.place(self.data.label.as_ref(), field, None, |state, i| {
            self.clearance(state, i)
        });
        if self.data.label_marker.is_some() {
            // Label placement preserves source order and may discard candidates.
            state
                .label_markers
                .retain(|i| state.label_indices.binary_search(i).is_ok());
            state.markers.retain(|i| state.label_markers.binary_search(i).is_err());
        }
        if !self.data.mark_labels || self.data.label_marker.is_some() {
            return;
        }
        // Use surviving labels, not every observation. A lone endpoint
        // stays readable even when its underlying series is very dense.
        let indices = &state.label_indices;
        for (slot, &datum) in indices.iter().enumerate() {
            let point = state.pixel_points[datum];
            let overlaps = |&other: &usize| point.distance(state.pixel_points[other]) < 2. * OUTER_RADIUS;
            if indices[..slot].last().is_some_and(overlaps) || indices.get(slot + 1).is_some_and(overlaps) {
                continue;
            }
            state.label_markers.push(datum);
            field.reserve(Rectangle::new(point, Size::ZERO).expand(OUTER_RADIUS));
        }
    }

    pub(super) fn stroke_color(
        &self,
        palette: &crate::palette::Resolved,
        offset: usize,
        background: crate::core::Color,
        text_pair: crate::color::Pair,
        seed: &crate::palette::Seed,
        roles: &crate::palette::Seed,
    ) -> crate::core::Color {
        if let Some(color) = self.data.color {
            color.resolve(background, text_pair, roles, None)
        } else {
            palette.get(offset).resolve(background, text_pair, seed, None)
        }
    }

    /// Draws the line using pre-calculated pixel coordinates
    #[allow(clippy::too_many_arguments)]
    pub fn draw<Theme>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &crate::core::renderer::Style,
        layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        _viewport: &crate::core::Rectangle,
        color_offset: usize,
        palette: &crate::palette::Resolved,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let mut labels = crate::chart::labels::Layer::new(crate::chart::labels::Space::new(layout.bounds()));
        self.draw_with_labels(
            tree,
            renderer,
            theme,
            _style,
            layout,
            _cursor,
            _viewport,
            color_offset,
            palette,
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
        layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        _viewport: &crate::core::Rectangle,
        color_offset: usize,
        palette: &crate::palette::Resolved,
        labels: &mut crate::chart::labels::Layer<'p, Renderer::Paragraph>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();

        if state.pixel_points.is_empty() {
            return;
        }

        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();
        let roles = theme.semantic_seed(seed);

        // Get the layout bounds to offset the line to its actual screen position
        let layout_bounds = layout.bounds();

        let color = self.stroke_color(palette, color_offset, background, text_pair, &seed, &roles);

        // Sweep: with a previous-layout snapshot (data change), each
        // vertex lerps component-wise from its prev position to its cur
        // position; vertices appended past the prev length anchor at
        // the path's leading edge (`cur[0]`) so they emerge from the
        // start. Without one (fresh mount), the polyline terminates at
        // `floor(progress * len)` full vertices plus a partial segment
        // toward the next vertex, producing a left-to-right path
        // sweep. With `animate = false` progress pins to `1.0` and the
        // animated points equal `state.pixel_points` exactly,
        // reproducing today's geometry.
        let progress = if !self.animate { 1.0 } else { state.tick.progress() };
        let animating = progress < 1.0 - f32::EPSILON;
        let animated_pixel_points = animate_pixel_points(&state.pixel_points, &state.previous_pixel_points, progress);

        if animated_pixel_points.is_empty() {
            return;
        }

        let mut frame = Frame::new(renderer, layout_bounds.size());

        // Mid-sweep the vertices move, so the path is traced afresh from
        // them; settled, it is the one laid out. Missing values (a NaN from
        // an error cell flowing through the series) never reach the
        // tessellator: the policy has already split or bridged them.
        let swept;
        let runs = if animating {
            swept = trace(
                &animated_pixel_points,
                state.zero_y,
                self.data.nulls,
                self.data.interpolation,
            );
            &swept
        } else {
            &state.path
        };

        // Group decorations and drop lines sit behind the series, and wait
        // for the sweep to settle like markers do.
        if !animating {
            let ink = text_pair.resolve(background, None);
            if let Some(group) = self.data.group.as_deref() {
                draw_group(
                    &mut frame,
                    group,
                    &state.columns,
                    state.bar_width,
                    ink,
                    background,
                    text_pair,
                    &seed,
                );
            }
            if let Some(connector) = &self.data.drop_lines {
                draw_drop_lines(
                    &mut frame,
                    &state.pixel_points,
                    state.floor_y,
                    connector,
                    ink,
                    text_pair,
                    &seed,
                    background,
                );
            }
        }

        // Dash overlays suppressed mid-sweep so dashes don't crawl
        // along a line that's still extending into place.
        let style = if animating { &LineStyle::Solid } else { &self.data.style };
        stroke_runs(&mut frame, runs, stroke(color, self.data.width, style));
        if !animating {
            for &(point, edge) in &state.leaders {
                frame.stroke(
                    &Path::line(point, edge),
                    Stroke::default().with_color(color).with_width(1.),
                );
            }
            if self.data.label_marker.is_none() {
                for &i in &state.label_markers {
                    let point = state.pixel_points[i];
                    // A transparent chart can borrow its host's surface from
                    // the design. Never substitute an opaque color if unknown.
                    if background.a == 1. {
                        let dot = Path::circle(point, DOT_RADIUS);
                        frame.fill(&dot, color);
                        frame.stroke(&dot, Stroke::default().with_color(background).with_width(HALO_WIDTH));
                    } else {
                        frame.fill(&Path::circle(point, DOT_RADIUS - HALO_WIDTH / 2.), color);
                    }
                }
            }
        }

        // Draw the geometry at the layout position
        let geometry = frame.into_geometry();
        renderer.with_translation(crate::core::Vector::new(layout_bounds.x, layout_bounds.y), |renderer| {
            renderer.draw_geometry(geometry);
        });

        if !animating && (self.data.marker.is_some() || self.data.label_marker.is_some()) {
            let mut marker_frame = Frame::new(renderer, layout_bounds.size());
            for (marker, indices) in self.marker_sets(state) {
                draw_markers(
                    &mut marker_frame,
                    indices.iter().map(|&i| state.pixel_points[i]),
                    marker,
                    color,
                    background,
                    text_pair,
                    &roles,
                );
            }
            let marker_geometry = marker_frame.into_geometry();
            renderer.with_translation(crate::core::Vector::new(layout_bounds.x, layout_bounds.y), |renderer| {
                renderer.draw_geometry(marker_geometry);
            });
        }

        // Draw data labels from state — suppressed mid-sweep so they
        // don't pop in over points the path hasn't grown to yet.
        if let Some(label_config) = &self.data.label
            && !animating
        {
            state.enqueue(label_config, theme, color, layout_bounds, labels);
        }
    }
}

/// Lines, area edges and reference rules share the same dash lengths and caps.
pub(super) fn stroke(color: crate::core::Color, width: f32, style: &LineStyle) -> Stroke<'_> {
    let mut stroke = Stroke::default().with_width(width).with_color(color);
    stroke.line_dash = LineDash {
        segments: dash_segments(style),
        offset: 0,
    };
    if matches!(style, LineStyle::Dotted) {
        stroke = stroke.with_line_cap(LineCap::Round);
    }
    stroke
}

pub(super) const DASHED: [f32; 2] = [8., 4.];

/// Returns the dash pattern segments for a [`LineStyle`].
///
/// Borrows `Custom`'s segment vec; the returned slice is only valid for as
/// long as the borrowed `style`.
pub(super) fn dash_segments(style: &LineStyle) -> &[f32] {
    match style {
        LineStyle::Solid => &[],
        LineStyle::Dashed => &DASHED,
        LineStyle::Dotted => &[1.0, 3.0],
        LineStyle::Custom { segments } => segments.as_slice(),
    }
}

/// Traces a line's drawn runs from its per-datum pixel points.
///
/// The floor under each point is the zero baseline, where [`Nulls::Zero`]
/// drops a missing value. A run of one point draws no stroke and is dropped.
pub(super) fn trace(points: &[Point], zero_y: f32, nulls: Nulls, interpolation: Interpolation) -> Vec<Vec<Point>> {
    let floor: Vec<Point> = points.iter().map(|p| Point::new(p.x, zero_y)).collect();
    nulls
        .runs(points, &floor)
        .into_iter()
        .filter(|run| run.upper.len() >= 2)
        .map(|run| interpolation.trace(&run.upper))
        .collect()
}

/// One open subpath per run.
pub(super) fn polyline(runs: impl IntoIterator<Item = impl AsRef<[Point]>>) -> Path {
    Path::new(|builder| {
        for run in runs {
            let Some((first, rest)) = run.as_ref().split_first() else {
                continue;
            };
            builder.move_to(*first);
            for p in rest {
                builder.line_to(*p);
            }
        }
    })
}

/// Strokes each run as its own subpath. A dashed stroke goes run by run:
/// iced's dasher walks a path as one polyline and would otherwise draw the
/// jump between subpaths.
pub(super) fn stroke_runs<R: geometry::Renderer>(
    frame: &mut Frame<R>,
    runs: impl IntoIterator<Item = impl AsRef<[Point]>>,
    stroke: Stroke<'_>,
) {
    if stroke.line_dash.segments.is_empty() {
        frame.stroke(&polyline(runs), stroke);
    } else {
        for run in runs {
            frame.stroke(&polyline([run]), stroke.clone());
        }
    }
}

/// The stroke for a drop line or high-low line, in its color or the
/// softened theme ink.
fn connector_stroke<'a>(
    connector: &'a Connector,
    ink: crate::core::Color,
    background: crate::core::Color,
    text_pair: crate::color::Pair,
    seed: &crate::palette::Seed,
) -> Stroke<'a> {
    let color = connector
        .color_value()
        .map_or(ink.scale_alpha(0.6), |c| c.resolve(background, text_pair, seed, None));
    let mut stroke = Stroke::default()
        .with_width(connector.width_value())
        .with_color(color)
        .with_line_cap(LineCap::Butt);
    stroke.line_dash = LineDash {
        segments: dash_segments(connector.style_value()),
        offset: 0,
    };
    stroke
}

/// Pixel y of the value axis minimum, where the category axis sits and drop
/// lines end. On a reversed axis it is the top edge.
pub(super) fn floor_y(domain: &Domain, rect: Rectangle) -> f32 {
    let y = to_pixel(domain, rect, Datum::new(domain.x.min, domain.y.min)).y;
    if y.is_finite() { y } else { rect.y + rect.height }
}

/// Draws a drop line from each finite point to the plot floor.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_drop_lines<R: geometry::Renderer>(
    frame: &mut Frame<R>,
    points: &[Point],
    floor: f32,
    connector: &Connector,
    ink: crate::core::Color,
    text_pair: crate::color::Pair,
    seed: &crate::palette::Seed,
    background: crate::core::Color,
) {
    let drops: Vec<Vec<Point>> = points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite() && p.y != floor)
        .map(|p| vec![*p, Point::new(p.x, floor)])
        .collect();
    stroke_runs(
        frame,
        &drops,
        connector_stroke(connector, ink, background, text_pair, seed),
    );
}

/// Places a group's columns on the plot and sizes its up/down bars from the
/// narrowest step between neighboring positions.
fn place_columns(group: &crate::line::group::Decorations, domain: &Domain, rect: Rectangle) -> (Vec<Column>, f32) {
    let at = |x: f64, y: f64| to_pixel(domain, rect, Datum::new(x, y));
    let columns: Vec<Column> = group
        .columns
        .iter()
        .map(|c| Column {
            x: at(c.x, 0.0).x,
            range: c.range.map(|(lo, hi)| (at(c.x, lo).y, at(c.x, hi).y)),
            ends: c
                .ends
                .map(|(first, last)| (at(c.x, first).y, at(c.x, last).y, last >= first)),
        })
        .filter(|c| c.x.is_finite())
        .collect();
    let step = columns
        .windows(2)
        .map(|w| (w[1].x - w[0].x).abs())
        .filter(|d| *d > 0.0)
        .fold(f32::INFINITY, f32::min);
    let step = if step.is_finite() { step } else { rect.width };
    let share = group.up_down.as_ref().map_or(0.0, |u| u.gap_value().bar_share());
    (columns, step * share)
}

/// Draws a group's high-low lines, then its up/down bars over them, so a
/// bar hides the stretch of line it spans as Excel's do.
#[allow(clippy::too_many_arguments)]
fn draw_group<R: geometry::Renderer>(
    frame: &mut Frame<R>,
    group: &crate::line::group::Decorations,
    columns: &[Column],
    bar_width: f32,
    ink: crate::core::Color,
    background: crate::core::Color,
    text_pair: crate::color::Pair,
    seed: &crate::palette::Seed,
) {
    let finite = |v: f32| v.is_finite();
    if let Some(connector) = &group.high_low {
        let lines: Vec<Vec<Point>> = columns
            .iter()
            .filter_map(|c| {
                let (lo, hi) = c.range.filter(|(lo, hi)| finite(*lo) && finite(*hi))?;
                Some(vec![Point::new(c.x, lo), Point::new(c.x, hi)])
            })
            .collect();
        stroke_runs(
            frame,
            &lines,
            connector_stroke(connector, ink, background, text_pair, seed),
        );
    }
    let Some(bars) = &group.up_down else {
        return;
    };
    if bar_width <= 0.0 {
        return;
    }
    let resolve = |c: &crate::color::Color| c.resolve(background, text_pair, seed, None);
    let Paint { up, down, border } = Paint::new(bars, ink, resolve);
    for c in columns {
        let Some((first, last, rising)) = c.ends.filter(|(a, b, _)| finite(*a) && finite(*b)) else {
            continue;
        };
        let fill = if rising { up } else { Some(down) };
        let top = first.min(last);
        let outline = Path::rectangle(
            Point::new(c.x - bar_width / 2.0, top),
            crate::core::Size::new(bar_width, (first - last).abs().max(1.0)),
        );
        if let Some(fill) = fill {
            frame.fill(&outline, fill);
        }
        frame.stroke(&outline, Stroke::default().with_width(1.0).with_color(border));
    }
}

/// Resolved colors of up/down bars.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paint {
    /// Up bar fill; `None` leaves the bar hollow.
    up: Option<crate::core::Color>,
    down: crate::core::Color,
    border: crate::core::Color,
}

impl Paint {
    /// Resolves `bars`' colors, defaulting to `ink`. Unset up bars stay
    /// hollow rather than fill with the theme background, which isn't the
    /// surface a transparent chart sits on.
    fn new(
        bars: &crate::line::UpDown,
        ink: crate::core::Color,
        resolve: impl Fn(&crate::color::Color) -> crate::core::Color,
    ) -> Self {
        Self {
            up: bars.up_value().map(&resolve),
            down: bars.down_value().map_or(ink, &resolve),
            border: bars.border_value().map_or(ink, &resolve),
        }
    }
}

fn marker_radius(marker: &marker::Marker) -> f32 {
    radius(marker, marker.size)
}

pub(super) fn radius(marker: &marker::Marker, diameter: f32) -> f32 {
    let stroke = if marker.stroke.is_some() {
        marker.stroke_width
    } else if marker.shape == marker::Shape::X {
        marker.stroke_width.max(2.)
    } else {
        0.
    };
    (diameter + stroke) / 2.
}

fn marker_selection(show: marker::Show) -> Show {
    match show {
        marker::Show::Any => Show::Any,
        marker::Show::FirstOnly => Show::FirstOnly,
        marker::Show::LastOnly => Show::LastOnly,
        marker::Show::FirstAndLast => Show::FirstAndLast,
        marker::Show::MinOnly => Show::MinOnly,
        marker::Show::MaxOnly => Show::MaxOnly,
        marker::Show::MinMaxFirst => Show::MinMaxFirst,
        marker::Show::MinMaxAll => Show::MinMaxAll,
        marker::Show::MinMaxLast => Show::MinMaxLast,
        marker::Show::LastAndMinMax => Show::LastAndMinMax,
    }
}

pub(super) fn markers<'a>(
    pixels: &'a [Point],
    raw: &'a [Datum],
    config: &marker::Marker,
) -> impl Iterator<Item = Point> + 'a {
    selected(raw, marker_selection(config.show))
        .filter_map(|(i, _)| pixels.get(i).copied())
        .filter(|p| p.x.is_finite() && p.y.is_finite())
}

pub(super) fn reserve_markers(field: &mut Field, pixels: &[Point], raw: &[Datum], config: &marker::Marker) {
    let radius = marker_radius(config);
    for point in markers(pixels, raw, config) {
        field.reserve(Rectangle::new(point, Size::ZERO).expand(radius));
    }
}

/// Draws the markers for a polyline series into `frame`.
///
/// Used by both line and area renderers so marker semantics (Show filter,
/// shape paths, fill+stroke layering) stay identical across mark types.
pub(super) fn draw_markers<R>(
    frame: &mut Frame<R>,
    points: impl Iterator<Item = Point>,
    config: &marker::Marker,
    base_color: crate::core::Color,
    background: crate::core::Color,
    text_pair: crate::color::Pair,
    seed: &crate::palette::Seed,
) where
    R: geometry::Renderer,
{
    use marker::Shape;

    let marker_color = config
        .color
        .map(|spec| spec.resolve(background, text_pair, seed, None))
        .unwrap_or(base_color);

    for point in points {
        let path = build_marker_path(config.shape, point, config.size);

        if config.shape != Shape::X {
            frame.fill(&path, marker_color);
        }

        if let Some(stroke_spec) = config.stroke {
            let stroke_color = stroke_spec.resolve(background, text_pair, seed, None);
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(config.stroke_width)
                    .with_color(stroke_color),
            );
        } else if config.shape == Shape::X {
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(config.stroke_width.max(2.0))
                    .with_color(marker_color),
            );
        }
    }
}

/// Builds the path for a single marker shape centered on `point`.
pub(in crate::chart) fn build_marker_path(shape: marker::Shape, point: Point, size: f32) -> Path {
    use marker::Shape;
    let half = size / 2.0;
    Path::new(|builder| match shape {
        Shape::Circle => {
            builder.circle(point, half);
        }
        Shape::Square => {
            builder.rectangle(
                Point::new(point.x - half, point.y - half),
                crate::core::Size::new(size, size),
            );
        }
        Shape::Diamond => {
            builder.move_to(Point::new(point.x, point.y - half));
            builder.line_to(Point::new(point.x + half, point.y));
            builder.line_to(Point::new(point.x, point.y + half));
            builder.line_to(Point::new(point.x - half, point.y));
            builder.close();
        }
        Shape::Triangle => {
            builder.move_to(Point::new(point.x, point.y - half));
            builder.line_to(Point::new(point.x + half, point.y + half));
            builder.line_to(Point::new(point.x - half, point.y + half));
            builder.close();
        }
        Shape::TriangleDown => {
            builder.move_to(Point::new(point.x, point.y + half));
            builder.line_to(Point::new(point.x + half, point.y - half));
            builder.line_to(Point::new(point.x - half, point.y - half));
            builder.close();
        }
        Shape::Cross => {
            let arm = half * 0.3;
            builder.move_to(Point::new(point.x - arm, point.y - half));
            builder.line_to(Point::new(point.x + arm, point.y - half));
            builder.line_to(Point::new(point.x + arm, point.y - arm));
            builder.line_to(Point::new(point.x + half, point.y - arm));
            builder.line_to(Point::new(point.x + half, point.y + arm));
            builder.line_to(Point::new(point.x + arm, point.y + arm));
            builder.line_to(Point::new(point.x + arm, point.y + half));
            builder.line_to(Point::new(point.x - arm, point.y + half));
            builder.line_to(Point::new(point.x - arm, point.y + arm));
            builder.line_to(Point::new(point.x - half, point.y + arm));
            builder.line_to(Point::new(point.x - half, point.y - arm));
            builder.line_to(Point::new(point.x - arm, point.y - arm));
            builder.close();
        }
        Shape::X => {
            let diag = half * 0.707;
            builder.move_to(Point::new(point.x - diag, point.y - diag));
            builder.line_to(Point::new(point.x + diag, point.y + diag));
            builder.move_to(Point::new(point.x + diag, point.y - diag));
            builder.line_to(Point::new(point.x - diag, point.y + diag));
        }
    })
}

/// Select once by source order, independently of where a reversed axis or
/// interpolation puts the points. A missing endpoint stays missing.
pub(super) fn selected(points: &[Datum], show: Show) -> impl Iterator<Item = (usize, &Datum)> {
    let mut low = None;
    let mut high = None;
    if matches!(
        show,
        Show::MinOnly | Show::MaxOnly | Show::MinMaxFirst | Show::MinMaxLast | Show::MinMaxAll | Show::LastAndMinMax
    ) {
        let last = show == Show::MinMaxLast;
        for (index, point) in points.iter().enumerate() {
            if !point.x.is_finite() || !point.y.is_finite() {
                continue;
            }
            if low.is_none_or(|i: usize| point.y < points[i].y || (last && point.y == points[i].y)) {
                low = Some(index);
            }
            if high.is_none_or(|i: usize| point.y > points[i].y || (last && point.y == points[i].y)) {
                high = Some(index);
            }
        }
    }
    points.iter().enumerate().filter(move |&(index, point)| {
        point.x.is_finite()
            && point.y.is_finite()
            && match show {
                Show::Any => true,
                Show::FirstOnly => index == 0,
                Show::LastOnly => index + 1 == points.len(),
                Show::FirstAndLast => index == 0 || index + 1 == points.len(),
                Show::MinOnly => low == Some(index),
                Show::MaxOnly => high == Some(index),
                Show::LastAndMinMax if index + 1 == points.len() => true,
                Show::MinMaxFirst | Show::MinMaxLast | Show::LastAndMinMax => low == Some(index) || high == Some(index),
                Show::MinMaxAll => {
                    low.is_some_and(|i| points[i].y == point.y) || high.is_some_and(|i| points[i].y == point.y)
                }
            }
    })
}

pub(super) const PADDING: f32 = 6.;

/// Compute label rectangle for a given position (pixel coordinates)
pub(super) fn compute_label_rect(point: Point, label_width: f32, label_height: f32, position: Position) -> Rectangle {
    anchored(point, Size::new(label_width, label_height), position, PADDING)
}

fn anchored(point: Point, size: Size, position: Position, padding: f32) -> Rectangle {
    let label_width = size.width;
    let label_height = size.height;

    match position {
        Position::Auto | Position::Above => Rectangle::new(
            Point::new(point.x - label_width / 2.0, point.y - label_height - padding),
            crate::core::Size::new(label_width, label_height),
        ),
        Position::Below => Rectangle::new(
            Point::new(point.x - label_width / 2.0, point.y + padding),
            crate::core::Size::new(label_width, label_height),
        ),
        Position::Left => Rectangle::new(
            Point::new(point.x - label_width - padding, point.y - label_height / 2.0),
            crate::core::Size::new(label_width, label_height),
        ),
        Position::Right => Rectangle::new(
            Point::new(point.x + padding, point.y - label_height / 2.0),
            crate::core::Size::new(label_width, label_height),
        ),
    }
}

/// Get text alignment for a position
pub(super) fn alignment_for_position(
    position: Position,
) -> (crate::core::alignment::Horizontal, crate::core::alignment::Vertical) {
    match position {
        Position::Auto | Position::Above => (
            crate::core::alignment::Horizontal::Center,
            crate::core::alignment::Vertical::Bottom,
        ),
        Position::Below => (
            crate::core::alignment::Horizontal::Center,
            crate::core::alignment::Vertical::Top,
        ),
        Position::Left => (
            crate::core::alignment::Horizontal::Right,
            crate::core::alignment::Vertical::Center,
        ),
        Position::Right => (
            crate::core::alignment::Horizontal::Left,
            crate::core::alignment::Vertical::Center,
        ),
    }
}

/// Check if a label rect is valid (within bounds, no intersections with obstacles, lines, or labels)
fn is_valid_placement(
    rect: Rectangle,
    line_segments: &[(Point, Point)],
    existing_labels: &[Rectangle],
    obstacles: &[Rectangle],
    plot_bounds: Option<Rectangle>,
) -> bool {
    // Must be within plot area bounds (if specified)
    if let Some(bounds) = plot_bounds
        && (rect.x < bounds.x
            || rect.y < bounds.y
            || rect.x + rect.width > bounds.x + bounds.width
            || rect.y + rect.height > bounds.y + bounds.height)
    {
        return false;
    }

    // Must not intersect obstacle rectangles (axes, etc.)
    let hits_obstacle = obstacles
        .iter()
        .any(|obstacle| crate::geometry::intersect::rects(rect, *obstacle));
    if hits_obstacle {
        return false;
    }

    // Must not intersect line segments
    let hits_line = line_segments
        .iter()
        .any(|(p1, p2)| crate::geometry::intersect::line_rect(*p1, *p2, rect));
    if hits_line {
        return false;
    }

    // Must not intersect existing labels
    let hits_label = existing_labels
        .iter()
        .any(|existing| crate::geometry::intersect::rects(rect, *existing));
    !hits_label
}

/// Slide along the authored side first. An outward offset is allowed
/// when the adjacent stroke or a larger neighboring marker blocks it.
fn fixed(field: &Field, clip: Rectangle, start: Rectangle, position: Position) -> Rectangle {
    let vertical = matches!(position, Position::Left | Position::Right);
    let on_side = |rect: Rectangle| match position {
        Position::Left => rect.x <= start.x,
        Position::Right => rect.x >= start.x,
        Position::Above => rect.y <= start.y,
        Position::Below => rect.y >= start.y,
        Position::Auto => false,
    };
    let tangential = |rect: Rectangle| if vertical { rect.x == start.x } else { rect.y == start.y };
    let valid = |rect| on_side(rect) && field.available(rect, clip);
    let steps = ((if vertical { clip.height } else { clip.width }) / 4.)
        .ceil()
        .clamp(1., 256.) as i32;
    search_from_position(start, |rect| tangential(rect) && valid(rect), steps)
        .or_else(|| search_from_position(start, valid, 10))
        .map(|(rect, _)| rect)
        .unwrap_or_else(|| clamp_to_bounds(start, clip))
}

/// Search outward from a starting rect to find a valid placement
/// Returns the valid rect and distance traveled, or None if no valid position found
fn search_from_position(
    start_rect: Rectangle,
    valid: impl Fn(Rectangle) -> bool,
    max_steps: i32,
) -> Option<(Rectangle, f32)> {
    let step_size = 4.0;

    // 8 directions: right, down-right, down, down-left, left, up-left, up, up-right
    let directions: [(f32, f32); 8] = [
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 1.0),
        (-1.0, 0.0),
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
    ];

    // Check starting position first
    if valid(start_rect) {
        return Some((start_rect, 0.0));
    }

    // BFS-like spiral search outward
    for distance in 1..=max_steps {
        let offset = distance as f32 * step_size;

        for (dx, dy) in &directions {
            let rect = Rectangle::new(
                Point::new(start_rect.x + dx * offset, start_rect.y + dy * offset),
                crate::core::Size::new(start_rect.width, start_rect.height),
            );

            if valid(rect) {
                let actual_distance = (dx * offset).abs() + (dy * offset).abs();
                return Some((rect, actual_distance));
            }
        }
    }

    None
}

/// Shift `rect` so it fits inside `bounds` without resizing. If the rect is
/// larger than the bounds on an axis, that axis is left anchored at the
/// bounds origin (prefers showing the left/top portion of the text).
pub(super) fn clamp_to_bounds(rect: Rectangle, bounds: Rectangle) -> Rectangle {
    let mut x = rect.x;
    if x + rect.width > bounds.x + bounds.width {
        x = bounds.x + bounds.width - rect.width;
    }
    if x < bounds.x {
        x = bounds.x;
    }
    let mut y = rect.y;
    if y + rect.height > bounds.y + bounds.height {
        y = bounds.y + bounds.height - rect.height;
    }
    if y < bounds.y {
        y = bounds.y;
    }
    Rectangle::new(Point::new(x, y), crate::core::Size::new(rect.width, rect.height))
}

/// Find the best position for a label, returning both the position and final rect
pub(super) fn place_label(
    point: Point,
    label_width: f32,
    label_height: f32,
    line_segments: &[(Point, Point)],
    existing_labels: &[Rectangle],
    obstacles: &[Rectangle],
    plot_bounds: Option<Rectangle>,
) -> (Position, Rectangle) {
    automatic(
        point,
        Size::new(label_width, label_height),
        PADDING,
        |rect| is_valid_placement(rect, line_segments, existing_labels, obstacles, plot_bounds),
        plot_bounds,
    )
}

fn automatic(
    point: Point,
    size: Size,
    clearance: f32,
    valid: impl Fn(Rectangle) -> bool,
    plot_bounds: Option<Rectangle>,
) -> (Position, Rectangle) {
    // Start from each ideal position and search outward
    let candidates = [Position::Above, Position::Below, Position::Right, Position::Left];

    let max_search_steps = 10;
    let mut best_result: Option<(Position, Rectangle, f32)> = None;

    for candidate in candidates {
        let start_rect = anchored(point, size, candidate, clearance);

        if let Some((found_rect, distance)) = search_from_position(start_rect, &valid, max_search_steps) {
            // Prefer results with smaller distance traveled
            let dominated = best_result
                .as_ref()
                .is_some_and(|(_, _, best_dist)| *best_dist <= distance);

            if !dominated {
                best_result = Some((candidate, found_rect, distance));
            }

            // If we found a perfect placement (distance 0), use it immediately
            if distance == 0.0 {
                break;
            }
        }
    }

    // Return best found, or fallback to Above clamped into bounds. Clamping
    // guarantees that edge-of-plot labels (first/last point) stay visible
    // even when the spiral search couldn't find a valid slot within its
    // step budget — we'd rather accept a small overlap with a line than
    // render "190" as "19".
    let (pos, rect) = best_result.map(|(pos, rect, _)| (pos, rect)).unwrap_or_else(|| {
        let rect = anchored(point, size, Position::Above, clearance);
        (Position::Above, rect)
    });

    let rect = match plot_bounds {
        Some(bounds) => clamp_to_bounds(rect, bounds),
        None => rect,
    };

    (pos, rect)
}

/// Returns the polyline's vertices at the current sweep progress.
///
/// With a `prev` snapshot (data change), each vertex lerps
/// component-wise from `prev[i]` to `cur[i]`. Vertices appended past
/// `prev.len()` (newly-added points) anchor at `cur[0]` so they emerge
/// from the path's leading edge as `progress` advances.
///
/// Without one (fresh mount), the polyline terminates at
/// `floor(progress * len)` full vertices plus a partial segment toward
/// the next vertex, producing a left-to-right path sweep.
///
/// At `progress == 1.0` (or `prev.len() >= cur.len()` and equal) the
/// result equals `cur` exactly, so disabling animation reproduces
/// today's geometry.
fn animate_pixel_points(cur: &[Point], prev: &[Point], progress: f32) -> Vec<Point> {
    if cur.is_empty() || progress >= 1.0 - f32::EPSILON {
        return cur.to_vec();
    }

    if !prev.is_empty() {
        let anchor = cur[0];
        return cur
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let p = prev.get(i).copied().unwrap_or(anchor);
                Point {
                    x: p.x + (c.x - p.x) * progress,
                    y: p.y + (c.y - p.y) * progress,
                }
            })
            .collect();
    }

    let len = cur.len();
    let scaled = progress * len as f32;
    let len_visible = (scaled.floor() as usize).min(len);
    if len_visible >= len {
        return cur.to_vec();
    }

    let mut out: Vec<Point> = cur[..len_visible].to_vec();
    let partial_t = scaled - len_visible as f32;
    let next = cur[len_visible];
    if let Some(last_full) = len_visible.checked_sub(1).and_then(|i| cur.get(i)).copied() {
        out.push(Point {
            x: last_full.x + (next.x - last_full.x) * partial_t,
            y: last_full.y + (next.y - last_full.y) * partial_t,
        });
    } else {
        out.push(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_label_uses_the_next_clear_side_across_series() {
        let bounds = Rectangle::with_size(Size::new(180., 120.));
        let mut field = Field::new(bounds, bounds, vec![bounds], &[]);
        let point = Point::new(90., 60.);
        let size = Size::new(36., 12.);
        let choose = |field: &Field| automatic(point, size, PADDING, |r| field.available(r, bounds), Some(bounds));
        let above = choose(&field);
        assert_eq!(above.0, Position::Above);
        field.path(&[vec![Point::new(0., 42.), Point::new(180., 42.)]], 3.);
        let below = choose(&field);
        assert_eq!(below.0, Position::Below);
        field.reserve(below.1);
        let right = choose(&field);
        assert_eq!(right.0, Position::Right);
        assert!(field.available(right.1, bounds));
    }

    #[test]
    fn label_selection_preserves_source_indices_through_gaps_and_ties() {
        let points = [4., f64::NAN, 2., 4., 2., f64::NAN].map(Datum::y);
        let indices = |show| -> Vec<_> { selected(&points, show).map(|(index, _)| index).collect() };
        assert_eq!(indices(Show::Any), [0, 2, 3, 4]);
        assert_eq!(indices(Show::FirstOnly), [0]);
        assert!(indices(Show::LastOnly).is_empty());
        assert_eq!(indices(Show::FirstAndLast), [0]);
        assert_eq!(indices(Show::MinOnly), [2]);
        assert_eq!(indices(Show::MaxOnly), [0]);
        assert_eq!(indices(Show::MinMaxFirst), [0, 2]);
        assert_eq!(indices(Show::MinMaxLast), [3, 4]);
        assert_eq!(indices(Show::MinMaxAll), [0, 2, 3, 4]);
        assert_eq!(indices(Show::LastAndMinMax), [0, 2]);

        let values = [4., 2., 4., 5., 3.].map(Datum::y);
        let show = marker_selection(marker::Show::LastAndMinMax);
        let at = |count| selected(&values[..count], show).map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(at(5), [1, 3, 4]);
        assert_eq!(at(4), [1, 3]); // The last point is the maximum.
        assert_eq!(at(3), [0, 1, 2]); // Two different points share a value.
        assert_eq!(at(1), [0]);
    }

    #[test]
    fn single_extrema_follow_finite_values_across_gaps() {
        let points = [
            Datum::new(f64::NAN, -99.),
            Datum::y(f64::INFINITY),
            Datum::y(-8.),
            Datum::y(-2.),
            Datum::y(-9.),
        ];
        for (show, index) in [(marker::Show::MinOnly, 4), (marker::Show::MaxOnly, 3)] {
            let at = |count| {
                selected(&points[..count], marker_selection(show))
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>()
            };
            assert!(at(2).is_empty());
            assert_eq!(at(3), [2]);
            assert_eq!(at(5), [index]);
        }
    }

    #[test]
    fn interior_points_spend_only_the_inset_they_need() {
        assert_eq!(required(200., 1., 40.), 40.);
        assert_eq!(required(200., 0.5, 40.), 0.);
        assert_eq!(required(200., 0.8, 80.), 50.);
        assert_eq!(required(20., 1., 40.), 0., "the plot must not collapse");
    }

    #[test]
    fn default_up_bars_stay_hollow_on_any_surface() {
        use crate::core::Color;
        let ink = Color::WHITE;
        let resolve = |_: &crate::color::Color| Color::from_rgb(1.0, 0.0, 0.0);
        let plain = Paint::new(&crate::line::UpDown::new(), ink, resolve);
        assert_eq!(plain.up, None);
        assert_eq!((plain.down, plain.border), (ink, ink));
        let styled = Paint::new(&crate::line::UpDown::new().up(0x00ff00).down(0x0000ff), ink, resolve);
        assert_eq!(styled.up, Some(Color::from_rgb(1.0, 0.0, 0.0)));
        assert_eq!(styled.down, Color::from_rgb(1.0, 0.0, 0.0));
        assert_eq!(styled.border, ink);
    }

    #[test]
    fn traced_line_follows_the_null_policy() {
        let points = [
            Point::new(0.0, 50.0),
            Point::new(10.0, 40.0),
            Point::new(20.0, f32::NAN),
            Point::new(30.0, 30.0),
            Point::new(40.0, 20.0),
        ];
        assert_eq!(trace(&points, 100.0, Nulls::Gap, Interpolation::Linear).len(), 2);
        let connected = trace(&points, 100.0, Nulls::Connect, Interpolation::Linear);
        assert_eq!(connected.len(), 1);
        assert_eq!(connected[0].len(), 4);
        let zeroed = trace(&points, 100.0, Nulls::Zero, Interpolation::Linear);
        assert_eq!(zeroed[0][2], Point::new(20.0, 100.0));
        // A lone point between gaps strokes nothing.
        let lone = [
            Point::new(0.0, f32::NAN),
            Point::new(10.0, 5.0),
            Point::new(20.0, f32::NAN),
        ];
        assert!(trace(&lone, 100.0, Nulls::Gap, Interpolation::Monotone).is_empty());
    }

    const LABEL_WIDTH: f32 = 20.0;
    const LABEL_HEIGHT: f32 = 14.0;

    fn plot_bounds() -> Rectangle {
        Rectangle::new(Point::new(0.0, 0.0), crate::core::Size::new(400.0, 300.0))
    }

    #[test]
    fn compute_label_rect_above() {
        let point = Point::new(100.0, 100.0);
        let rect = compute_label_rect(point, LABEL_WIDTH, LABEL_HEIGHT, Position::Above);

        // Above: centered horizontally, above the point
        assert_eq!(rect.x, 90.0); // 100 - 20/2
        assert_eq!(rect.y, 100.0 - LABEL_HEIGHT - 6.0); // point.y - height - padding
        assert_eq!(rect.width, LABEL_WIDTH);
        assert_eq!(rect.height, LABEL_HEIGHT);
    }

    #[test]
    fn compute_label_rect_below() {
        let point = Point::new(100.0, 100.0);
        let rect = compute_label_rect(point, LABEL_WIDTH, LABEL_HEIGHT, Position::Below);

        // Below: centered horizontally, below the point
        assert_eq!(rect.x, 90.0); // 100 - 20/2
        assert_eq!(rect.y, 106.0); // point.y + padding
    }

    #[test]
    fn compute_label_rect_right() {
        let point = Point::new(100.0, 100.0);
        let rect = compute_label_rect(point, LABEL_WIDTH, LABEL_HEIGHT, Position::Right);

        // Right: to the right of point, centered vertically
        assert_eq!(rect.x, 106.0); // point.x + padding
        assert_eq!(rect.y, 100.0 - LABEL_HEIGHT / 2.0);
    }

    #[test]
    fn compute_label_rect_left() {
        let point = Point::new(100.0, 100.0);
        let rect = compute_label_rect(point, LABEL_WIDTH, LABEL_HEIGHT, Position::Left);

        // Left: to the left of point, centered vertically
        assert_eq!(rect.x, 100.0 - LABEL_WIDTH - 6.0); // point.x - width - padding
        assert_eq!(rect.y, 100.0 - LABEL_HEIGHT / 2.0);
    }

    #[test]
    fn find_best_placement_no_obstacles() {
        // Point in middle of chart, no line segments nearby
        let point = Point::new(100.0, 100.0);
        let segments: Vec<(Point, Point)> = vec![];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (pos, rect) = place_label(point, LABEL_WIDTH, LABEL_HEIGHT, &segments, &existing, &obstacles, None);

        // Should pick Above (first priority)
        assert_eq!(pos, Position::Above);
        assert_eq!(rect.x, 90.0);
    }

    #[test]
    fn find_best_placement_line_above_picks_below() {
        // Point with line going up - Above would intersect
        let point = Point::new(100.0, 100.0);
        // Line going from point upward
        let segments = vec![(point, Point::new(100.0, 50.0))];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (pos, _rect) = place_label(point, LABEL_WIDTH, LABEL_HEIGHT, &segments, &existing, &obstacles, None);

        // Above would intersect the vertical line, should pick Below
        assert_eq!(pos, Position::Below);
    }

    #[test]
    fn find_best_placement_with_axis_obstacles() {
        // Point at bottom-left corner with axis obstacles
        let point = Point::new(10.0, 190.0); // near bottom-left
        let segments: Vec<(Point, Point)> = vec![];
        let existing: Vec<Rectangle> = vec![];
        // Simulate left axis (x < 0) and bottom axis (y > 200)
        let obstacles = vec![
            Rectangle::new(Point::new(-50.0, 0.0), crate::core::Size::new(50.0, 200.0)), // left axis
            Rectangle::new(Point::new(0.0, 200.0), crate::core::Size::new(200.0, 30.0)), // bottom axis
        ];

        let (pos, rect) = place_label(
            point,
            LABEL_WIDTH,
            LABEL_HEIGHT,
            &segments,
            &existing,
            &obstacles,
            Some(plot_bounds()),
        );

        // Should find a valid position that doesn't hit obstacles
        // Verify rect doesn't intersect obstacles
        for obs in &obstacles {
            assert!(
                !crate::geometry::intersect::rects(rect, *obs),
                "rect {:?} should not intersect obstacle {:?}",
                rect,
                obs
            );
        }
        // Position should be Above or Right (not Below which hits bottom axis)
        assert!(pos == Position::Above || pos == Position::Right);
    }

    #[test]
    fn find_best_placement_at_origin_with_line_up() {
        // Point at bottom-left with line going up-right
        // The algorithm should find a valid position via search
        let point = Point::new(0.0, 200.0);
        let segments = vec![(point, Point::new(50.0, 150.0))];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (_pos, rect) = place_label(
            point,
            LABEL_WIDTH,
            LABEL_HEIGHT,
            &segments,
            &existing,
            &obstacles,
            Some(plot_bounds()),
        );

        // Should find a valid position (within bounds, no line intersection)
        assert!(rect.x >= 0.0, "rect.x should be >= 0");
        assert!(rect.y >= 0.0, "rect.y should be >= 0");
        // Verify it doesn't hit the line
        assert!(
            !crate::geometry::intersect::line_rect(point, Point::new(50.0, 150.0), rect),
            "rect should not intersect line"
        );
    }

    #[test]
    fn find_best_placement_steep_line_clears_above() {
        // Point with a mostly horizontal line - Above should work directly
        let point = Point::new(50.0, 200.0);
        let segments = vec![(point, Point::new(150.0, 190.0))];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (pos, _rect) = place_label(
            point,
            LABEL_WIDTH,
            LABEL_HEIGHT,
            &segments,
            &existing,
            &obstacles,
            Some(plot_bounds()),
        );

        // Above should clear the nearly-horizontal line with no search needed
        assert_eq!(pos, Position::Above);
    }

    #[test]
    fn find_best_placement_corner_finds_offset() {
        // Point at (0, 0) - truly cornered, needs search to escape
        let point = Point::new(5.0, 5.0); // small offset so we have room
        // Line going diagonally, blocking Above and Left
        let segments = vec![(Point::new(0.0, 0.0), Point::new(20.0, 20.0))];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (_pos, rect) = place_label(
            point,
            LABEL_WIDTH,
            LABEL_HEIGHT,
            &segments,
            &existing,
            &obstacles,
            Some(plot_bounds()),
        );

        // Should find some valid position
        assert!(rect.x >= 0.0);
        assert!(rect.y >= 0.0);
        assert!(
            !crate::geometry::intersect::line_rect(Point::new(0.0, 0.0), Point::new(20.0, 20.0), rect),
            "rect should not intersect line"
        );
    }

    #[test]
    fn find_best_placement_falls_back_clamped_when_search_fails() {
        // Force the spiral to fail for every candidate by making the label
        // wider than the plot bounds. Before clamping, the fallback returned
        // an Above rect centered on the data point, bleeding off the left
        // edge. Now the returned rect is clamped into bounds so the text
        // stays visible (even though it's no longer centered on the point).
        let bounds = plot_bounds();
        let point = Point::new(bounds.x + 5.0, 100.0);
        let wide_label = bounds.width + 20.0;
        let segments: Vec<(Point, Point)> = vec![];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (_pos, rect) = place_label(
            point,
            wide_label,
            LABEL_HEIGHT,
            &segments,
            &existing,
            &obstacles,
            Some(bounds),
        );

        // Label wider than bounds: clamp leaves it anchored at bounds.x.
        assert_eq!(rect.x, bounds.x);
        assert!(rect.y >= bounds.y);
        assert!(rect.y + rect.height <= bounds.y + bounds.height);
    }

    #[test]
    fn find_best_placement_at_left_edge_stays_in_bounds() {
        // Repro of the area_chart example: first data point of a stacked
        // series sits at plot_bounds.x = 0, and the label "150" needs to fit
        // inside bounds without bleeding off the left edge. The returned rect
        // must satisfy `rect.x >= bounds.x` so the text isn't clipped.
        let point = Point::new(0.0, 100.0);
        let label_width = 18.0; // "150" / "190" at ~6px per char
        let label_height = 14.0;
        // Two series' worth of segments, as area.rs builds via `all_segments`
        let segments = vec![
            (Point::new(0.0, 100.0), Point::new(60.0, 90.0)),
            (Point::new(0.0, 50.0), Point::new(60.0, 45.0)),
        ];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];
        let bounds = plot_bounds();

        let (_pos, rect) = place_label(
            point,
            label_width,
            label_height,
            &segments,
            &existing,
            &obstacles,
            Some(bounds),
        );

        assert!(
            rect.x >= bounds.x,
            "left edge label bled outside plot bounds: rect.x={}, bounds.x={}",
            rect.x,
            bounds.x
        );
        assert!(
            rect.x + rect.width <= bounds.x + bounds.width,
            "right edge of label bled outside plot bounds"
        );
    }

    #[test]
    fn find_best_placement_at_right_edge_stays_in_bounds() {
        // Mirror of the left-edge test for the last data point.
        let bounds = plot_bounds();
        let point = Point::new(bounds.x + bounds.width, 100.0);
        let label_width = 18.0;
        let label_height = 14.0;
        let segments = vec![
            (Point::new(bounds.x + bounds.width - 60.0, 90.0), point),
            (
                Point::new(bounds.x + bounds.width - 60.0, 45.0),
                Point::new(bounds.x + bounds.width, 50.0),
            ),
        ];
        let existing: Vec<Rectangle> = vec![];
        let obstacles: Vec<Rectangle> = vec![];

        let (_pos, rect) = place_label(
            point,
            label_width,
            label_height,
            &segments,
            &existing,
            &obstacles,
            Some(bounds),
        );

        assert!(
            rect.x + rect.width <= bounds.x + bounds.width,
            "right edge label bled outside plot bounds: rect.x={}, rect.width={}, bounds right={}",
            rect.x,
            rect.width,
            bounds.x + bounds.width
        );
        assert!(rect.x >= bounds.x, "left edge of label bled outside plot bounds");
    }

    #[test]
    fn find_best_placement_avoids_existing_labels() {
        let point = Point::new(100.0, 100.0);
        let segments: Vec<(Point, Point)> = vec![];
        // Existing label right where Above would go
        let existing = vec![Rectangle::new(
            Point::new(85.0, 75.0),
            crate::core::Size::new(30.0, 20.0),
        )];
        let obstacles: Vec<Rectangle> = vec![];

        let (pos, _rect) = place_label(point, LABEL_WIDTH, LABEL_HEIGHT, &segments, &existing, &obstacles, None);

        // Above overlaps existing, should pick Below
        assert_eq!(pos, Position::Below);
    }
}

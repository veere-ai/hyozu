use super::obstacles::Field;
use super::{AxisSide, Domain, Insets, geo, line, overlap, strip, to_pixel};
use crate::animation;
use crate::chart::labels;
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size};
use crate::design::Design;
use crate::line::marker::Shape;
use crate::mark::xy::CoordKind;
use crate::widget::canvas::{Frame, Path, Stroke};

use crate::core::text;
use crate::widget::renderer::geometry;

const STRIP_OUTLINE: f32 = 2.;
const SHARED_OUTLINE: f32 = 1.;

impl crate::Xy {
    fn strip_outline(&self) -> bool {
        self.strip_categories().is_some() && self.marker.shape == Shape::Circle && self.marker.stroke.is_none()
    }

    /// Includes the surface outline in packing, label clearance and hits.
    pub(crate) fn radius(&self, diameter: f32) -> f32 {
        let outline = if self.strip_outline() { STRIP_OUTLINE } else { 0. };
        line::radius(&self.marker, diameter + outline)
    }
}

/// State for Xy — stores pixel positions and resolved per-point sizes
pub struct State {
    pub(super) shares: Vec<Option<overlap::Share>>,
    /// Pixel coordinates for each point
    pub pixel_points: Vec<Point>,
    /// Resolved diameter per point, using `marker.size` for encoding misses.
    /// Label measurement, painting and hover share this one result.
    pub resolved_sizes: Vec<f32>,
    /// Pixel coordinates from the most recent layout before the current
    /// one, captured by [`crate::chart::Chart::diff`] when data changes
    /// so the next sweep can interpolate from previous positions to
    /// current positions. Empty on a fresh mount, in which case the
    /// animation collapses to a 0 → final-size scale-in at the final
    /// position.
    pub previous_pixel_points: Vec<Point>,
    /// Resolved per-marker diameters from the previous layout, paired
    /// 1:1 with `previous_pixel_points`. Captured by
    /// [`crate::chart::Chart::diff`] so the size-by encoding's
    /// pixel-space output lerps alongside positions.
    pub previous_resolved_sizes: Vec<f32>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
}

impl State {
    /// Number of observations in this mark and in the whole shared marker.
    /// A point with no coincident neighbors returns `None`.
    pub fn overlap_counts(&self, index: usize) -> Option<(usize, usize)> {
        let share = self.shares.get(index)?.as_ref()?;
        Some((share.count, share.total))
    }

    pub(crate) fn contains_angle(&self, index: usize, center: Point, cursor: Point) -> bool {
        self.shares
            .get(index)
            .copied()
            .flatten()
            .is_none_or(|s| s.contains(center, cursor))
    }
}

/// An Xy series that renders scatter charts.
pub struct Xy<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(crate) data: &'a crate::mark::xy::Xy,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out geometry.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Xy<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new Xy borrowing data
    pub fn new(data: &'a crate::mark::xy::Xy) -> Self {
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

    /// Returns the initial tree state for this Xy
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State>(),
            state: tree::State::new(State {
                shares: Vec::new(),
                pixel_points: Vec::new(),
                resolved_sizes: Vec::new(),
                previous_pixel_points: Vec::new(),
                previous_resolved_sizes: Vec::new(),
                tick: animation::Tick::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Xy state
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // Measurement reconciles the optional label layer.
    }

    /// Allocate a point-label layer only for labelled Cartesian series. Keep
    /// the original XY state and its source indices for hover and animation.
    pub(super) fn shape_labels(&self, tree: &mut Tree, renderer: &Renderer, design: Option<&dyn Design>) {
        let state = tree.state.downcast_mut::<State>();
        state.resolved_sizes = self.data.resolved_sizes(self.data.marker.size);
        state.shares.clear();

        if !self.has_labels() {
            tree.children.clear();
            return;
        }
        if tree.children.is_empty() {
            tree.children.push(line::State::<Renderer::Paragraph>::tree());
        }
        let labels = tree.children[0]
            .state
            .downcast_mut::<line::State<Renderer::Paragraph>>();
        labels.shape_labels(&self.data.points, self.data.data_label(), renderer, design);
        if self.data.summaries().is_empty() {
            tree.children.truncate(1);
        } else {
            if tree.children.len() == 1 {
                tree.children.push(strip::Summaries::<Renderer::Paragraph>::tree());
            }
            tree.children[1]
                .state
                .downcast_mut::<strip::Summaries<Renderer::Paragraph>>()
                .shape(self.data, renderer, design);
        }
    }

    pub(super) fn has_labels(&self) -> bool {
        self.data.data_label().is_some() || !self.data.summaries().is_empty()
    }

    fn summaries(tree: &Tree) -> Option<&strip::Summaries<Renderer::Paragraph>> {
        Some(tree.children.get(1)?.state.downcast_ref())
    }

    fn summaries_mut(tree: &mut Tree) -> Option<&mut strip::Summaries<Renderer::Paragraph>> {
        Some(tree.children.get_mut(1)?.state.downcast_mut())
    }

    fn labels(tree: &Tree) -> Option<&line::State<Renderer::Paragraph>> {
        Some(tree.children.first()?.state.downcast_ref())
    }

    pub(crate) fn visible_labels<'p>(&self, tree: &'p Tree) -> Option<&'p line::State<Renderer::Paragraph>> {
        let state = tree.state.downcast_ref::<State>();
        if self.animate && state.tick.progress() < 1. - f32::EPSILON {
            return None;
        }
        Self::labels(tree)
    }

    fn clearance(&self, state: &State, index: usize) -> f32 {
        (self.hit_radius(state, index, state.resolved_sizes[index]) + 1.).max(line::PADDING)
    }

    pub(super) fn min_insets(&self, tree: &Tree, size: Size, domain: &Domain) -> Insets {
        let Some(labels) = Self::labels(tree) else {
            return Insets::default();
        };
        let state = tree.state.downcast_ref::<State>();
        labels.min_insets(
            |i| self.data.coordinates(self.data.points[i]),
            self.data.data_label(),
            size,
            domain,
            |i| self.clearance(state, i),
        )
    }

    /// Keep the whole marker inside the frame while its center stays on
    /// the tick. Geographic points and zoom windows have their own clips.
    pub(super) fn marker_insets(&self, state: &State, size: Size, domain: &Domain) -> Insets {
        let mut insets = Insets::default();
        if self.data.coord_kind != CoordKind::Cartesian {
            return insets;
        }
        let unit = Rectangle::with_size(Size::new(1., 1.));
        for (i, (datum, &diameter)) in self.data.observations().zip(&state.resolved_sizes).enumerate() {
            let point = to_pixel(domain, unit, datum);
            insets.marker(size, point, self.hit_radius(state, i, diameter));
        }
        insets
    }

    pub(super) fn reserve(&self, tree: &Tree, field: &mut Field) {
        let state = tree.state.downcast_ref::<State>();
        for (i, (&point, &size)) in state.pixel_points.iter().zip(&state.resolved_sizes).enumerate() {
            if point.x.is_finite() && point.y.is_finite() && size.is_finite() {
                field.reserve(Rectangle::new(point, Size::ZERO).expand(self.hit_radius(state, i, size)));
            }
        }
        if let Some(summaries) = Self::summaries(tree) {
            summaries.reserve(field);
        }
    }

    pub(super) fn place_summaries(&self, tree: &mut Tree, field: &mut Field) {
        if let Some(summaries) = Self::summaries_mut(tree) {
            summaries.place(field);
        }
    }

    pub(super) fn place(&self, tree: &mut Tree, field: &mut Field) {
        let Some(child) = tree.children.first_mut() else { return };
        let state = tree.state.downcast_ref::<State>();
        let labels = child.state.downcast_mut::<line::State<Renderer::Paragraph>>();
        labels.place(self.data.data_label(), field, Some(&state.pixel_points), |_, i| {
            self.clearance(state, i)
        });
    }

    /// Position a standalone scatter and its labels. Charts share the
    /// measurement and collision passes with the other series.
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &Limits,
        domain: &Domain,
        rect: Rectangle,
        geo_plane: Option<&geo::Plane>,
    ) {
        self.shape_labels(tree, renderer, None);
        let mut overlaps = overlap::Layout::default();
        overlaps.collect(0, AxisSide::Primary, self.data, tree.state.downcast_mut());
        overlaps.place();
        self.project(tree, domain, rect, geo_plane);
        let mut strips = super::strip::Layout::default();
        strips.collect(self.data, tree.state.downcast_mut(), domain, rect);
        strips.place();
        if self.has_labels() {
            let bounds = Rectangle::with_size(limits.bounds());
            let mut field = Field::new(rect, bounds, vec![bounds], &[]);
            self.reserve(tree, &mut field);
            self.place(tree, &mut field);
            self.place_summaries(tree, &mut field);
        }
    }

    pub(super) fn project(&self, tree: &mut Tree, domain: &Domain, rect: Rectangle, geo_plane: Option<&geo::Plane>) {
        if let Some(summaries) = Self::summaries_mut(tree) {
            summaries.project(domain, rect, self.data.is_horizontal_strip());
        }
        let state = tree.state.downcast_mut::<State>();
        state.pixel_points = match self.data.coord_kind {
            CoordKind::Cartesian => self.data.observations().map(|p| to_pixel(domain, rect, p)).collect(),
            CoordKind::Geo => match geo_plane {
                Some(plane) => self
                    .data
                    .points
                    .iter()
                    .map(|p| plane.project_point(p.x as f32, p.y as f32))
                    .collect(),
                None => Vec::new(),
            },
        };
    }

    /// Draws the scatter chart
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
        let mut labels = labels::Layer::new(labels::Space::new(layout.bounds()));
        self.draw_with_labels(tree, renderer, theme, layout, color_offset, palette, &mut labels);
        labels.draw(renderer, _viewport);
    }

    /// Painting and pointer hits share animated centers and diameters.
    /// Enumerate before filtering gaps to preserve the original datum index.
    pub(crate) fn markers<'b>(&'b self, state: &'b State) -> impl Iterator<Item = (usize, Point, f32)> + 'b {
        (0..state.pixel_points.len()).filter_map(move |i| self.marker(state, i).map(|(center, size)| (i, center, size)))
    }

    /// The current geometry of a specific entry, keeping gaps in the source indices.
    pub(crate) fn marker(&self, state: &State, i: usize) -> Option<(Point, f32)> {
        let point = *state.pixel_points.get(i)?;
        let progress = if self.animate { state.tick.progress() } else { 1. };
        let diameter = state.resolved_sizes.get(i).copied().unwrap_or(self.data.marker.size);
        if !point.x.is_finite() || !point.y.is_finite() || !diameter.is_finite() {
            return None;
        }
        let (center, size) = if progress >= 1. {
            (point, diameter)
        } else if state.previous_pixel_points.is_empty() {
            animate_marker(point, diameter, None, None, progress)
        } else {
            let prev = state
                .previous_pixel_points
                .get(i)
                .copied()
                .unwrap_or(state.pixel_points[0]);
            let size = state.previous_resolved_sizes.get(i).copied().unwrap_or(0.);
            animate_marker(point, diameter, Some(prev), Some(size), progress)
        };
        (center.x.is_finite() && center.y.is_finite() && size.is_finite() && size > 0.).then_some((center, size))
    }

    pub(crate) fn hit_radius(&self, state: &State, index: usize, diameter: f32) -> f32 {
        if self.data.marker.stroke.is_none() && state.overlap_counts(index).is_some() {
            (diameter + SHARED_OUTLINE) / 2.
        } else {
            self.data.radius(diameter)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_with_labels<'p>(
        &self,
        tree: &'p Tree,
        renderer: &mut Renderer,
        theme: &(impl Design + ?Sized),
        layout: crate::core::Layout,
        color_offset: usize,
        palette: &crate::palette::Resolved,
        labels: &mut labels::Layer<'p, Renderer::Paragraph>,
    ) {
        let state = tree.state.downcast_ref::<State>();

        if state.pixel_points.is_empty() {
            return;
        }

        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();
        let roles = theme.semantic_seed(seed);

        let layout_bounds = layout.bounds();

        let color = if let Some(data_color) = self.data.color {
            data_color.resolve(background, text_pair, &roles, None)
        } else {
            palette.get(color_offset).resolve(background, text_pair, &seed, None)
        };

        let marker_config = &self.data.marker;
        let resolve = |c: crate::Color| c.resolve(background, text_pair, &roles, None);
        let marker_color = marker_config.color.map_or(color, resolve);
        let stroke = marker_config.stroke.map(resolve);
        let mut frame = Frame::new(renderer, layout_bounds.size());

        for (index, center, size) in self.markers(state) {
            let marker_color = self
                .data
                .strip_color(self.data.points[index].x as usize)
                .map_or(marker_color, resolve);
            let half = size / 2.0;

            let share = state.shares.get(index).copied().flatten();
            let path = if let Some(share) = share {
                let Some(path) = share.path(center, half) else { continue };
                path
            } else {
                line::build_marker_path(marker_config.shape, center, size)
            };

            // Apply the per-mark opacity multiplier on top of the resolved
            // fill alpha. Stroke keeps its full alpha so the outline reads
            // sharply over translucent fills (matches the bubble-map
            // convention this Xy path replaces).
            let fill_color = crate::core::Color {
                a: marker_color.a * self.data.opacity.clamp(0.0, 1.0),
                ..marker_color
            };

            if self.data.spherical && marker_config.shape == Shape::Circle {
                use crate::widget::renderer::geometry::{Gradient, gradient};
                let light = crate::core::Color {
                    a: fill_color.a,
                    ..crate::core::Color::WHITE
                };
                let dark = crate::core::Color {
                    a: fill_color.a,
                    ..crate::core::Color::BLACK
                };
                let radial =
                    gradient::Radial::new(Point::new(center.x - half * 0.32, center.y - half * 0.36), half * 1.36)
                        .add_stop(0., fill_color.mix(light, 0.8))
                        .add_stop(0.46, fill_color)
                        .add_stop(1., fill_color.mix(dark, 0.5));
                frame.fill(&path, Gradient::Radial(radial));
            } else if marker_config.shape != Shape::X {
                frame.fill(&path, fill_color);
            }

            // Stroke
            if let Some(stroke_color) = stroke {
                frame.stroke(
                    &path,
                    Stroke::default()
                        .with_width(marker_config.stroke_width)
                        .with_color(stroke_color),
                );
            } else if self.data.strip_outline() {
                frame.stroke(
                    &path,
                    Stroke::default().with_width(STRIP_OUTLINE).with_color(background),
                );
            } else if share.is_some() {
                frame.stroke(
                    &path,
                    Stroke::default().with_width(SHARED_OUTLINE).with_color(background),
                );
            } else if marker_config.shape == Shape::X {
                frame.stroke(
                    &path,
                    Stroke::default()
                        .with_width(marker_config.stroke_width.max(2.0))
                        .with_color(marker_color),
                );
            }
        }

        if let Some(summaries) = Self::summaries(tree)
            && (!self.animate || state.tick.progress() >= 1. - f32::EPSILON)
        {
            let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);
            let color = self.data.summary_color().unwrap_or_else(|| theme.summary_color());
            summaries.draw(
                &mut frame,
                resolve(color),
                resolve(theme.text_color()),
                translation,
                labels,
            );
        }

        if let Some(config) = self.data.data_label()
            && let Some(layer) = self.visible_labels(tree)
        {
            for &(point, edge) in &layer.leaders {
                frame.stroke(
                    &Path::line(point, edge),
                    Stroke::default().with_color(color).with_width(1.),
                );
            }
            layer.enqueue(config, theme, color, layout_bounds, labels);
        }

        let geometry = frame.into_geometry();
        renderer.with_translation(crate::core::Vector::new(layout_bounds.x, layout_bounds.y), |renderer| {
            renderer.draw_geometry(geometry);
        });
    }
}

/// Returns a marker's animated center point and diameter at the current
/// sweep progress.
///
/// With both `prev_pt` and `prev_size` provided (data change), the
/// center lerps component-wise from `prev_pt` to `cur_pt` and the
/// diameter lerps from `prev_size` to `cur_size`. Newly-added markers
/// (no entry at this index in the previous snapshot) pass `prev_pt =
/// Some(cur[0])` and `prev_size = Some(0.0)` so they emerge from the
/// path's leading edge and scale in like a fresh mount.
///
/// With neither provided (fresh mount), the center stays at `cur_pt`
/// and the diameter scales from `0` to `cur_size`.
///
/// At `progress == 1.0` the result equals `(cur_pt, cur_size)` exactly
/// in every branch, so disabling animation reproduces today's geometry.
fn animate_marker(
    cur_pt: Point,
    cur_size: f32,
    prev_pt: Option<Point>,
    prev_size: Option<f32>,
    progress: f32,
) -> (Point, f32) {
    if let (Some(prev_pt), Some(prev_size)) = (prev_pt, prev_size) {
        let x = prev_pt.x + (cur_pt.x - prev_pt.x) * progress;
        let y = prev_pt.y + (cur_pt.y - prev_pt.y) * progress;
        let size = prev_size + (cur_size - prev_size) * progress;
        (Point { x, y }, size)
    } else {
        (cur_pt, cur_size * progress)
    }
}

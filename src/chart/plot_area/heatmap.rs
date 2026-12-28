use std::cell::RefCell;

use super::choropleth::palette_to_continuous_stops;
use super::{Domain, to_pixel};
use crate::animation;
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::core::{Color, Point, Rectangle, Size};
use crate::data::Datum;
use crate::widget::canvas::{Frame, Path};
use crate::widget::renderer::geometry;

use crate::core::text::{self, paragraph};

/// Per-channel linear interpolation between `prev` and `cur`. At
/// `progress == 0.0` returns `prev`; at `1.0` returns `cur` exactly.
fn lerp_color(prev: Color, cur: Color, progress: f32) -> Color {
    Color {
        r: prev.r + (cur.r - prev.r) * progress,
        g: prev.g + (cur.g - prev.g) * progress,
        b: prev.b + (cur.b - prev.b) * progress,
        a: prev.a + (cur.a - prev.a) * progress,
    }
}

/// State for Heatmap - stores positioned cell rectangles, the cached
/// data-derived value range, and the per-cell fill colors written by
/// `draw` for animation snapshotting.
pub struct State<P>
where
    P: text::Paragraph,
{
    pub cell_rects: Vec<Rectangle>,
    /// Cell-value label paragraphs, one per cell index (row-major, mirroring
    /// `cell_rects`), shaped once in [`Heatmap::layout`] and rendered in
    /// [`Heatmap::draw`] via [`crate::core::text::Renderer::fill_paragraph`].
    /// Every potential label is shaped here regardless of whether the cell is
    /// large enough or the value finite; `draw` applies the same
    /// `show_labels` / `value.is_finite()` guards to decide which to render,
    /// so the index stays aligned with the cell order.
    pub labels: Vec<paragraph::Plain<P>>,
    /// Cached `(min, max)` of the heatmap's values resolved against the
    /// color scale's domain override. Theme-independent; computed in
    /// [`Heatmap::layout`] and read by [`Heatmap::draw`] so the gradient
    /// mapping doesn't re-walk `self.data.values` each frame.
    pub value_range: (f64, f64),
    /// Per-cell fill colors written by [`Heatmap::draw`] at the start of
    /// each repaint, paired 1:1 with [`Self::cell_rects`]. Read by
    /// [`crate::chart::Chart::diff`] to seed `previous_cell_colors`
    /// during a data-change replant. Lives in a [`RefCell`] because fill
    /// resolution is theme-dependent (the palette can reference seed
    /// slots) and only `draw` carries the theme — `layout` cannot bake
    /// fills without staling on a theme swap.
    pub cell_colors: RefCell<Vec<Color>>,
    /// Per-cell fill colors from the most recent draw before the
    /// current one, captured by [`crate::chart::Chart::diff`] when data
    /// changes so the next sweep can interpolate from previous fills to
    /// current fills. Empty on a fresh mount, in which case the
    /// animation collapses to an alpha fade-in at the final color.
    pub previous_cell_colors: Vec<Color>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
}

/// A Heatmap series that renders 2D grid cells colored by value.
pub struct Heatmap<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    pub(super) data: &'a crate::mark::heatmap::Heatmap,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out geometry.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Heatmap<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    /// Create a new Heatmap borrowing data.
    pub fn new(data: &'a crate::mark::heatmap::Heatmap) -> Self {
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

    /// Returns the initial tree state for this Heatmap.
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                cell_rects: Vec::new(),
                labels: Vec::new(),
                value_range: (0.0, 1.0),
                cell_colors: RefCell::new(Vec::new()),
                previous_cell_colors: Vec::new(),
                tick: animation::Tick::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Heatmap state.
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    /// Layout the heatmap - calculates cell positions and sizes, plus the
    /// data-derived value range. Per-cell fill colors are theme-dependent
    /// and resolve in [`Self::draw`] so a seed-based palette renders with
    /// the active theme's hues.
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        _limits: &Limits,
        domain: &Domain,
        rect: Rectangle,
        design: Option<&dyn crate::design::Design>,
    ) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        state.cell_rects.clear();

        let rows = self.data.rows();
        let cols = self.data.cols();

        state.value_range = self.data.value_range();

        if rows == 0 || cols == 0 {
            state.labels.clear();
            return;
        }

        let cell_width = rect.width / cols as f32;
        let cell_height = rect.height / rows as f32;

        for row in 0..rows {
            for col in 0..cols {
                let center = to_pixel(domain, rect, Datum::new(col as f64, row as f64));

                state.cell_rects.push(Rectangle {
                    x: center.x - cell_width / 2.0,
                    y: center.y - cell_height / 2.0,
                    width: cell_width,
                    height: cell_height,
                });
            }
        }

        self.shape_labels(state, renderer, rows, cols, design);
    }

    /// Shapes one cell-value label paragraph per cell index (row-major),
    /// theme-free (font is `Font::default`, size is the fixed 12 px baseline
    /// the draw pass also uses), so the text is laid out here and rendered in
    /// `draw` via `fill_paragraph`. Non-finite values keep a default (empty)
    /// paragraph; `draw` skips them — and any cell hidden by `show_labels` —
    /// with the same guards, so the index stays aligned with the cell order.
    fn shape_labels(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        rows: usize,
        cols: usize,
        design: Option<&dyn crate::design::Design>,
    ) {
        let hint_factor = renderer.hint_factor();
        let default_font = design
            .map(|d| d.data_label_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let default_size = design
            .and_then(|d| d.data_label_text().size)
            .map(|p| p.0)
            .unwrap_or(12.0);
        let cell_count = rows * cols;

        while state.labels.len() < cell_count {
            state.labels.push(paragraph::Plain::default());
        }
        state.labels.truncate(cell_count);

        if !self.data.show_labels {
            return;
        }

        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                let Some(content) = self.data.label_at(row, col) else {
                    continue;
                };
                let paragraph = &mut state.labels[idx];

                let _ = paragraph.update(text::Text {
                    content: &content,
                    bounds: Size::INFINITE,
                    size: crate::core::Pixels(default_size),
                    line_height: text::LineHeight::default(),
                    font: default_font,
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
            }
        }
    }

    /// Draws the heatmap cells and optional labels.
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
        _color_offset: usize,
        _palette: &crate::palette::Resolved,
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
            _color_offset,
            _palette,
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
        _color_offset: usize,
        _palette: &crate::palette::Resolved,
        labels: &mut crate::chart::labels::Layer<'p, Renderer::Paragraph>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let layout_bounds = layout.bounds();
        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();

        let rows = self.data.rows();
        let cols = self.data.cols();

        let mut cell_frame = Frame::new(renderer, layout_bounds.size());

        // Cell-label render list: `(cell index, anchor, color)`. Anchors are
        // layout-local (matching the cell rects) and offset by `layout_bounds`
        // at render time, drawn after the cell geometry so glyphs sit on top.
        let mut label_draws: Vec<(usize, Point, Color)> = Vec::new();

        // ── Resolve color scale ───────────────────────────────────
        // Theme-dependent (a palette referencing seed slots resolves
        // through the active theme's hues), so it stays in draw. The
        // mark resolves the palette, so the color bar samples the same one.
        let stops: Vec<Color> = palette_to_continuous_stops(&self.data.resolved_palette(), &seed);
        let transform = self.data.color.transform;
        let (v_min, v_max) = state.value_range;

        // ── Resolve target fill per cell ──────────────────────────
        // The cache is written to `state.cell_colors` so a subsequent
        // data-change replant in `chart::diff` can snapshot it onto the
        // post-rebuild tree's `previous_cell_colors`.
        let target_fills: Vec<Color> = (0..rows * cols)
            .map(|idx| {
                let row = idx / cols;
                let col = idx % cols;
                let value = self.data.get(row, col);
                let t = transform.map_to_unit(value, v_min, v_max).clamp(0.0, 1.0) as f32;
                // Non-finite value or domain produces a NaN `t`, which the
                // gradient sampler can propagate into the fill color. Treat
                // the cell as a gap (transparent) instead.
                if t.is_finite() {
                    crate::palette::sample_gradient(&stops, t)
                } else {
                    Color::TRANSPARENT
                }
            })
            .collect();

        // With a previous-draw snapshot (data change), each cell's fill
        // lerps per-channel from prev to cur. Without one (fresh mount),
        // the alpha component multiplies by progress so cells fade in
        // from fully transparent to their final color. With
        // `animate = false` progress pins to `1.0` and the rendered
        // color equals `target_fills[idx]` exactly.
        let progress = if !self.animate { 1.0 } else { state.tick.progress() };
        let animating = progress < 1.0 - f32::EPSILON;
        let has_prev = !state.previous_cell_colors.is_empty();

        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                let rect = &state.cell_rects[idx];
                let value = self.data.get(row, col);
                let cur_color = target_fills[idx];

                let cell_color = if has_prev {
                    let prev_color = state.previous_cell_colors.get(idx).copied().unwrap_or(cur_color);
                    lerp_color(prev_color, cur_color, progress)
                } else {
                    Color {
                        a: cur_color.a * progress,
                        ..cur_color
                    }
                };

                let path = Path::new(|builder| {
                    builder.rectangle(Point::new(rect.x, rect.y), Size::new(rect.width, rect.height));
                });
                cell_frame.fill(&path, cell_color);

                // Labels suppressed mid-sweep so they don't pop in over
                // cells that haven't reached their final color yet.
                if self.data.show_labels && !animating && value.is_finite() {
                    let label_color =
                        crate::color::Color::CONTRAST.resolve(cur_color, text_pair, &seed, Some(background));

                    // `fill_text` centered the glyph box on the cell center;
                    // `fill_paragraph` draws from the top-left, so shift the
                    // anchor by half the cached paragraph's `min_bounds` on
                    // each axis to reproduce Center/Center placement.
                    if let Some(paragraph) = state.labels.get(idx) {
                        let bounds = paragraph.min_bounds();
                        let anchor = Point::new(
                            rect.x + rect.width / 2.0 - bounds.width / 2.0,
                            rect.y + rect.height / 2.0 - bounds.height / 2.0,
                        );
                        label_draws.push((idx, anchor, label_color));
                    }
                }
            }
        }

        // Snapshot the resolved targets for the next replant to seed
        // `previous_cell_colors` from. Always written, regardless of
        // `self.animate`, so toggling animation on later still has a
        // valid baseline.
        *state.cell_colors.borrow_mut() = target_fills;

        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);

        let cell_geometry = cell_frame.into_geometry();
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(cell_geometry);
        });

        // Draw the cell-value labels on top via the cached paragraphs.
        for (idx, anchor, color) in label_draws {
            if let Some(paragraph) = state.labels.get(idx) {
                labels.push(paragraph.raw(), anchor + translation, color);
            }
        }
    }
}

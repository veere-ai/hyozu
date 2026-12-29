use super::{Domain, Insets, required, to_pixel};
use crate::animation;
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::core::{Rectangle, Size};
use crate::data::Datum;
use crate::mark::waterfall::EntryKind;
use crate::mark::waterfall::label::Position;
use crate::widget::canvas::{Frame, Path, Stroke};

use crate::core::text::{self, paragraph};
use crate::widget::renderer::geometry;

/// State for Waterfall — stores pre-calculated bar rectangles and running totals
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Data-label paragraphs, one per entry index (mirroring `rects`), shaped
    /// once in `layout` and rendered in `draw` via
    /// [`crate::core::text::Renderer::fill_paragraph`]. Entries with no label
    /// keep a default (empty) paragraph so the index stays aligned with the
    /// entry order; `draw` skips them with the same guards.
    pub labels: Vec<paragraph::Plain<P>>,
    /// Pixel rectangles for each bar
    pub rects: Vec<Rectangle>,
    /// The kind of each entry (for coloring)
    pub kinds: Vec<EntryKind>,
    /// Cumulative endpoint of each bar, x for rows and y for columns.
    pub tops: Vec<f32>,
    /// Measured label rectangles (None = no label drawn for that entry)
    pub label_rects: Vec<Option<Rectangle>>,
    /// Bar rectangles from the most recent layout before the current one,
    /// captured by [`crate::chart::Chart::diff`] when data changes so the
    /// next sweep can interpolate from previous bounds to current bounds.
    /// Empty on a fresh mount, in which case the animation collapses to a
    /// baseline-anchored grow-in.
    pub previous_rects: Vec<Rectangle>,
    /// Cumulative endpoints captured alongside [`Self::previous_rects`].
    pub previous_tops: Vec<f32>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
}

/// A Waterfall series that renders waterfall charts.
pub struct Waterfall<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(in crate::chart) data: &'a crate::mark::waterfall::Waterfall,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out geometry.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Waterfall<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new Waterfall borrowing data
    pub fn new(data: &'a crate::mark::waterfall::Waterfall) -> Self {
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

    /// Returns the initial tree state for this Waterfall
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                labels: Vec::new(),
                rects: Vec::new(),
                kinds: Vec::new(),
                tops: Vec::new(),
                label_rects: Vec::new(),
                previous_rects: Vec::new(),
                previous_tops: Vec::new(),
                tick: animation::Tick::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Waterfall state
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    /// Only outside labels need extra space. Measure from each cumulative
    /// endpoint, leaving any headroom already present in the domain intact.
    pub(super) fn min_insets(&self, state: &State<Renderer::Paragraph>, size: Size, domain: &Domain) -> Insets {
        let mut insets = Insets::default();
        if self
            .data
            .label
            .as_ref()
            .is_some_and(|label| label.position != Position::Above)
        {
            return insets;
        }
        let unit = Rectangle::with_size(Size::new(1., 1.));
        let horizontal = self.data.is_horizontal();
        for (step, paragraph) in self.data.steps().zip(&state.labels) {
            let Some((start, end)) = step else { continue };
            let start = value_pixel(domain, unit, horizontal, start);
            let end = value_pixel(domain, unit, horizontal, end);
            let bounds = paragraph.min_bounds();
            if bounds.width == 0. || !(0.0..=1.0).contains(&end) {
                continue;
            }
            let forward = end > start || (end == start && horizontal);
            let (edge, length, reach) = match (horizontal, forward) {
                (true, true) => (&mut insets.right, size.width, bounds.width),
                (true, false) => (&mut insets.left, size.width, bounds.width),
                (false, true) => (&mut insets.bottom, size.height, bounds.height),
                (false, false) => (&mut insets.top, size.height, bounds.height),
            };
            *edge = edge.max(required(length, if forward { end } else { 1. - end }, reach + GAP));
        }
        insets
    }

    /// Layout the waterfall — compute bar positions from running totals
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

        self.shape_labels(state, renderer, design);
        self.project(state, domain, rect);
    }

    pub(super) fn project(&self, state: &mut State<Renderer::Paragraph>, domain: &Domain, rect: Rectangle) {
        if self.data.entries.is_empty() {
            state.labels.clear();
            state.rects.clear();
            state.kinds.clear();
            state.tops.clear();
            state.label_rects.clear();
            return;
        }

        let horizontal = self.data.is_horizontal();
        let extent = if horizontal { rect.height } else { rect.width };
        let thickness = extent / self.data.entries.len() as f32 * self.data.size();
        state.rects.clear();
        state.kinds.clear();
        state.tops.clear();
        for (i, step) in self.data.steps().enumerate() {
            state.kinds.push(self.data.entries[i].kind);
            // A missing step keeps its source slot but cannot receive hits or connectors.
            let (from, to) = step.unwrap_or((f64::NAN, f64::NAN));
            let start = value_pixel(domain, rect, horizontal, from);
            let end = value_pixel(domain, rect, horizontal, to);
            let origin = start.min(end);
            let length = (end - start).abs();
            let index = i as f64;
            state.rects.push(if horizontal {
                let y = to_pixel(domain, rect, Datum::new(0., index)).y;
                Rectangle {
                    x: origin,
                    y: y - thickness / 2.,
                    width: length,
                    height: thickness,
                }
            } else {
                let x = to_pixel(domain, rect, Datum::x(index)).x;
                Rectangle {
                    x: x - thickness / 2.,
                    y: origin,
                    width: thickness,
                    height: length,
                }
            });
            state.tops.push(end);
        }

        state.label_rects = self.compute_label_rects(state);
    }

    /// Shapes one label paragraph per entry index, theme-free (font from the
    /// renderer default + the chart label's own family/weight/style), so the
    /// text is laid out here and rendered in `draw` via `fill_paragraph`.
    /// Entries with no resolvable label keep a default (empty) paragraph; the
    /// draw pass skips them with the same `resolve_label`/`show.allows` guards,
    /// so the index stays aligned with the entry order.
    pub(super) fn shape_labels(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        design: Option<&dyn crate::design::Design>,
    ) {
        let default_font = design
            .map(|d| d.data_label_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let hint_factor = renderer.hint_factor();
        let chart_label = self.data.label.as_ref();
        let default_size = design
            .and_then(|d| d.data_label_text().size)
            .map(|p| p.0)
            .unwrap_or(12.0);

        let entry_count = self.data.entries.len();
        while state.labels.len() < entry_count {
            state.labels.push(paragraph::Plain::default());
        }
        state.labels.truncate(entry_count);

        for (i, entry) in self.data.entries.iter().enumerate() {
            let paragraph = &mut state.labels[i];

            let visible = entry.value.is_finite()
                && chart_label.is_none_or(|label| label.show.allows(i, entry_count, entry.kind));
            let label = if visible {
                resolve_label(entry, chart_label)
            } else {
                None
            };
            let Some(text) = label else {
                if !paragraph.content().is_empty() {
                    *paragraph = paragraph::Plain::default();
                }
                continue;
            };

            let mut font = chart_label
                .map(|l| l.text.resolved_font(default_font))
                .unwrap_or(default_font);
            if let Some(w) = chart_label.and_then(|l| l.text.weight) {
                font.weight = w;
            }
            if let Some(s) = chart_label.and_then(|l| l.text.style) {
                font.style = s;
            }

            let _ = paragraph.update(text::Text {
                content: &text,
                bounds: Size::INFINITE,
                size: chart_label
                    .and_then(|label| label.text.size)
                    .unwrap_or_else(|| default_size.into()),
                line_height: text::LineHeight::default(),
                font,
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

    fn compute_label_rects<P: text::Paragraph>(&self, state: &State<P>) -> Vec<Option<Rectangle>> {
        let position = self.data.label.as_ref().map_or(Position::Above, |label| label.position);
        state
            .rects
            .iter()
            .zip(&state.tops)
            .zip(&state.labels)
            .map(|((rect, &end), paragraph)| {
                if !end.is_finite() || paragraph.content().is_empty() {
                    return None;
                }
                Some(label_bounds(
                    rect,
                    position,
                    self.data.is_horizontal(),
                    end,
                    paragraph.min_bounds(),
                ))
            })
            .collect()
    }

    /// Draws the waterfall chart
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
            0,
            &Default::default(),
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
        mark: usize,
        peers: &crate::chart::point::Entries,
        labels: &mut crate::chart::labels::Layer<'p, Renderer::Paragraph>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();

        if state.rects.is_empty() {
            return;
        }

        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();

        let layout_bounds = layout.bounds();
        let mut frame = Frame::new(renderer, layout_bounds.size());

        let roles = theme.semantic_seed(seed);

        let mut bar_colors: Vec<crate::core::Color> = Vec::with_capacity(state.rects.len());

        // Sweep in source order: each bar gets
        // its own local progress fraction so the staircase reveals itself
        // from the opening Total to the closing one, instead of every bar
        // animating in lockstep. Without staggering, tall Total bars
        // dominate the visible motion and the small Increase/Decrease bars
        // appear to flash in instantly. Each bar's window covers
        // `BAR_DURATION_FRACTION` of the total duration; consecutive bars
        // are offset by `step` so bar 0 spans `[0, BAR_DURATION_FRACTION]`
        // and the last bar finishes at `1.0`. `animating` stays gated on
        // the global progress so labels/connectors only appear once every
        // bar has settled. With `animate = false` progress pins to `1.0`
        // and the animated geometry equals `state.rects` / `state.tops`
        // exactly, reproducing today's geometry.
        const BAR_DURATION_FRACTION: f32 = 0.5;
        let progress = if !self.animate { 1.0 } else { state.tick.progress() };
        let animating = progress < 1.0 - f32::EPSILON;
        let n = state.rects.len();
        let step = if n > 1 {
            (1.0 - BAR_DURATION_FRACTION) / (n - 1) as f32
        } else {
            0.0
        };
        let local_progress = |i: usize| -> f32 {
            if !self.animate || n <= 1 {
                return progress;
            }
            ((progress - i as f32 * step) / BAR_DURATION_FRACTION).clamp(0.0, 1.0)
        };
        let horizontal = self.data.is_horizontal();
        let animated_rects: Vec<Rectangle> = state
            .rects
            .iter()
            .enumerate()
            .map(|(i, &rect)| {
                let progress = local_progress(i);
                if progress >= 1. {
                    return rect;
                }
                let prev = state
                    .previous_rects
                    .get(i)
                    .copied()
                    .filter(|r| r.x.is_finite() && r.y.is_finite());
                // The opposite edge from the projected tip is the step's actual base,
                // including a negative total or a reversed value axis.
                let tip = state.tops[i];
                let baseline = if horizontal {
                    if tip < rect.center_x() {
                        rect.x + rect.width
                    } else {
                        rect.x
                    }
                } else if tip > rect.center_y() {
                    rect.y
                } else {
                    rect.y + rect.height
                };
                super::bars::animate_rect(rect, prev, progress, horizontal, baseline)
            })
            .collect();

        // Draw bars
        for (index, (rect, entry)) in animated_rects.iter().zip(self.data.entries.iter()).enumerate() {
            let color = entry.fill().resolve(background, text_pair, &roles, None);
            bar_colors.push(color);

            if !rect.x.is_finite() || !rect.y.is_finite() || !rect.width.is_finite() || !rect.height.is_finite() {
                continue;
            }

            let path = Path::new(|builder| {
                builder.rectangle(
                    crate::core::Point::new(rect.x, rect.y),
                    crate::core::Size::new(rect.width, rect.height),
                );
            });
            frame.fill(&path, color);
            if !animating
                && rect.width > 0.
                && rect.height > 0.
                && peers.contains(&crate::chart::point::Entry::new(mark, 0, index))
            {
                super::bars::outline(&mut frame, rect, Default::default(), horizontal, (false, false));
            }
        }

        // Connector lines — suppressed mid-sweep so the running-total
        // interpretation doesn't read at intermediate bar heights, and
        // so a long horizontal line doesn't sit at the baseline before
        // the bars have grown into their final positions.
        if self.data.connector && animated_rects.len() > 1 && !animating {
            let connector_color = crate::core::Color {
                a: 0.4,
                ..text_pair.on_light
            };

            for i in 0..animated_rects.len() - 1 {
                let from_rect = &animated_rects[i];
                let to_rect = &animated_rects[i + 1];
                let end = state.tops[i];
                if !end.is_finite() || !state.tops[i + 1].is_finite() {
                    continue;
                }
                // Join the facing edges in either category order.
                let (start, finish) = if horizontal {
                    let (top, bottom) = if from_rect.y < to_rect.y {
                        (from_rect, to_rect)
                    } else {
                        (to_rect, from_rect)
                    };
                    (
                        crate::core::Point::new(end, top.y + top.height),
                        crate::core::Point::new(end, bottom.y),
                    )
                } else {
                    let (left, right) = if from_rect.x < to_rect.x {
                        (from_rect, to_rect)
                    } else {
                        (to_rect, from_rect)
                    };
                    (
                        crate::core::Point::new(left.x + left.width, end),
                        crate::core::Point::new(right.x, end),
                    )
                };
                let path = Path::line(start, finish);

                frame.stroke(&path, Stroke::default().with_width(1.0).with_color(connector_color));
            }
        }

        // Labels — suppressed mid-sweep so they don't pop in over bars
        // that haven't grown into their final positions yet. Background fills
        // go into the geometry frame; the text glyphs are drawn afterward via
        // the cached paragraphs (`fill_paragraph`) so they sit on top.
        let chart_label = self.data.label.as_ref();
        let position = chart_label.map_or(Position::Above, |label| label.position);
        let mut label_draws = Vec::new();
        if !animating {
            for (i, bounds) in state.label_rects.iter().enumerate() {
                let Some(bounds) = bounds else { continue };
                if let Some(fill_spec) = chart_label.and_then(|label| label.fill) {
                    // Keep the existing vertical label backing. Hit testing and
                    // collision detection always use the actual paragraph.
                    let lr = if horizontal {
                        *bounds
                    } else {
                        let size = chart_label
                            .and_then(|label| label.text.size)
                            .map_or_else(|| theme.data_label_text().size.map_or(12., |p| p.0), |p| p.0);
                        let extent = Size::new(
                            state.labels[i].content().len() as f32 * (size * 0.6) + 6.,
                            size * 1.2 + 4.,
                        );
                        label_bounds(&state.rects[i], position, horizontal, state.tops[i], extent)
                    };
                    let fill_resolved = fill_spec.resolve(background, text_pair, &seed, None);
                    let fill_path = Path::new(|b| {
                        b.rectangle(
                            crate::core::Point::new(lr.x, lr.y),
                            crate::core::Size::new(lr.width, lr.height),
                        );
                    });
                    frame.fill(&fill_path, fill_resolved);
                }

                let label_color_spec = chart_label
                    .and_then(|l| l.color)
                    .unwrap_or(crate::color::Color::CONTRAST);
                let label_color = match position {
                    Position::Above => label_color_spec.resolve(background, text_pair, &seed, None),
                    _ => label_color_spec.resolve(bar_colors[i], text_pair, &seed, Some(background)),
                };

                label_draws.push((i, bounds.position(), label_color));
            }
        }

        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);
        let geometry = frame.into_geometry();
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(geometry);
        });

        // Draw the data-label text on top via the cached paragraphs.
        for (i, anchor, color) in label_draws {
            if let Some(paragraph) = state.labels.get(i) {
                labels.push(paragraph.raw(), anchor + translation, color);
            }
        }
    }
}

/// Per-entry text overrides the optional formatter.
fn resolve_label(
    entry: &crate::mark::waterfall::Entry,
    chart_label: Option<&crate::mark::waterfall::Label>,
) -> Option<String> {
    entry
        .text
        .clone()
        .or_else(|| chart_label.map(|label| (label.format)(entry.value)))
        .filter(|text| !text.is_empty())
}

fn value_pixel(domain: &Domain, rect: Rectangle, horizontal: bool, value: f64) -> f32 {
    if !value.is_finite() {
        return f32::NAN;
    }
    if horizontal {
        to_pixel(domain, rect, Datum::x(value)).x
    } else {
        to_pixel(domain, rect, Datum::new(0., value)).y
    }
}

const GAP: f32 = 4.;

fn label_bounds(rect: &Rectangle, position: Position, horizontal: bool, end: f32, size: Size) -> Rectangle {
    use crate::core::alignment::{Horizontal, Vertical};
    use crate::mark::bar::label::Position as Slot;
    let slot = match position {
        Position::Above => Slot::Above,
        Position::End => Slot::End,
        Position::Center => Slot::Center,
        Position::Base => Slot::Base,
    };
    let negative = if horizontal {
        end < rect.center_x()
    } else {
        end > rect.center_y()
    };
    let (x, y, align_x, align_y, _) = super::bars::anchor(rect, slot, horizontal, negative, GAP);
    let x = match align_x {
        Horizontal::Left => x,
        Horizontal::Center => x - size.width / 2.,
        Horizontal::Right => x - size.width,
    };
    let y = match align_y {
        Vertical::Top => y,
        Vertical::Center => y - size.height / 2.,
        Vertical::Bottom => y - size.height,
    };
    Rectangle::new(crate::core::Point::new(x, y), size)
}

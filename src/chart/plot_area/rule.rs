use super::obstacles::Field;
use super::{Domain, line, to_pixel};
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size};
use crate::data::Datum;
use crate::mark::rule::RuleOrientation;
use crate::widget::canvas::{Frame, Path};

use crate::core::text::{self, paragraph};
use crate::widget::renderer::geometry;

/// State for Rule — stores pixel position and the shaped label paragraph.
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Pixel position of the rule line
    pub position: f32,
    /// Endpoints on the data rectangle. Empty outside the visible domain.
    pub segment: Option<(Point, Point)>,
    /// The stroke leaves the original surface intact under labels and markers.
    strokes: Vec<Path>,
    backed: bool,
    /// Final caption rectangle in the same coordinates as the stroke.
    pub label_rect: Option<Rectangle>,
    /// The reference-line label, shaped once in `layout` and rendered in
    /// `draw` via [`crate::core::text::Renderer::fill_paragraph`]. Empty
    /// (default) when the rule has no label configured.
    pub label: paragraph::Plain<P>,
}

/// A Rule series that renders reference lines.
pub struct Rule<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(super) data: &'a crate::mark::rule::Rule,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Rule<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new Rule borrowing data
    pub fn new(data: &'a crate::mark::rule::Rule) -> Self {
        Self {
            data,
            _marker: std::marker::PhantomData,
        }
    }

    fn line_color(&self, theme: &(impl crate::design::Design + ?Sized)) -> crate::core::Color {
        let background = theme.background_color();
        let text_pair = theme.text_pair();
        match self.data.color {
            Some(color) => color.resolve(background, text_pair, &theme.seed(), None),
            None => text_pair.resolve(background, None),
        }
    }

    pub(in crate::chart) fn visible(
        &self,
        tree: &Tree,
        design: &dyn crate::design::Design,
    ) -> Option<(&crate::mark::rule::Rule, crate::core::Color)> {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        if state.strokes.is_empty() || self.data.width <= 0. || !self.data.value.is_finite() {
            return None;
        }
        let color = self.line_color(design);
        (color.a > 0.).then_some((self.data, color))
    }

    /// Returns the initial tree state for this Rule
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                position: 0.0,
                segment: None,
                strokes: Vec::new(),
                backed: false,
                label_rect: None,
                label: paragraph::Plain::default(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Rule state
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    /// Layout the rule — convert value to pixel position and shape the label.
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &Limits,
        domain: &Domain,
        rect: crate::core::Rectangle,
        design: Option<&dyn crate::design::Design>,
    ) {
        self.project(tree, renderer, domain, rect, design);
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        let bounds = Rectangle::with_size(limits.bounds());
        let mut field = Field::new(rect, bounds, vec![bounds], &[]);
        self.reserve(state, &mut field);
        self.place(state, &mut field);
    }

    pub(super) fn project(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        domain: &Domain,
        rect: Rectangle,
        design: Option<&dyn crate::design::Design>,
    ) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();

        match self.data.orientation {
            RuleOrientation::Horizontal => {
                let pixel = to_pixel(domain, rect, Datum::new(0.0, self.data.value));
                state.position = pixel.y;
            }
            RuleOrientation::Vertical => {
                let pixel = to_pixel(domain, rect, Datum::new(self.data.value, 0.0));
                state.position = pixel.x;
            }
        }

        state.label_rect = None;
        state.segment = segment(self.data.orientation, state.position, rect);
        state.strokes.clear();
        if let Some((from, to)) = state.segment {
            state.strokes.push(Path::line(from, to));
        }

        // Shape the rule's label. The 11 px size is intrinsic to the mark;
        // the design supplies the font base (default font when the chart has
        // no design), so it is laid out here and drawn in `draw` via
        // `fill_paragraph` rather than reshaped every frame.
        if let Some(label_text) = &self.data.label {
            let default_font = design
                .map(|d| d.data_label_text().resolved_font(renderer.font()))
                .unwrap_or_else(|| renderer.font());
            let _ = state.label.update(text::Text {
                content: &self.data.caption(label_text),
                bounds: Size::INFINITE,
                size: 11.0.into(),
                line_height: text::LineHeight::default(),
                font: default_font,
                align_x: text::Alignment::Left,
                align_y: crate::core::alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::default(),
                hint_factor: renderer.hint_factor(),
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });
        }
    }

    pub(super) fn reserve(&self, state: &State<Renderer::Paragraph>, field: &mut Field) {
        if let Some((from, to)) = state.segment {
            field.stroke(from, to, self.data.width);
        }
    }

    pub(super) fn place(&self, state: &mut State<Renderer::Paragraph>, field: &mut Field) {
        if state.segment.is_none() || self.data.label.is_none() {
            return;
        }
        let size = state.label.min_bounds();
        if size.width <= 0. || size.height <= 0. {
            return;
        }
        state.label_rect = caption(field, self.data.orientation, state.position, self.data.width, size);
        if let Some(rect) = state.label_rect {
            state.backed = field.over_bar(rect);
            field.reserve(rect);
        }
    }

    /// Keep the rule at its true coordinate even where text or a point crosses it.
    pub(super) fn interrupt(
        &self,
        state: &mut State<Renderer::Paragraph>,
        labels: &[Rectangle],
        markers: &[line::Footprint],
    ) {
        let Some((from, to)) = state.segment else {
            return;
        };
        let Some(runs) = runs(from, to, self.data.width, labels, markers) else {
            return;
        };
        state.strokes.clear();
        if line::dash_segments(&self.data.style).is_empty() {
            state.strokes.push(Path::new(|builder| {
                for (start, end) in runs {
                    builder.move_to(start);
                    builder.line_to(end);
                }
            }));
        } else {
            // As in line::stroke_runs, separate paths prevent iced's
            // dasher from drawing the jump across a label.
            state.strokes.extend(runs.map(|(start, end)| Path::line(start, end)));
        }
    }

    /// Draws the rule line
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
        self.draw_with_labels(tree, renderer, theme, _style, layout, _cursor, _viewport, &mut labels);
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
        labels: &mut crate::chart::labels::Layer<'p, Renderer::Paragraph>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();

        if state.segment.is_none() {
            return;
        }

        let layout_bounds = layout.bounds();
        let mut frame = Frame::new(renderer, layout_bounds.size());

        let line_color = self.line_color(theme);
        let stroke = line::stroke(line_color, self.data.width, &self.data.style);
        for path in &state.strokes {
            frame.stroke(path, stroke.clone());
        }

        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);
        let geometry = frame.into_geometry();
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(geometry);
        });

        // Draw the label text on top of the line via the cached paragraph.
        if let Some(rect) = state.label_rect {
            labels.placed(
                state.label.raw(),
                rect + translation,
                line_color,
                state.backed.then(|| theme.background_color()),
            );
        }
    }
}

/// Visible pieces of an axis-aligned stroke, in increasing screen
/// coordinates. None leaves the original path (and its dash pattern) intact.
pub(super) fn runs(
    from: Point,
    to: Point,
    width: f32,
    labels: &[Rectangle],
    markers: &[line::Footprint],
) -> Option<impl Iterator<Item = (Point, Point)> + use<>> {
    let (orientation, position) = if from.y == to.y {
        (RuleOrientation::Horizontal, from.y)
    } else {
        (RuleOrientation::Vertical, from.x)
    };
    let along = move |point: Point| match orientation {
        RuleOrientation::Horizontal => point.x,
        RuleOrientation::Vertical => point.y,
    };
    let (from, to) = if along(from) <= along(to) {
        (from, to)
    } else {
        (to, from)
    };
    let mut gaps: Vec<_> = labels
        .iter()
        .filter_map(|rect| segment(orientation, position, rect.expand(width / 2. + 1.)))
        .chain(
            markers
                .iter()
                .filter_map(|marker| marker_gap(orientation, position, width, marker)),
        )
        .filter(|&(start, end)| along(start) < along(to) && along(end) > along(from))
        .collect();
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_unstable_by(|a, b| along(a.0).total_cmp(&along(b.0)));
    let mut cursor = from;
    let runs = gaps.into_iter().chain([(to, to)]).filter_map(move |(start, end)| {
        let run = (along(cursor) < along(start)).then_some((cursor, start));
        if along(cursor) < along(end) {
            cursor = end;
        }
        run
    });
    Some(runs)
}

fn marker_gap(
    orientation: RuleOrientation,
    position: f32,
    width: f32,
    marker: &line::Footprint,
) -> Option<(Point, Point)> {
    let center = marker.center;
    let offset = match orientation {
        RuleOrientation::Horizontal => center.y,
        RuleOrientation::Vertical => center.x,
    };
    // Intersect the near edge of the stroke with the ring. A bounding
    // square would erase too much of a rule passing near a circle's edge.
    let distance = ((position - offset).abs() - width / 2.).max(0.);
    if distance >= marker.radius || !marker.radius.is_finite() || !center.x.is_finite() || !center.y.is_finite() {
        return None;
    }
    let half = if marker.shape == crate::line::marker::Shape::Circle {
        (marker.radius.powi(2) - distance.powi(2)).sqrt()
    } else {
        marker.radius
    } + 1.;
    Some(match orientation {
        RuleOrientation::Horizontal => (
            Point::new(center.x - half, position),
            Point::new(center.x + half, position),
        ),
        RuleOrientation::Vertical => (
            Point::new(position, center.y - half),
            Point::new(position, center.y + half),
        ),
    })
}

fn segment(orientation: RuleOrientation, position: f32, rect: Rectangle) -> Option<(Point, Point)> {
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    match orientation {
        RuleOrientation::Horizontal if (rect.y..=bottom).contains(&position) => {
            Some((Point::new(rect.x, position), Point::new(right, position)))
        }
        RuleOrientation::Vertical if (rect.x..=right).contains(&position) => {
            Some((Point::new(position, rect.y), Point::new(position, bottom)))
        }
        _ => None,
    }
}

/// Slide the caption along the stroke before trying its opposite side.
/// Only use intact pieces of a broken axis, in order from the default end.
fn caption(field: &Field, orientation: RuleOrientation, position: f32, width: f32, size: Size) -> Option<Rectangle> {
    // Search both sides with the usual padding first. A second rule can
    // leave room for the measured caption but not all four pixels of air.
    let clearance = width / 2. + 1.;
    let preferred = 4_f32.max(clearance);
    let compact = (clearance < preferred).then_some(clearance);
    let horizontal = orientation == RuleOrientation::Horizontal;
    let mut fallback = None;
    for (gap, opposite) in [preferred]
        .into_iter()
        .chain(compact)
        .flat_map(|gap| [(gap, false), (gap, true)])
    {
        for i in 0..field.clips.len() {
            let clip = field.clips[if horizontal { field.clips.len() - 1 - i } else { i }];
            let Some(data) = field.data.intersection(&clip) else {
                continue;
            };
            if segment(orientation, position, data).is_none() {
                continue;
            }
            let room = if horizontal {
                data.width - size.width
            } else {
                data.height - size.height
            };
            if !room.is_finite() || room < 0. {
                continue;
            }
            let inset = 4_f32.min(room);
            let span = room - inset;
            let steps = (span / 2.).ceil() as usize;
            for step in 0..=steps {
                let offset = inset + (step as f32 * 2.).min(span);
                let origin = if horizontal {
                    let y = if opposite {
                        position + gap
                    } else {
                        position - gap - size.height
                    };
                    Point::new(data.x + data.width - offset - size.width, y)
                } else {
                    let x = if opposite {
                        position - gap - size.width
                    } else {
                        position + gap
                    };
                    Point::new(x, data.y + offset)
                };
                let rect = Rectangle::new(origin, size);
                if !field.available(rect, clip) {
                    continue;
                }
                if !field.over_bar(rect.expand(1.)) {
                    return Some(rect);
                }
                fallback.get_or_insert(rect);
            }
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_only_clears_the_chord_it_crosses() {
        let ring = line::Footprint {
            center: Point::new(20., 30.),
            radius: 5.,
            shape: crate::line::marker::Shape::Circle,
        };
        // The near edge of a 2 px stroke is 4 px off center. A 3 px
        // half-chord needs only 4 px of clearance including the 1 px gap.
        assert_eq!(
            marker_gap(RuleOrientation::Horizontal, 35., 2., &ring),
            Some((Point::new(16., 35.), Point::new(24., 35.)))
        );
        assert_eq!(marker_gap(RuleOrientation::Horizontal, 36., 2., &ring), None);
        assert_eq!(marker_gap(RuleOrientation::Vertical, 13.75, 2., &ring), None);
    }

    #[test]
    fn close_parallel_rules_leave_the_caption_clear_of_both_strokes() {
        let data = Rectangle::with_size(Size::new(316., 186.));
        let mut field = Field::new(data, data, vec![data], &[]);
        let horizontal = RuleOrientation::Horizontal;
        let size = Size::new(61., 11. * 1.375);
        // A series blocks the upper side. The lower side has less
        // than the usual caption padding before the zero reference.
        for (y, width) in [(50., 2.), (56., 1.5), (74.6, 1.)] {
            let (start, end) = segment(horizontal, y, data).expect("visible stroke");
            field.stroke(start, end, width);
        }
        let label = caption(&field, horizontal, 56., 1.5, size).expect("fits between rules");
        assert!(label.y >= 56. + 0.75 + 1.);
        assert!(label.y + label.height < 74.6 - 0.5);
        assert!(field.available(label, data));
        assert!(caption(&field, horizontal, 56., 1.5, Size::new(61., 18.)).is_none());
    }

    #[test]
    fn crossing_rules_and_competing_captions_share_the_clear_side() {
        let data = Rectangle::new(Point::new(12., 4.), Size::new(140., 104.));
        let mut field = Field::new(data, data, vec![data], &[]);
        let horizontal = RuleOrientation::Horizontal;
        let vertical = RuleOrientation::Vertical;
        let size = Size::new(32., 12.);
        for (direction, at) in [(horizontal, 32.), (vertical, 124.)] {
            let (start, end) = segment(direction, at, data).expect("visible rule");
            field.stroke(start, end, 2.);
        }
        let first = caption(&field, horizontal, 32., 2., size).expect("above left of crossing");
        assert!(first.x + first.width < 123.);
        assert!(first.y + first.height < 32.);
        field.reserve(first);
        let second = caption(&field, horizontal, 32., 2., size).expect("another position");
        assert!(field.available(second, data));
        field.reserve(second);
        let third = caption(&field, vertical, 124., 2., size).expect("left of vertical");
        assert!(third.x + third.width < 124.);
        assert!(field.available(third, data));
        assert_eq!(segment(horizontal, 0., data), None);
        assert_eq!(segment(vertical, f32::NAN, data), None);
        field.reserve(data);
        assert_eq!(caption(&field, vertical, 124., 2., size), None, "no room clear of text");
    }
}

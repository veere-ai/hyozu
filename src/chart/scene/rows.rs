//! Bottom-axis readings use the final mark projection, independently of
//! tick selection, tick formatting and the position of the axis spine.

use crate::chart::{guide, plot_area};
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, Size, Vector, alignment, text};
use crate::{Color, Datum, Design, axis, scale};

const HEADING_GAP: f32 = 8.;
const TICK_GAP: f32 = 6.;
const GAP: f32 = 2.;

pub struct Measured<P> {
    lines: Vec<Line<P>>,
    heading: f32,
    before: f32,
    after: f32,
    height: f32,
}

struct Line<P> {
    heading: Option<P>,
    values: Vec<(f64, P)>,
    color: Option<Color>,
    height: f32,
}

/// Every paragraph in a group that fits in its reserved space.
pub struct Placed<P> {
    entries: Vec<Entry<P>>,
}

struct Entry<P> {
    paragraph: P,
    offset: Vector,
    color: Option<Color>,
}

impl<P: text::Paragraph + 'static> Measured<P> {
    pub fn new(
        rows: &[axis::Row],
        renderer: &impl text::Renderer<Paragraph = P>,
        design: Option<&dyn Design>,
        bounds: axis::Bounds,
        mapping: scale::Mapping,
        room: Size,
    ) -> Option<Self> {
        let base = design.map(Design::axis_text).unwrap_or_default();
        let mut group = Self {
            lines: Vec::with_capacity(rows.len()),
            heading: 0.,
            before: 0.,
            after: 0.,
            height: TICK_GAP,
        };
        for row in rows {
            let style = row.text.or(&base);
            let size = style.resolved_size(12.);
            if !size.is_finite() || size <= 0. {
                return None;
            }
            let font = style.resolved_font(renderer.font());
            let shape = |content: &str| {
                P::with_text(text::Text {
                    content,
                    bounds: Size::INFINITE,
                    size: size.into(),
                    line_height: text::LineHeight::default(),
                    font,
                    align_x: text::Alignment::Left,
                    align_y: alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                    ellipsis: text::Ellipsis::None,
                    hint_factor: renderer.hint_factor(),
                    font_features: Vec::new(),
                    font_variations: Vec::new(),
                    letter_spacing: Default::default(),
                    weight: None,
                })
            };
            let heading = row.heading.as_deref().filter(|s| !s.is_empty()).map(shape);
            let mut height = size;
            if let Some(label) = &heading {
                group.heading = group.heading.max(label.min_bounds().width + HEADING_GAP);
                height = height.max(label.min_bounds().height);
            }

            // Sort the observations themselves so a blank cannot hide an
            // ambiguous X. Only text that will draw consumes horizontal space.
            let mut visible = Vec::new();
            for (x, value) in &row.values {
                if !x.is_finite() {
                    return None;
                }
                if (bounds.min()..=bounds.max()).contains(x) && !mapping.gap.is_some_and(|gap| gap.contains(*x)) {
                    visible.push((*x, value));
                }
            }
            visible.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            if visible.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                return None;
            }
            if mapping.order == axis::Order::Reverse {
                visible.reverse();
            }
            let mut values = Vec::new();
            // A dense source can have far more observations than there
            // are pixels. Stop shaping once even a packed row cannot fit.
            let mut width = group.heading;
            for (x, value) in visible {
                if !value.is_empty() {
                    let paragraph = shape(value);
                    width += paragraph.min_bounds().width;
                    if width > room.width {
                        return None;
                    }
                    width += GAP;
                    height = height.max(paragraph.min_bounds().height);
                    values.push((x, paragraph));
                }
            }
            if let Some((_, first)) = values.first() {
                group.before = group.before.max(first.min_bounds().width / 2.);
            }
            if let Some((_, last)) = values.last() {
                group.after = group.after.max(last.min_bounds().width / 2.);
            }
            if !group.lines.is_empty() {
                group.height += GAP;
            }
            group.height += height;
            if group.height >= room.height {
                return None;
            }
            group.lines.push(Line {
                heading,
                values,
                color: row.color,
                height,
            });
        }
        Some(group)
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Both vertical axes can share their gutters with the row ends.
    pub fn reach(&self) -> (f32, f32) {
        (self.heading + self.before, self.after)
    }

    pub fn place(
        self,
        domain: &plot_area::Domain,
        rect: Rectangle,
        bottom: &mut Tree,
        budget: f32,
        ticks: Option<&Tree>,
    ) -> Option<Placed<P>> {
        // A narrower final axis can have taller labels than the first pass.
        if rect.width <= 0. || rect.height <= 0. || bottom.size.height + self.height > budget {
            return None;
        }
        // The shortened plot must still hold the vertical guide. Its
        // children are centered on the final tick positions.
        if let Some(axis) = ticks {
            let state = axis.state.downcast_ref::<guide::State<P>>();
            if axis.children.len() < state.label_info.len()
                || axis.children.windows(2).any(|pair| {
                    let [a, b] = [&pair[0], &pair[1]];
                    (a.translation.y - b.translation.y).abs() < (a.size.height + b.size.height) / 2.
                })
            {
                return None;
            }
        }
        let state = bottom.state.downcast_ref::<guide::State<P>>();
        let title = state.title.as_ref().map_or(0., guide::title::Fitted::band);
        let mut top = budget - self.height - title + TICK_GAP;
        let mut entries = Vec::new();
        for line in self.lines {
            let color = line.color;
            if let Some(paragraph) = line.heading {
                let x = -self.before - HEADING_GAP - paragraph.min_bounds().width;
                entries.push(Entry {
                    paragraph,
                    offset: Vector::new(x, top),
                    color,
                });
            }
            let mut next = -self.before;
            for (x, paragraph) in line.values {
                let center = plot_area::to_pixel(domain, rect, Datum::new(x, domain.y.min)).x;
                let width = paragraph.min_bounds().width;
                let left = center - width / 2.;
                if !left.is_finite() || left < next {
                    return None;
                }
                next = left + width + GAP;
                entries.push(Entry {
                    paragraph,
                    offset: Vector::new(left, top),
                    color,
                });
            }
            top += line.height + GAP;
        }
        bottom.size.height = budget;
        Some(Placed { entries })
    }
}

impl<P: text::Paragraph> Placed<P> {
    pub fn draw(
        &self,
        renderer: &mut impl text::Renderer<Paragraph = P>,
        design: &(impl Design + ?Sized),
        origin: Point,
        viewport: &Rectangle,
    ) {
        let seed = design.seed();
        let background = design.background_color();
        let pair = design.text_pair();
        for entry in &self.entries {
            let ink = entry
                .color
                .unwrap_or_else(|| design.text_color())
                .resolve(background, pair, &seed, None);
            renderer.fill_paragraph(&entry.paragraph, origin + entry.offset, ink, *viewport);
        }
    }
}

//! Separate close observations within each category after projection. The
//! original data stays in source order for labels, selection and hit testing.

use super::obstacles::Field;
use super::{Domain, annotation, line, to_pixel, xy};
use crate::chart::labels;
use crate::core::text::{self, paragraph};
use crate::core::widget::{Tree, tree};
use crate::core::{Color, Point, Rectangle, Vector};
use crate::data::Datum;
use crate::design::Design;
use crate::mark::text::TextAlign;
use crate::widget::canvas::{Frame, LineCap, Path, Stroke};
use crate::widget::renderer::geometry;

#[derive(Default)]
pub(super) struct Layout<'a> {
    dots: Vec<Dot<'a>>,
}

struct Dot<'a> {
    category: &'a mut f32,
    value: f32,
    radius: f32,
    band: f32,
}

impl<'a> Layout<'a> {
    pub fn collect(&mut self, mark: &crate::Xy, state: &'a mut xy::State, domain: &Domain, rect: Rectangle) {
        if mark.strip_categories().is_none() {
            return;
        }
        let horizontal = mark.is_horizontal_strip();
        let band = if horizontal {
            rect.height / (domain.y.max - domain.y.min) as f32
        } else {
            rect.width / (domain.x.max - domain.x.min) as f32
        };
        let visible = rect.expand(0.01);
        for (center, &size) in state.pixel_points.iter_mut().zip(&state.resolved_sizes) {
            if size > 0. && size.is_finite() && visible.contains(*center) {
                let (category, value) = if horizontal {
                    (&mut center.y, center.x)
                } else {
                    (&mut center.x, center.y)
                };
                self.dots.push(Dot {
                    category,
                    value,
                    radius: line::radius(mark.marker(), size),
                    band,
                });
            }
        }
    }

    pub fn place(mut self) {
        // Stable ties follow series and source order. Each connected set
        // of overlapping spans on the value axis is packed independently.
        self.dots.sort_by(|a, b| {
            a.category
                .total_cmp(b.category)
                .then_with(|| (a.value - a.radius).total_cmp(&(b.value - b.radius)))
        });
        let mut remaining = self.dots.as_mut_slice();
        while let Some(first) = remaining.first() {
            let mut edge = first.value + first.radius;
            let mut end = 1;
            for dot in &remaining[1..] {
                if dot.category != first.category || dot.value - dot.radius >= edge {
                    break;
                }
                edge = edge.max(dot.value + dot.radius);
                end += 1;
            }
            let (group, rest) = remaining.split_at_mut(end);
            if group.len() > 1 {
                spread(group);
            }
            remaining = rest;
        }
    }
}

fn spread(dots: &mut [Dot<'_>]) {
    // Reuse a lane only once its previous dot is at least a diameter
    // away. A sliding window bounds the work even for thousands of ties.
    dots.sort_by(|a, b| a.value.total_cmp(&b.value));
    let diameter = 2. * dots.iter().map(|d| d.radius).fold(0., f32::max);
    let mut first = 0;
    let mut lanes = 1;
    for (i, dot) in dots.iter().enumerate() {
        while first < i && dot.value - dots[first].value >= diameter {
            first += 1;
        }
        lanes = lanes.max(i + 1 - first);
    }
    let span = (lanes - 1) as f32;
    let step = (diameter + 1.).min(dots[0].band * 0.8 / span);
    for (i, dot) in dots.iter_mut().enumerate() {
        *dot.category += ((i % lanes) as f32 - span / 2.) * step;
    }
}

/// Category summaries are annotations, not extra data points. Their
/// geometry participates in the same collision pass as ordinary labels.
pub(super) struct Summaries<P: text::Paragraph> {
    items: Vec<Summary<P>>,
}

struct Summary<P: text::Paragraph> {
    value: Datum,
    caption: paragraph::Plain<P>,
    tick: Option<(Point, Point)>,
    label: Option<Rectangle>,
}

impl<P: text::Paragraph + 'static> Summaries<P> {
    pub fn tree() -> Tree {
        Tree {
            tag: tree::Tag::of::<Self>(),
            state: tree::State::new(Self { items: Vec::new() }),
            ..Tree::empty()
        }
    }

    pub fn shape(
        &mut self,
        mark: &crate::Xy,
        renderer: &impl text::Renderer<Paragraph = P>,
        design: Option<&dyn Design>,
    ) {
        let style = design.map(|d| d.data_label_text()).unwrap_or_default();
        let font = style.resolved_font(renderer.font());
        let mut used = 0;
        for (index, entry) in mark.summaries().iter().enumerate() {
            let Some((value, label)) = entry else { continue };
            let value = mark.coordinates(Datum::new(index as f64, *value));
            if self.items.len() == used {
                self.items.push(Summary {
                    value,
                    caption: paragraph::Plain::default(),
                    tick: None,
                    label: None,
                });
            }
            let item = &mut self.items[used];
            item.value = value;
            annotation::shape(
                &mut item.caption,
                Some(label),
                style.resolved_size(11.),
                font,
                None,
                TextAlign::Left,
                renderer,
            );
            used += 1;
        }
        self.items.truncate(used);
    }

    pub fn project(&mut self, domain: &Domain, rect: Rectangle, horizontal: bool) {
        let band = if horizontal {
            rect.height / (domain.y.max - domain.y.min) as f32
        } else {
            rect.width / (domain.x.max - domain.x.min) as f32
        };
        let half = (band * 0.35).min(32.);
        for item in &mut self.items {
            item.label = None;
            let center = to_pixel(domain, rect, item.value);
            item.tick = (half >= 1. && rect.expand(0.01).contains(center)).then(|| {
                let delta = if horizontal {
                    Vector::new(0., half)
                } else {
                    Vector::new(half, 0.)
                };
                (center - delta, center + delta)
            });
        }
    }

    pub fn reserve(&self, field: &mut Field) {
        for (from, to) in self.items.iter().filter_map(|item| item.tick) {
            field.stroke(from, to, 2.);
        }
    }

    pub fn place(&mut self, field: &mut Field) {
        for item in &mut self.items {
            let Some((a, b)) = item.tick else { continue };
            let size = item.caption.min_bounds();
            if size.width <= 0. {
                continue;
            }
            let center = Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let Some(clip) = field.clip(center).and_then(|clip| clip.intersection(&field.data)) else {
                continue;
            };
            // Prefer the leading end, then the other three corners. In
            // crowded strips keep the tick even when no caption fits.
            let candidates = if a.x == b.x {
                [a.y, b.y, center.y].map(|y| {
                    let y = (y - size.height / 2.).clamp(clip.y, (clip.y + clip.height - size.height).max(clip.y));
                    [Point::new(a.x + 5., y), Point::new(a.x - 5. - size.width, y)]
                })
            } else {
                [b.x, a.x, center.x].map(|x| {
                    let x = (x - size.width / 2.).clamp(clip.x, (clip.x + clip.width - size.width).max(clip.x));
                    [Point::new(x, a.y - 5. - size.height), Point::new(x, a.y + 5.)]
                })
            };
            item.label = candidates
                .into_iter()
                .flatten()
                .map(|p| Rectangle::new(p, size))
                .find(|rect| field.available(*rect, clip));
            if let Some(rect) = item.label {
                field.label(rect.expand(1.));
            }
        }
    }

    pub fn draw<'a, R: geometry::Renderer>(
        &'a self,
        frame: &mut Frame<R>,
        color: Color,
        caption: Color,
        translation: Vector,
        labels: &mut labels::Layer<'a, P>,
    ) {
        let stroke = Stroke::default()
            .with_color(color)
            .with_width(2.)
            .with_line_cap(LineCap::Round);
        for item in &self.items {
            if let Some((from, to)) = item.tick {
                frame.stroke(&Path::line(from, to), stroke.clone());
            }
            if let Some(rect) = item.label {
                labels.placed(item.caption.raw(), rect + translation, caption, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Range;
    use super::*;
    use crate::core::Size;
    use crate::core::renderer::{Headless, Settings};
    use crate::widget::Renderer;
    use iced::futures::executor;

    #[test]
    fn strip_summary_labels_avoid_ink_or_yield_to_the_tick() {
        let renderer = executor::block_on(Renderer::new(Settings::default(), Some("software"))).expect("renderer");
        let strip = crate::xy([(0., 3.), (0., 7.)])
            .strip(["A", "B"])
            .strip_summaries([Some((5., "5 kg".into())), Some((f64::NAN, "invalid".into()))]);
        assert_eq!(strip.strip_summary(1), None);
        let mut layer = Summaries { items: Vec::new() };
        let categories = Range { min: -0.5, max: 1.5 };
        let values = Range { min: 0., max: 10. };
        for mark in [&strip, &strip.clone().horizontal()] {
            let horizontal = mark.is_horizontal_strip();
            let domain = if horizontal {
                Domain::linear(values, categories)
            } else {
                Domain::linear(categories, values)
            };
            layer.shape(mark, &renderer, None);
            assert_eq!(layer.items.len(), 1);
            let rect = Rectangle::with_size(Size::new(340., 180.));
            layer.project(&domain, rect, horizontal);
            let mut field = Field::new(rect, rect, vec![rect], &[]);
            layer.reserve(&mut field);
            layer.place(&mut field);
            let tick = layer.items[0].tick.expect("summary");
            assert_eq!(tick.0.x == tick.1.x, horizontal);
            let first = layer.items[0].label.expect("visible");
            layer.place(&mut field);
            let second = layer.items[0].label.expect("alternate");
            assert!(!first.intersects(&second));
            let tiny = Rectangle::with_size(Size::new(12., 10.));
            layer.project(&domain, tiny, horizontal);
            layer.place(&mut Field::new(tiny, tiny, vec![tiny], &[]));
            assert!(layer.items[0].label.is_none());
            assert!(layer.items[0].tick.is_some());
        }
    }

    #[test]
    fn dense_strip_ties_keep_distinct_centers_inside_their_band() {
        let mut centers = [40.; 64];
        let layout = Layout {
            dots: centers
                .iter_mut()
                .map(|category| Dot {
                    category,
                    value: 15.,
                    radius: 4.,
                    band: 24.,
                })
                .collect(),
        };
        layout.place();
        assert!(centers.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(centers.iter().all(|p| (28.0..52.0).contains(p)));
    }
}

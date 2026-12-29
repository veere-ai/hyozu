//! Separate close observations within each category after projection. The
//! original data stays in source order for labels, selection and hit testing.

use super::obstacles::Field;
use super::{Domain, annotation, to_pixel, xy};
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
    swarm: Vec<Dot<'a>>,
    series: usize,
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
        let series = self.series;
        self.series += 1;
        for (index, (center, &size)) in state.pixel_points.iter_mut().zip(&state.resolved_sizes).enumerate() {
            if size > 0. && size.is_finite() && visible.contains(*center) {
                let (category, value) = if horizontal {
                    (&mut center.y, center.x)
                } else {
                    (&mut center.x, center.y)
                };
                let radius = mark.radius(size);
                if mark.is_strip_jittered() {
                    *category += jitter(mark.strip_key(index), series, band, radius);
                    continue;
                }
                let dots = if mark.is_strip_spread() {
                    &mut self.swarm
                } else {
                    &mut self.dots
                };
                dots.push(Dot {
                    category,
                    value,
                    radius,
                    band,
                });
            }
        }
    }

    pub fn place(mut self) {
        self.swarm.sort_by(|a, b| {
            a.category
                .total_cmp(b.category)
                .then_with(|| a.value.total_cmp(&b.value))
        });
        for group in self.swarm.chunk_by_mut(|a, b| a.category == b.category) {
            swarm(group);
        }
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
                pack(group);
            }
            remaining = rest;
        }
    }
}

/// A low-discrepancy sequence keeps adjacent records separated without
/// moving a surviving observation when its neighbours are filtered out.
/// Use the middle half of the band, leaving room for summary labels.
fn jitter(key: usize, series: usize, band: f32, radius: f32) -> f32 {
    let offset = ((key as f64 + 1.) * 0.618_033_988_75 + series as f64 * 0.414_213_562_37).fract();
    let span = (band * 0.5).min((band - 2. * radius).max(0.));
    (offset as f32 - 0.5) * span
}

// For a given clearance, count the most dots in any window that wide.
// Cycling through this many lanes guarantees at least that clearance
// between neighbours in the same lane, even for thousands of ties.
fn required(dots: &[Dot<'_>], clearance: f32) -> usize {
    let mut first = 0;
    let mut lanes = 1;
    for (i, dot) in dots.iter().enumerate() {
        while first < i && dot.value - dots[first].value >= clearance {
            first += 1;
        }
        lanes = lanes.max(i + 1 - first);
    }
    lanes
}

fn distribute(dots: &mut [Dot<'_>], lanes: usize, step: f32) {
    let span = (lanes - 1) as f32;
    for (i, dot) in dots.iter_mut().enumerate() {
        *dot.category += ((i % lanes) as f32 - span / 2.) * step;
    }
}

fn pack(dots: &mut [Dot<'_>]) {
    dots.sort_by(|a, b| a.value.total_cmp(&b.value));
    let diameter = 2. * dots.iter().map(|d| d.radius).fold(0., f32::max);
    let lanes = required(dots, diameter);
    if lanes > 1 {
        let step = (diameter + 1.).min(dots[0].band * 0.8 / (lanes - 1) as f32);
        distribute(dots, lanes, step);
    }
}

fn swarm(dots: &mut [Dot<'_>]) {
    if dots.len() < 2 {
        return;
    }
    const GAP: f32 = 1.;
    let radius = dots.iter().map(|dot| dot.radius).fold(0., f32::max);
    let diameter = 2. * radius;
    let center = *dots[0].category;
    let mut blocked = Vec::new();
    let mut rank = 0;
    for group in dots.chunk_by_mut(|a, b| b.value - a.value < diameter + GAP) {
        // An isolated stack has a direct symmetric solution. For other
        // clusters, drop the extra gap before compressing any markers.
        let stack = group.len() > 1 && group.iter().all(|d| d.value == group[0].value && d.radius == radius);
        if stack
            || ![GAP, 0.]
                .into_iter()
                .any(|gap| dodge(group, center, rank, radius, gap, &mut blocked))
        {
            for dot in &mut *group {
                *dot.category = center;
            }
            let lanes = required(group, diameter);
            if lanes > 1 {
                let room = (group[0].band - diameter).max(0.) / (lanes - 1) as f32;
                distribute(group, lanes, (diameter + GAP).min(room));
            }
        }
        rank += group.len();
    }
}

fn dodge(dots: &mut [Dot<'_>], center: f32, rank: usize, radius: f32, gap: f32, blocked: &mut Vec<(f32, f32)>) -> bool {
    // Alternate evenly spaced targets in the middle 8% of the category.
    // A tall strip never pushes a sparse dot more than one radius away.
    const TARGETS: [f32; 5] = [0., 1., -0.5, 0.5, -1.];
    for i in 0..dots.len() {
        let (placed, rest) = dots.split_at_mut(i);
        let dot = &mut rest[0];
        let limit = (dot.band * 0.5 - dot.radius).max(0.);
        let target = TARGETS[(rank + i) % TARGETS.len()] * (dot.band * 0.04).min(dot.radius).min(limit);
        blocked.clear();
        for other in placed.iter().rev() {
            let dx = dot.value - other.value;
            if dx >= dot.radius + radius + gap {
                break;
            }
            // The value stays fixed. The two tangencies bound the open
            // interval that this neighbor excludes on the category axis.
            let distance = other.radius + dot.radius + gap;
            if dx < distance {
                let dy = (distance * distance - dx * dx).sqrt();
                let offset = *other.category - center;
                blocked.push((offset - dy, offset + dy));
            }
        }
        // Walk out from the target in each direction. Use whichever
        // exposed edge is closer, leaving a free target unchanged.
        blocked.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut right = target;
        for &(lo, hi) in blocked.iter() {
            if lo < right {
                right = right.max(hi);
            }
        }
        let mut left = target;
        for &(lo, hi) in blocked.iter().rev() {
            if hi > left {
                left = left.min(lo);
            }
        }
        let offset = if right > limit || (left >= -limit && target - left <= right - target) {
            left
        } else {
            right
        };
        if offset.abs() > limit {
            return false;
        }
        *dot.category = center + offset;
    }
    true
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
    tip_space: f32,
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
                    tip_space: 0.,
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
            item.tip_space = band * 0.5 - half;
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
            // Keep the usual six positions first, so uncrowded strips
            // retain their placements.
            let vertical = a.x == b.x;
            let beside = |gap, offset| {
                if vertical {
                    [a.y - offset, b.y + offset, center.y].map(|y| {
                        let y = (y - size.height / 2.).clamp(clip.y, (clip.y + clip.height - size.height).max(clip.y));
                        [Point::new(a.x + gap, y), Point::new(a.x - gap - size.width, y)]
                    })
                } else {
                    [b.x + offset, a.x - offset, center.x].map(|x| {
                        let x = (x - size.width / 2.).clamp(clip.x, (clip.x + clip.width - size.width).max(clip.x));
                        [Point::new(x, a.y - gap - size.height), Point::new(x, a.y + gap)]
                    })
                }
            };
            // Spread can fill both sides of the rule. Probe beyond each
            // tip within this category, sliding the caption across it,
            // before trying slightly wider gaps alongside the rule.
            let extent = if vertical { size.height } else { size.width };
            let beyond = [4., 8., 12., 16., 20.]
                .into_iter()
                .take_while(|gap| gap + extent <= item.tip_space)
                .flat_map(|gap| {
                    [0.5, 0.25, 0.75, 0., 1.].into_iter().flat_map(move |anchor| {
                        if vertical {
                            let x = a.x - anchor * size.width;
                            [Point::new(x, a.y - gap - size.height), Point::new(x, b.y + gap)]
                        } else {
                            let y = a.y - anchor * size.height;
                            [Point::new(b.x + gap, y), Point::new(a.x - gap - size.width, y)]
                        }
                    })
                });
            // A pile at the scale edge can block one whole side of
            // the tick. Slide a caption towards the edge of its own
            // band before reaching any further along the value axis.
            let offset = (item.tip_space - extent / 2.).min(12.);
            let diagonal = [5., 9., 13., 17., 21.]
                .into_iter()
                .take_while(|_| offset > 0.)
                .flat_map(|gap| beside(gap, offset).into_iter().take(2))
                .flatten();
            item.label = beside(5., 0.)
                .into_iter()
                .flatten()
                .chain(beyond)
                .chain(
                    [9., 13., 17., 21.]
                        .into_iter()
                        .flat_map(|gap| beside(gap, 0.))
                        .flatten(),
                )
                .chain(diagonal)
                .chain(beside(25., 0.).into_iter().flatten())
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
            // Block the full height or width of the rule, leaving only
            // space beyond its tips in the same category.
            let wide = Rectangle::with_size(Size::new(420., 340.));
            layer.project(&domain, wide, horizontal);
            let (from, to) = layer.items[0].tick.expect("wide summary");
            let block = if horizontal {
                Rectangle {
                    y: from.y,
                    height: to.y - from.y,
                    ..wide
                }
            } else {
                Rectangle {
                    x: from.x,
                    width: to.x - from.x,
                    ..wide
                }
            };
            let mut field = Field::new(wide, wide, vec![wide], &[]);
            field.reserve(block);
            layer.place(&mut field);
            let above = layer.items[0].label.expect("beyond leading tip");
            assert!(!above.intersects(&block));
            if horizontal {
                assert!(above.y + above.height <= from.y);
            } else {
                assert!(above.x >= to.x);
            }
            let tiny = Rectangle::with_size(Size::new(12., 10.));
            layer.project(&domain, tiny, horizontal);
            layer.place(&mut Field::new(tiny, tiny, vec![tiny], &[]));
            assert!(layer.items[0].label.is_none());
            assert!(layer.items[0].tick.is_some());
        }
    }

    #[test]
    fn strip_jitter_follows_records_and_stays_inside_the_band() {
        let offsets = |keys: &[usize]| keys.iter().map(|&key| jitter(key, 0, 92., 5.5)).collect::<Vec<_>>();
        let all = offsets(&[1, 2, 3, 4]);
        assert_eq!(offsets(&[4, 2]), [all[3], all[1]]);
        assert!(all.iter().all(|d| d.abs() <= 23.));
        assert!(all.windows(2).all(|pair| (pair[0] - pair[1]).abs() > 10.));
        assert_ne!(all[0], jitter(1, 1, 92., 5.5));
        assert_eq!(jitter(1, 0, 10., 5.5), 0.);
    }

    #[test]
    fn spread_centers_ties_and_keeps_free_targets_close_to_the_middle() {
        let mut centers = [50., 50., 50., 50., 150.];
        let swarm = centers
            .iter_mut()
            .zip([1., 1., 1., 90., 1.])
            .map(|(category, value)| Dot {
                category,
                value,
                radius: 5.,
                band: 100.,
            })
            .collect();
        Layout {
            swarm,
            ..Layout::default()
        }
        .place();
        assert_eq!(centers, [39., 50., 61., 52., 150.]);
    }

    #[test]
    fn spread_follows_tangencies_for_different_marker_sizes() {
        let mut centers = [100.; 3];
        let mut dots = centers
            .iter_mut()
            .zip([(0., 6.), (8., 4.), (10., 5.)])
            .map(|(category, (value, radius))| Dot {
                category,
                value,
                radius,
                band: 200.,
            })
            .collect::<Vec<_>>();
        swarm(&mut dots);
        for (i, dot) in dots.iter().enumerate() {
            for other in &dots[..i] {
                let distance = (dot.value - other.value).hypot(*dot.category - *other.category);
                assert!(distance >= dot.radius + other.radius + 1. - 0.001);
            }
        }
        assert!((centers[1] - 100. - (11.0_f32.powi(2) - 8.0_f32.powi(2)).sqrt()).abs() < 0.001);
        assert!(centers[2] < 100.);
    }

    #[test]
    fn spread_uses_the_available_clearance_for_tight_stacks() {
        for (band, step) in [(41.5, 10.5), (40., 10.), (34., 8.)] {
            let mut centers = [30.; 4];
            let mut dots = centers
                .iter_mut()
                .map(|category| Dot {
                    category,
                    value: 15.,
                    radius: 5.,
                    band,
                })
                .collect::<Vec<_>>();
            swarm(&mut dots);
            assert!(centers.windows(2).all(|pair| pair[1] - pair[0] == step));
            assert!(centers.iter().all(|p| (*p - 30.).abs() + 5. <= band * 0.5));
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
            ..Layout::default()
        };
        layout.place();
        assert!(centers.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(centers.iter().all(|p| (28.0..52.0).contains(p)));
    }
}

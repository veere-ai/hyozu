//! Separate close observations within each category after projection. The
//! original data stays in source order for labels, selection and hit testing.

use super::{Domain, line, xy};
use crate::core::Rectangle;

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

#[cfg(test)]
mod tests {
    use super::*;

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

//! Separate close observations within each category after projection. The
//! original data stays in source order for labels, selection and hit testing.

use super::{Domain, line, xy};
use crate::core::{Point, Rectangle};

#[derive(Default)]
pub(super) struct Layout<'a> {
    dots: Vec<Dot<'a>>,
}

struct Dot<'a> {
    center: &'a mut Point,
    radius: f32,
    band: f32,
}

impl<'a> Layout<'a> {
    pub fn collect(&mut self, mark: &crate::Xy, state: &'a mut xy::State, domain: &Domain, rect: Rectangle) {
        if mark.strip_categories().is_none() {
            return;
        }
        let band = rect.width / (domain.x.max - domain.x.min) as f32;
        let visible = rect.expand(0.01);
        for (center, &size) in state.pixel_points.iter_mut().zip(&state.resolved_sizes) {
            if size > 0. && size.is_finite() && visible.contains(*center) {
                self.dots.push(Dot {
                    center,
                    radius: line::radius(mark.marker(), size),
                    band,
                });
            }
        }
    }

    pub fn place(mut self) {
        // Stable ties follow series and source order. Each connected set
        // of overlapping vertical spans is packed independently.
        self.dots.sort_by(|a, b| {
            a.center
                .x
                .total_cmp(&b.center.x)
                .then_with(|| (a.center.y - a.radius).total_cmp(&(b.center.y - b.radius)))
        });
        let mut remaining = self.dots.as_mut_slice();
        while let Some(first) = remaining.first() {
            let mut bottom = first.center.y + first.radius;
            let mut end = 1;
            for dot in &remaining[1..] {
                if dot.center.x != first.center.x || dot.center.y - dot.radius >= bottom {
                    break;
                }
                bottom = bottom.max(dot.center.y + dot.radius);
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
    dots.sort_by(|a, b| a.center.y.total_cmp(&b.center.y));
    let diameter = 2. * dots.iter().map(|d| d.radius).fold(0., f32::max);
    let mut first = 0;
    let mut lanes = 1;
    for (i, dot) in dots.iter().enumerate() {
        while first < i && dot.center.y - dots[first].center.y >= diameter {
            first += 1;
        }
        lanes = lanes.max(i + 1 - first);
    }
    let span = (lanes - 1) as f32;
    let step = (diameter + 1.).min(dots[0].band * 0.8 / span);
    for (i, dot) in dots.iter_mut().enumerate() {
        dot.center.x += ((i % lanes) as f32 - span / 2.) * step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_strip_ties_keep_distinct_centers_inside_their_band() {
        let mut centers = [Point::new(40., 15.); 64];
        let layout = Layout {
            dots: centers
                .iter_mut()
                .map(|center| Dot {
                    center,
                    radius: 4.,
                    band: 24.,
                })
                .collect(),
        };
        layout.place();
        assert!(centers.windows(2).all(|pair| pair[0].x < pair[1].x));
        assert!(centers.iter().all(|p| (28.0..52.0).contains(&p.x) && p.y == 15.));
    }
}

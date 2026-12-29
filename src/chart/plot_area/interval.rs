//! Fill the common portions of two projected straight paths. The original
//! observations remain the only points available to labels and interaction.

use super::{Domains, PlotArea, Series, line};
use crate::Color;
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, Vector, text};
use crate::data::axis::Order;
use crate::design::Design;
use crate::line::Interpolation;
use crate::widget::canvas::{Frame, Path};
use crate::widget::renderer::geometry;
use std::collections::HashSet;

pub(super) struct Fill {
    target: usize,
    paths: Vec<(Color, Path)>,
}

impl<'a, Message: 'a, Renderer: text::Renderer + geometry::Renderer> PlotArea<'a, Message, Renderer> {
    pub(super) fn layout_intervals(&self, children: &mut [Tree], domains: Domains) {
        for (i, series) in self.series.iter().enumerate() {
            let Series::Line(source) = series else { continue };
            let Some((id, above, below)) = source.data.fill_to_value() else {
                continue;
            };
            let mut matches = self.series.iter().enumerate().filter_map(|(j, series)| match series {
                Series::Line(line) if self.axis_side[i] == self.axis_side[j] && line.data.id() == Some(id) => {
                    Some((j, line))
                }
                _ => None,
            });
            let (Some((target, other)), None) = (matches.next(), matches.next()) else {
                continue;
            };
            if i == target
                || source.data.interpolation != Interpolation::Linear
                || other.data.interpolation != Interpolation::Linear
            {
                continue;
            }
            let path = |j: usize| {
                &children[j]
                    .state
                    .downcast_ref::<line::State<Renderer::Paragraph>>()
                    .path
            };
            let reversed = domains.for_side(self.axis_side[i]).y_mapping.order == Order::Reverse;
            let paths = regions(path(i), path(target))
                .into_iter()
                .map(|region| {
                    let higher = (region[0][0].y < region[0][1].y || region[1][0].y < region[1][1].y) != reversed;
                    let path = Path::new(|builder| {
                        builder.move_to(region[0][0]);
                        for pair in &region[1..] {
                            builder.line_to(pair[0]);
                        }
                        for pair in region.iter().rev() {
                            builder.line_to(pair[1]);
                        }
                        builder.close();
                    });
                    (if higher { above } else { below }, path)
                })
                .collect();
            children[i]
                .state
                .downcast_mut::<line::State<Renderer::Paragraph>>()
                .interval = Some(Fill { target, paths });
        }
    }

    pub(super) fn draw_intervals<D: Design + ?Sized>(
        &self,
        children: &[Tree],
        renderer: &mut Renderer,
        design: &D,
        bounds: Rectangle,
        hidden: &HashSet<String>,
    ) {
        let visible = |i: usize| {
            let Series::Line(line) = &self.series[i] else {
                return None;
            };
            let state = children[i].state.downcast_ref::<line::State<Renderer::Paragraph>>();
            // Wait for both sweeps to settle, like the other line decorations.
            if line.data.name().is_some_and(|name| hidden.contains(name))
                || line.animate && state.tick.progress() < 1. - f32::EPSILON
            {
                return None;
            }
            Some(state)
        };
        for (i, series) in self.series.iter().enumerate() {
            if !matches!(series, Series::Line(line) if line.data.fill_to_value().is_some()) {
                continue;
            }
            let Some(fill) = visible(i).and_then(|state| state.interval.as_ref()) else {
                continue;
            };
            if fill.paths.is_empty() || visible(fill.target).is_none() {
                continue;
            }
            let mut frame = Frame::new(renderer, bounds.size());
            let roles = design.semantic_seed(design.seed());
            for (color, path) in &fill.paths {
                frame.fill(
                    path,
                    color.resolve(design.background_color(), design.text_pair(), &roles, None),
                );
            }
            let geometry = frame.into_geometry();
            renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
                renderer.draw_geometry(geometry)
            });
        }
    }
}

// Order the stroke segments left to right, never joining across runs.
// A path that doubles back can have more than one value at the same x.
fn segments(runs: &[Vec<Point>]) -> Option<Vec<[Point; 2]>> {
    let mut segments: Vec<_> = runs
        .iter()
        .flat_map(|run| run.windows(2))
        .filter(|pair| pair[0].x != pair[1].x)
        .map(|pair| [pair[0], pair[1]])
        .collect();
    let [a, b] = *segments.first()?;
    if a.x > b.x {
        segments.reverse();
        for segment in &mut segments {
            segment.reverse();
        }
    }
    (segments.iter().all(|[a, b]| a.x < b.x) && segments.windows(2).all(|pair| pair[0][1].x <= pair[1][0].x))
        .then_some(segments)
}

fn at([a, b]: [Point; 2], x: f32) -> Point {
    if x == a.x {
        return a;
    }
    if x == b.x {
        return b;
    }
    let t = (x - a.x) / (b.x - a.x);
    Point::new(x, a.y + t * (b.y - a.y))
}

/// Walk both segment lists once. Split on the exact zero of their linear
/// difference, then join adjacent spans on the same side to avoid seams.
fn regions(source: &[Vec<Point>], target: &[Vec<Point>]) -> Vec<Vec<[Point; 2]>> {
    let (Some(source), Some(target)) = (segments(source), segments(target)) else {
        return Vec::new();
    };
    let mut out: Vec<Vec<[Point; 2]>> = Vec::new();
    let mut span = |start: [Point; 2], end: [Point; 2]| {
        if start[0] != start[1]
            && let Some(last) = out.last_mut()
            && last.last() == Some(&start)
        {
            last.push(end);
        } else {
            out.push(vec![start, end]);
        }
    };
    let (mut i, mut j) = (0, 0);
    while let (Some(&a), Some(&b)) = (source.get(i), target.get(j)) {
        let left = a[0].x.max(b[0].x);
        let right = a[1].x.min(b[1].x);
        if left < right {
            let start = [at(a, left), at(b, left)];
            let end = [at(a, right), at(b, right)];
            let d0 = start[0].y - start[1].y;
            let d1 = end[0].y - end[1].y;
            if d0 < 0. && d1 > 0. || d0 > 0. && d1 < 0. {
                let t = d0 / (d0 - d1);
                let crossing = start[0] + (end[0] - start[0]) * t;
                span(start, [crossing; 2]);
                span([crossing; 2], end);
            } else if d0 != 0. || d1 != 0. {
                span(start, end);
            }
        }
        i += usize::from(a[1].x <= b[1].x);
        j += usize::from(b[1].x <= a[1].x);
    }
    out
}

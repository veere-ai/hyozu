//! Fill a straight path to a peer or to zero. The original observations
//! remain the only points available to labels and interaction.

use super::{Domains, PlotArea, Series, line};
use crate::Color;
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, Vector, text};
use crate::data::axis::Order;
use crate::design::Design;
use crate::line::Interpolation;
use crate::scale::Transform;
use crate::widget::canvas::gradient::Linear;
use crate::widget::canvas::{Frame, Path};
use crate::widget::renderer::geometry;
use std::collections::HashSet;

pub(super) struct Fill {
    peer: Option<usize>,
    paths: Vec<Region>,
}

struct Region {
    color: Color,
    path: Path,
    fade: Option<[f32; 2]>,
}

impl<'a, Message: 'a, Renderer: text::Renderer + geometry::Renderer> PlotArea<'a, Message, Renderer> {
    pub(super) fn layout_intervals(&self, children: &mut [Tree], domains: Domains, rect: Rectangle) {
        for (i, series) in self.series.iter().enumerate() {
            let Series::Line(source) = series else { continue };
            let Some(fill) = source.data.fill.as_deref() else {
                continue;
            };
            if source.data.interpolation != Interpolation::Linear {
                continue;
            }
            let state = |j: usize| children[j].state.downcast_ref::<line::State<Renderer::Paragraph>>();
            let mapping = domains.for_side(self.axis_side[i]).y_mapping;
            let reversed = mapping.order == Order::Reverse;
            let source = state(i);
            let (peer, spans, above, below, fade) = match fill {
                crate::line::Fill::Peer { target, above, below } => {
                    let mut matches = self.series.iter().enumerate().filter_map(|(j, series)| match series {
                        Series::Line(line)
                            if self.axis_side[i] == self.axis_side[j] && line.data.id() == Some(target) =>
                        {
                            Some((j, line))
                        }
                        _ => None,
                    });
                    let (Some((j, other)), None) = (matches.next(), matches.next()) else {
                        continue;
                    };
                    if i == j || other.data.interpolation != Interpolation::Linear {
                        continue;
                    }
                    (
                        Some(j),
                        regions(&source.path, &state(j).path),
                        Some(*above),
                        Some(*below),
                        false,
                    )
                }
                crate::line::Fill::Zero { above, below, fade } => {
                    if mapping.transform == Transform::Log {
                        continue;
                    }
                    let Some(first) = source.path.first().and_then(|run| run.first()) else {
                        continue;
                    };
                    let Some(last) = source.path.last().and_then(|run| run.last()) else {
                        continue;
                    };
                    // Clip an off-screen zero to the plot, never to the
                    // extents of a run. The source gaps remain intact.
                    let zero = source.zero_y.clamp(rect.y, rect.y + rect.height);
                    let baseline = [vec![Point::new(first.x, zero), Point::new(last.x, zero)]];
                    (None, regions(&source.path, &baseline), *above, *below, *fade)
                }
            };
            let paths = spans
                .into_iter()
                .filter_map(|region| {
                    let upper = region[0][0].y < region[0][1].y || region[1][0].y < region[1][1].y;
                    let color = if upper != reversed { above } else { below }?;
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
                    // Share a scale across runs and forecast boundaries.
                    let edge = if upper { rect.y } else { rect.y + rect.height };
                    let fade = (fade && source.zero_y != edge).then_some([source.zero_y, edge]);
                    Some(Region { color, path, fade })
                })
                .collect();
            children[i]
                .state
                .downcast_mut::<line::State<Renderer::Paragraph>>()
                .interval = Some(Fill { peer, paths });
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
            if !matches!(series, Series::Line(line) if line.data.fill.is_some()) {
                continue;
            }
            let Some(fill) = visible(i).and_then(|state| state.interval.as_ref()) else {
                continue;
            };
            if fill.paths.is_empty() || fill.peer.is_some_and(|peer| visible(peer).is_none()) {
                continue;
            }
            let mut frame = Frame::new(renderer, bounds.size());
            let roles = design.semantic_seed(design.seed());
            for region in &fill.paths {
                let color = region
                    .color
                    .resolve(design.background_color(), design.text_pair(), &roles, None);
                if let Some([zero, edge]) = region.fade {
                    let gradient = Linear::new(Point::new(0., zero), Point::new(0., edge))
                        .add_stop(0., crate::core::Color { a: 0., ..color })
                        .add_stop(1., color);
                    frame.fill(&region.path, gradient);
                } else {
                    frame.fill(&region.path, color);
                }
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

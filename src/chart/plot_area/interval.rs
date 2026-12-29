//! Fill a path to a peer, zero or the bottom edge. The original observations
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

#[derive(Clone, Copy)]
enum Ink {
    Color(Color),
    Stroke(f32),
}

struct Region {
    ink: Ink,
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
            if source.data.interpolation != Interpolation::Linear && !matches!(fill, crate::line::Fill::Bottom { .. }) {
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
                        Some(Ink::Color(*above)),
                        Some(Ink::Color(*below)),
                        None,
                    )
                }
                crate::line::Fill::Zero { above, below, fade } => {
                    if mapping.transform == Transform::Log {
                        continue;
                    }
                    // Clip an off-screen zero to the plot, never to the
                    // extents of a run. The source gaps remain intact.
                    let zero = source.zero_y.clamp(rect.y, rect.y + rect.height);
                    (
                        None,
                        to_edge(&source.path, zero),
                        above.map(Ink::Color),
                        below.map(Ink::Color),
                        fade.then_some(source.zero_y),
                    )
                }
                crate::line::Fill::Bottom { opacity, fade } => {
                    let bottom = rect.y + rect.height;
                    let ink = Some(Ink::Stroke(*opacity));
                    (None, to_edge(&source.path, bottom), ink, ink, fade.then_some(bottom))
                }
            };
            let paths = spans
                .into_iter()
                .filter_map(|region| {
                    let upper = region[0][0].y < region[0][1].y || region[1][0].y < region[1][1].y;
                    let ink = if upper != reversed { above } else { below }?;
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
                    let fade = fade.filter(|&base| base != edge).map(|base| [base, edge]);
                    Some(Region { ink, path, fade })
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
        palette: &crate::palette::Resolved,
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
            let Series::Line(line) = series else { continue };
            if line.data.fill.is_none() {
                continue;
            }
            let Some(fill) = visible(i).and_then(|state| state.interval.as_ref()) else {
                continue;
            };
            if fill.paths.is_empty() || fill.peer.is_some_and(|peer| visible(peer).is_none()) {
                continue;
            }
            let mut frame = Frame::new(renderer, bounds.size());
            let seed = design.seed();
            let roles = design.semantic_seed(seed);
            let background = design.background_color();
            let pair = design.text_pair();
            let mut stroke = None;
            for region in &fill.paths {
                let color = match region.ink {
                    Ink::Color(color) => color.resolve(background, pair, &roles, None),
                    Ink::Stroke(opacity) => stroke
                        .get_or_insert_with(|| {
                            line.stroke_color(palette, self.color_offset_for(i, 0), background, pair, &seed, &roles)
                        })
                        .scale_alpha(opacity),
                };
                if let Some([base, edge]) = region.fade {
                    let gradient = Linear::new(Point::new(0., base), Point::new(0., edge))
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

fn to_edge(path: &[Vec<Point>], y: f32) -> Vec<Vec<[Point; 2]>> {
    let Some(first) = path.first().and_then(|run| run.first()) else {
        return Vec::new();
    };
    let Some(last) = path.last().and_then(|run| run.last()) else {
        return Vec::new();
    };
    regions(path, &[vec![Point::new(first.x, y), Point::new(last.x, y)]])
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

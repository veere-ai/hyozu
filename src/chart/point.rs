//! Pointer targeting for Cartesian XY markers. Keyboard and linked cursors
//! have only a category, so they continue to use the shared-axis scan.

use std::collections::HashSet;

use super::hover;
use super::plot_area::{self, PlotArea, Series, bars, xy};
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, Size, text};
use crate::data::Datum;
use crate::line::marker::Shape;
use crate::mark::xy::{CoordKind, Xy};
use crate::widget::renderer::geometry;

const SLOP: f32 = 4.;

pub(super) type Listener<'a, Message> = Box<dyn Fn(Option<crate::Target>) -> Message + 'a>;

/// The single Cartesian marker under a pointer, or selected by a peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry {
    mark: usize,
    index: usize,
}

impl Entry {
    pub(super) fn from_target(target: crate::Target) -> Option<Self> {
        match target {
            crate::Target::Entry { mark, series: 0, index } => Some(Self { mark, index }),
            _ => None,
        }
    }

    pub(super) fn target(self) -> crate::Target {
        crate::Target::Entry {
            mark: self.mark,
            series: 0,
            index: self.index,
        }
    }

    /// The pointer path only puts XY entries first when the marker was hit.
    /// Grouped companion readings and nearest-X fallbacks come from other marks.
    pub(super) fn picked<Message, Renderer>(
        geometry: Option<&hover::Geometry>,
        plot: &PlotArea<'_, Message, Renderer>,
    ) -> Option<Self>
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let hover::Geometry::Cartesian { entries, .. } = geometry? else {
            return None;
        };
        let &(mark, 0, index) = entries.first()? else {
            return None;
        };
        matches!(plot.series.get(mark), Some(Series::Xy(_))).then_some(Self { mark, index })
    }

    /// Resolve the same geometry as a hit, directly by index. Never snap to X.
    pub(super) fn ring<Message, Renderer>(
        self,
        tree: &Tree,
        plot: &PlotArea<'_, Message, Renderer>,
        hidden: &HashSet<String>,
    ) -> Option<Rectangle>
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let Series::Xy(xy) = plot.series.get(self.mark)? else {
            return None;
        };
        if !shown(xy.data, hidden) {
            return None;
        }
        let state = tree.children.get(self.mark)?.state.downcast_ref::<xy::State>();
        let (center, size) = xy.marker(state, self.index)?;
        let datum = xy.data.points.get(self.index)?;
        visible(bounds(tree), plot.gaps(tree), datum, center)
            .then(|| Rectangle::new(center, Size::ZERO).expand(xy.hit_radius(size) + SLOP))
    }
}

fn shown(data: &Xy, hidden: &HashSet<String>) -> bool {
    data.coord_kind == CoordKind::Cartesian
        && !data.name().is_some_and(|name| hidden.contains(name))
        && !(data.opacity <= 0. && data.marker.stroke.is_none() && data.marker.shape != Shape::X)
}

fn bounds(tree: &Tree) -> Rectangle {
    let rect = tree.state.downcast_ref::<plot_area::State>().content_rect;
    // The upper Y endpoint projects through (y + height) - height.
    // Include both plot edges even when that subtraction loses a bit.
    rect.expand(f32::EPSILON * (rect.x + rect.width).max(rect.y + rect.height) * 2.)
}

fn visible(rect: Rectangle, gaps: plot_area::Gaps, datum: &Datum, center: Point) -> bool {
    datum.x.is_finite()
        && datum.y.is_finite()
        && rect.contains(center)
        && !gaps.x.is_some_and(|(a, b)| a < center.x && center.x < b)
        && !gaps.y.is_some_and(|(a, b)| a < center.y && center.y < b)
}

#[derive(Clone, Copy)]
pub(super) struct Hit {
    mark: usize,
    index: usize,
    x: f64,
    distance: f32,
    direct: bool,
}

impl Hit {
    pub(super) fn target(self) -> crate::Target {
        Entry {
            mark: self.mark,
            index: self.index,
        }
        .target()
    }

    pub(super) fn hover<Message, Renderer>(
        self,
        plot: &PlotArea<'_, Message, Renderer>,
        grouped: bool,
    ) -> hover::Geometry
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let mut entries = vec![(self.mark, 0, self.index)];
        if grouped {
            for (mark, layer) in plot.series.iter().enumerate() {
                let mut companion = |series, points: &[Datum]| {
                    if let Some(index) = points.iter().position(|p| p.x == self.x && p.y.is_finite()) {
                        entries.push((mark, series, index));
                    }
                };
                match layer {
                    Series::Line(line) => companion(0, &line.data.points),
                    Series::Area(area) => {
                        for (i, series) in area.data.series.iter().enumerate() {
                            companion(i, &series.points);
                        }
                    }
                    Series::Bars(bars) => {
                        for (i, series) in bars.data.series.iter().enumerate() {
                            companion(i, &series.points);
                        }
                    }
                    _ => {}
                }
            }
        }
        hover::Geometry::Cartesian {
            data_x: self.x,
            entries,
        }
    }
}

pub(super) fn pick<Message, Renderer>(
    local: Point,
    tree: &Tree,
    plot: &PlotArea<'_, Message, Renderer>,
    hidden: &HashSet<String>,
) -> Option<Hit>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    let rect = bounds(tree);
    let gaps = plot.gaps(tree);
    let mut best: Option<Hit> = None;
    for (mark, (series, child)) in plot.series.iter().zip(&tree.children).enumerate() {
        let Series::Xy(xy) = series else { continue };
        if !shown(xy.data, hidden) {
            continue;
        }
        let state = child.state.downcast_ref::<xy::State>();
        for (index, center, size) in xy.markers(state) {
            let Some(datum) = xy.data.points.get(index) else { break };
            if !visible(rect, gaps, datum, center) {
                continue;
            }
            let radius = xy.hit_radius(size);
            let distance = center.distance(local);
            if distance > radius + SLOP {
                continue;
            }
            let direct = distance <= radius;
            // Keep the last painted marker when centers are equidistant.
            if best.is_none_or(|old| {
                if old.direct == direct {
                    distance <= old.distance
                } else {
                    direct
                }
            }) {
                best = Some(Hit {
                    mark,
                    index,
                    x: datum.x,
                    distance,
                    direct,
                });
            }
        }
    }
    let hit = best?;
    // A tolerance-only hit must not steal a directly targeted bar.
    if !hit.direct
        && plot.series.iter().zip(&tree.children).any(|(series, child)| {
            matches!(series, Series::Bars(_))
                && child
                    .state
                    .downcast_ref::<bars::State<Renderer::Paragraph>>()
                    .series_rects
                    .iter()
                    .flatten()
                    .any(|rect| rect.contains(local))
        })
    {
        return None;
    }
    Some(hit)
}

//! Exact pointer and peer targets, independent of the shared-axis guide.

use std::collections::HashSet;

use super::hover;
use super::plot_area::{self, PlotArea, Series, bars, waterfall, xy};
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, Size, text};
use crate::data::Datum;
use crate::line::marker::Shape;
use crate::mark::xy::{CoordKind, Xy};
use crate::widget::renderer::geometry;

const SLOP: f32 = 4.;

pub(super) type Listener<'a, Message> = Box<dyn Fn(Option<crate::Target>) -> Message + 'a>;

/// The single entry under a pointer, or highlighted by a peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Entry {
    mark: usize,
    series: usize,
    index: usize,
}

pub(crate) type Entries = HashSet<Entry>;

impl Entry {
    pub(super) fn new(mark: usize, series: usize, index: usize) -> Self {
        Self { mark, series, index }
    }

    pub(super) fn slice<Message, Renderer>(
        mark: usize,
        index: usize,
        plot: &PlotArea<'_, Message, Renderer>,
        hidden: &HashSet<String>,
    ) -> Option<Self>
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let Series::Pie(pie) = plot.series.get(mark)? else {
            return None;
        };
        let name = pie.data.slices.get(index)?.get_name();
        (!name.is_some_and(|name| hidden.contains(name))).then_some(Self::new(mark, 0, index))
    }

    pub(super) fn from_target(target: crate::Target) -> Option<Self> {
        match target {
            crate::Target::Entry { mark, series, index } => Some(Self { mark, series, index }),
            _ => None,
        }
    }

    pub(super) fn indices(self) -> (usize, usize, usize) {
        (self.mark, self.series, self.index)
    }

    pub(super) fn target(self) -> crate::Target {
        crate::Target::Entry {
            mark: self.mark,
            series: self.series,
            index: self.index,
        }
    }

    /// Only XY geometry names an exact first entry. A Cartesian guide can
    /// include several bars at the nearest X even over empty chart space.
    pub(super) fn picked<Message, Renderer>(
        geometry: Option<&hover::Geometry>,
        local: Point,
        tree: &Tree,
        plot: &PlotArea<'_, Message, Renderer>,
        hidden: &HashSet<String>,
    ) -> Option<Self>
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let (mark, index) = match geometry? {
            hover::Geometry::Cartesian { entries, .. } => {
                let &(mark, _, index) = entries.first()?;
                if !matches!(plot.series.get(mark), Some(Series::Xy(_))) {
                    return (0..plot.series.len()).find_map(|i| Self::bar_at(local, i, tree, plot, hidden));
                }
                (mark, index)
            }
            hover::Geometry::Pie { mark_idx, slice_idx } => {
                return Self::slice(*mark_idx, *slice_idx, plot, hidden);
            }
            hover::Geometry::Geographic { mark_idx, point_idx } => (*mark_idx, *point_idx),
            _ => return None,
        };
        let Series::Xy(xy) = plot.series.get(mark)? else {
            return None;
        };
        xy.data.targets_entry(index).then_some(Self { mark, series: 0, index })
    }

    pub(super) fn bar_at<Message, Renderer>(
        local: Point,
        mark: usize,
        tree: &Tree,
        plot: &PlotArea<'_, Message, Renderer>,
        hidden: &HashSet<String>,
    ) -> Option<Self>
    where
        Renderer: text::Renderer + geometry::Renderer,
    {
        let bounds = tree.state.downcast_ref::<plot_area::State>().content_rect;
        if !bounds.contains(local) {
            return None;
        }
        let state = &tree.children.get(mark)?.state;
        let bars = match plot.series.get(mark)? {
            Series::Bars(bars) => bars,
            Series::Waterfall(_) => {
                let state = state.downcast_ref::<waterfall::State<Renderer::Paragraph>>();
                let index = state
                    .rects
                    .iter()
                    .position(|rect| rect.width > 0. && rect.height > 0. && rect.contains(local))?;
                return Some(Self::new(mark, 0, index));
            }
            _ => return None,
        };
        let state = state.downcast_ref::<bars::State<Renderer::Paragraph>>();
        state.series_rects.iter().enumerate().find_map(|(series, rects)| {
            if bars
                .data
                .series
                .get(series)?
                .name()
                .is_some_and(|name| hidden.contains(name))
            {
                return None;
            }
            let index = rects.iter().position(|rect| rect.contains(local))?;
            Some(Self { mark, series, index })
        })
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
        if self.series != 0 || !shown(xy.data, hidden) || !xy.data.targets_entry(self.index) {
            return None;
        }
        let state = tree.children.get(self.mark)?.state.downcast_ref::<xy::State>();
        let (center, size) = xy.marker(state, self.index)?;
        let datum = xy.data.points.get(self.index)?;
        let (rect, gaps) = clip(tree, plot, xy.data.coord_kind)?;
        visible(rect, gaps, datum, center)
            .then(|| Rectangle::new(center, Size::ZERO).expand(xy.hit_radius(state, self.index, size) + SLOP))
    }
}

fn shown(data: &Xy, hidden: &HashSet<String>) -> bool {
    !data.name().is_some_and(|name| hidden.contains(name))
        && !(data.opacity <= 0. && data.marker.stroke.is_none() && data.marker.shape != Shape::X)
}

fn clip<Message, Renderer>(
    tree: &Tree,
    plot: &PlotArea<'_, Message, Renderer>,
    kind: CoordKind,
) -> Option<(Rectangle, plot_area::Gaps)>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    let state = tree.state.downcast_ref::<plot_area::State>();
    let (rect, gaps) = match kind {
        CoordKind::Cartesian => (state.content_rect, plot.gaps(tree)),
        // Geographic points project into the full plane, independent of axis insets.
        CoordKind::Geo => {
            let plane = state.geo_plane.as_ref()?;
            plane.geo.as_ref()?;
            (plane.bounds, plot_area::Gaps::default())
        }
    };
    // The upper Y endpoint projects through (y + height) - height.
    // Include both plot edges even when that subtraction loses a bit.
    let epsilon = f32::EPSILON * (rect.x + rect.width).max(rect.y + rect.height) * 2.;
    Some((rect.expand(epsilon), gaps))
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
        Entry::new(self.mark, 0, self.index).target()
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
    pick_xy(local, tree, plot, hidden, CoordKind::Cartesian)
}

pub(super) fn geo<Message, Renderer>(
    local: Point,
    tree: &Tree,
    plot: &PlotArea<'_, Message, Renderer>,
    hidden: &HashSet<String>,
) -> Option<hover::Geometry>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    let hit = pick_xy(local, tree, plot, hidden, CoordKind::Geo)?;
    Some(hover::Geometry::Geographic {
        mark_idx: hit.mark,
        point_idx: hit.index,
    })
}

fn pick_xy<Message, Renderer>(
    local: Point,
    tree: &Tree,
    plot: &PlotArea<'_, Message, Renderer>,
    hidden: &HashSet<String>,
    kind: CoordKind,
) -> Option<Hit>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    let (rect, gaps) = clip(tree, plot, kind)?;
    let mut best: Option<Hit> = None;
    for (mark, (series, child)) in plot.series.iter().zip(&tree.children).enumerate() {
        let Series::Xy(xy) = series else { continue };
        if xy.data.coord_kind != kind || !shown(xy.data, hidden) {
            continue;
        }
        let state = child.state.downcast_ref::<xy::State>();
        for (index, center, size) in xy.markers(state) {
            let Some(datum) = xy.data.points.get(index) else { break };
            if !visible(rect, gaps, datum, center) {
                continue;
            }
            let radius = xy.hit_radius(state, index, size);
            let distance = center.distance(local);
            if distance > radius + SLOP || !state.contains_angle(index, center, local) {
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
    if kind == CoordKind::Cartesian
        && !hit.direct
        && (0..plot.series.len()).any(|mark| Entry::bar_at(local, mark, tree, plot, hidden).is_some())
    {
        return None;
    }
    Some(hit)
}

//! Hover targets use the same laid-out rectangles and vertices as the chart.
use std::collections::HashSet;

use crate::Orientation;
use crate::chart::hover;
use crate::chart::plot_area::{self, PlotArea, Series, area, bars, line};
use crate::core::widget::Tree;
use crate::core::{Layout, Point, Rectangle, Size, Transformation, text};
use crate::data::Datum;
use crate::widget::renderer::geometry;

/// A visible chart value, identified by its original zero-based indices.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    plot: usize,
    mark: usize,
    series: usize,
    index: usize,
    bounds: Rectangle,
}

impl Hit {
    /// Index into [`super::Recording::plot_bounds`].
    pub fn plot(&self) -> usize {
        self.plot
    }

    /// Mark in this plot, primary marks followed by secondary marks.
    pub fn mark(&self) -> usize {
        self.mark
    }

    /// Series within the mark. Each line is a separate mark with series zero.
    pub fn series(&self) -> usize {
        self.series
    }

    /// Point within the series, counting missing values.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The visible bar or hover marker box in recording coordinates.
    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }
}

/// One scalar guide in a recording, with its final tick labels.
#[derive(Debug, Clone)]
pub struct NumericAxis {
    pub(super) orientation: Orientation,
    pub(super) labels: Vec<(f64, String)>,
}

impl NumericAxis {
    /// The edge this guide occupies on screen.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Data positions and formatted text submitted for drawing, before
    /// glyph shaping and clipping. Empty labels are omitted.
    pub fn labels(&self) -> &[(f64, String)] {
        &self.labels
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Plots {
    pub bounds: Vec<Rectangle>,
    pub hits: Vec<Hit>,
    pub axes: Vec<NumericAxis>,
}

impl Plots {
    pub(super) fn capture<Message, R: text::Renderer + geometry::Renderer>(
        &mut self,
        area: &PlotArea<'_, Message, R>,
        tree: &Tree,
        layout: Layout,
        hidden: &HashSet<String>,
        transform: Transformation,
        clip: Rectangle,
    ) {
        let offset = layout.bounds().position() - Point::ORIGIN;
        let place = |bounds: Rectangle| ((bounds + offset) * transform).intersection(&clip);
        let data = tree.state.downcast_ref::<plot_area::State>().content_rect;
        let Some(bounds) = place(data) else { return };
        let plot = self.bounds.len();
        self.bounds.push(bounds);
        let gaps = area.gaps(tree);
        let pieces = plot_area::unbroken(data, gaps.x, gaps.y);
        let shown = |name: Option<&str>| !name.is_some_and(|name| hidden.contains(name));
        for (mark, (layer, child)) in area.series.iter().zip(&tree.children).enumerate() {
            let mut add = |series, index, rect: Rectangle| {
                if let Some(bounds) = place(rect) {
                    self.hits.push(Hit {
                        plot,
                        mark,
                        series,
                        index,
                        bounds,
                    });
                }
            };
            let mut points = |series, pixels: &[Point], values: &[Datum]| {
                for (index, (&pixel, value)) in pixels.iter().zip(values).enumerate() {
                    if !value.x.is_finite() || !value.y.is_finite() {
                        continue;
                    }
                    // Include endpoints on the right and bottom boundaries.
                    let center = Rectangle::new(pixel, Size::ZERO);
                    if let Some(piece) = pieces.iter().find(|piece| center.is_within(piece))
                        && let Some(rect) = center.expand(hover::POINT_RADIUS).intersection(piece)
                    {
                        add(series, index, rect);
                    }
                }
            };
            match layer {
                Series::Line(line) if shown(line.data.name()) => {
                    let state = child.state.downcast_ref::<line::State<R::Paragraph>>();
                    points(0, &state.pixel_points, &line.data.points);
                }
                Series::Area(area) => {
                    let state = child.state.downcast_ref::<area::State<R::Paragraph>>();
                    for (series, (line, pixels)) in area.data.series.iter().zip(&state.series_points).enumerate() {
                        if shown(line.name()) {
                            points(series, pixels, &line.points);
                        }
                    }
                }
                Series::Bars(bars) => {
                    let state = child.state.downcast_ref::<bars::State<R::Paragraph>>();
                    for (series, rects) in state.series_rects.iter().enumerate() {
                        if !shown(bars.data.series[series].name()) {
                            continue;
                        }
                        for (index, rect) in rects.iter().enumerate() {
                            if ![rect.x, rect.y, rect.width, rect.height]
                                .into_iter()
                                .all(f32::is_finite)
                            {
                                continue;
                            }
                            for piece in &pieces {
                                if let Some(visible) = rect.intersection(piece) {
                                    add(series, index, visible);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

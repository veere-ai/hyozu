//! Hover targets use the same laid-out rectangles and vertices as the chart.
use std::collections::HashSet;

use crate::Orientation;
use crate::chart::hover;
use crate::chart::plot_area::{self, AxisSide, PlotArea, Series, annotation, area, bars, line, xy};
use crate::core::widget::Tree;
use crate::core::{Color, Layout, Point, Rectangle, Size, Transformation, font, text};
use crate::data::Datum;
use crate::mark::xy::CoordKind;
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

/// A category or named-position guide after tick selection and layout.
#[derive(Debug, Clone)]
pub struct CategoryAxis {
    pub(super) orientation: Orientation,
    pub(super) labels: Vec<String>,
    pub(super) primary: (font::Weight, Color),
    pub(super) subtitle: Option<(font::Weight, Color)>,
}

impl CategoryAxis {
    /// The edge this guide occupies on screen.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Nonempty primary labels submitted for drawing, before glyph shaping and clipping.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    /// Primary font weight and ink composited over the guide background.
    pub fn primary(&self) -> (font::Weight, Color) {
        self.primary
    }

    /// Secondary weight and composited ink if any subtitle survived layout.
    pub fn subtitle(&self) -> Option<(font::Weight, Color)> {
        self.subtitle
    }
}

/// One series of strip dots after projection and placement.
#[derive(Debug, Clone)]
pub struct Strip {
    plot: usize,
    band: f32,
    dots: Vec<(usize, Rectangle)>,
}

impl Strip {
    /// Index into [`super::Recording::plot_bounds`].
    pub fn plot(&self) -> usize {
        self.plot
    }

    /// Available space per category in recording pixels.
    pub fn band(&self) -> f32 {
        self.band
    }

    /// Original category index and marker bounds in recording coordinates.
    pub fn dots(&self) -> &[(usize, Rectangle)] {
        &self.dots
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Plots {
    pub bounds: Vec<Rectangle>,
    pub column_clipped: bool,
    pub bar_readings_overflow: bool,
    pub callout_overflow: bool,
    pub data_rows_overflow: bool,
    pub hits: Vec<Hit>,
    pub axes: Vec<NumericAxis>,
    pub categories: Vec<CategoryAxis>,
    pub strips: Vec<Strip>,
    pub map_points: Vec<(Point, f32)>,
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
        let panel = tree.state.downcast_ref::<plot_area::State>();
        let data = panel.content_rect;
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
                Series::Annotation(callout) => {
                    let state = child.state.downcast_ref::<annotation::State<R::Paragraph>>();
                    if let Some(placement) = state.placement {
                        let anchor = Rectangle::new(placement.anchor, Size::ZERO);
                        self.callout_overflow |= (hidden.is_empty()
                            || shown(callout.target_name(area, area.axis_side[mark])))
                            && pieces.iter().any(|piece| anchor.is_within(piece))
                            && ((anchor + offset) * transform).is_within(&clip)
                            && callout.overflows(placement, tree.size);
                    }
                }
                Series::Xy(xy) if xy.data.coord_kind == CoordKind::Geo && shown(xy.data.name()) => {
                    let Some(plane) = &panel.geo_plane else { continue };
                    if plane.geo.is_none() {
                        continue;
                    }
                    let state = child.state.downcast_ref::<xy::State>();
                    for (_, point, diameter) in xy.markers(state) {
                        if !plane.bounds.contains(point) {
                            continue;
                        }
                        let center = (point + offset) * transform;
                        if clip.contains(center) {
                            self.map_points.push((center, diameter * transform.scale_factor()));
                        }
                    }
                }
                Series::Xy(xy) if xy.data.strip_categories().is_some() && shown(xy.data.name()) => {
                    let Some(domain) = (match area.axis_side[mark] {
                        AxisSide::Primary => panel.domain,
                        AxisSide::Secondary => panel.secondary_domain.or(panel.domain),
                    }) else {
                        continue;
                    };
                    let band = if xy.data.is_horizontal_strip() {
                        data.height / (domain.y.max - domain.y.min) as f32
                    } else {
                        data.width / (domain.x.max - domain.x.min) as f32
                    };
                    let state = child.state.downcast_ref::<xy::State>();
                    let dots = xy
                        .markers(state)
                        .filter_map(|(index, pixel, diameter)| {
                            let center = Rectangle::new(pixel, Size::ZERO);
                            if !pieces.iter().any(|piece| center.is_within(piece)) {
                                return None;
                            }
                            let bounds = place(center.expand(xy.hit_radius(state, index, diameter)))?;
                            Some((xy.data.points()[index].x as usize, bounds))
                        })
                        .collect();
                    self.strips.push(Strip {
                        plot,
                        band: band * transform.scale_factor(),
                        dots,
                    });
                }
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
                    self.column_clipped |= state.column_clipped;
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

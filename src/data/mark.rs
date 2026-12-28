pub mod annotation;
pub mod area;
pub mod band;
pub mod bar;
pub mod boxplot;
pub mod bubble_map;
pub mod choropleth;
pub mod diagram;
pub mod gauge;
pub mod heatmap;
pub mod line;
pub mod pie;
pub mod rule;
pub mod text;
pub mod tick;
pub mod treemap;
pub mod violin;
pub mod waterfall;
pub mod xy;

pub use annotation::{Annotation, annotation};
pub use area::{Area, IntoAreas, area, areas};
pub use band::{Band, BandOrientation, band};
pub use bar::{Bars, IntoBars, bar, bars};
pub use boxplot::{BoxPlot, boxplot, entry, entry_from_data};
pub use bubble_map::{MapPoint, bubble_map, bubble_map_with_labels, map_point};
pub use choropleth::{
    Choropleth, ChoroplethEntry, IntoChoropleth, choropleth, choropleth_entry, choropleth_entry_available,
};
pub use diagram::{Diagram, funnel, hierarchical_treemap, radar, radial_bars, sankey, sunburst};
pub use gauge::{Gauge, gauge};
pub use heatmap::{Heatmap, heatmap};
pub use line::{IntoLines, Line, LineStyle, line};
pub use pie::{Pie, pie};
pub use rule::{Rule, rule};
pub use text::{Text, TextAlign, TextItem};
pub use tick::{Tick, tick};
pub use treemap::{Treemap, treemap};
pub use violin::{Violin, violin, violin_entry, violin_from_data};
pub use waterfall::{Waterfall, waterfall};
pub use xy::{Xy, xy};

/// Visual style of the legend swatch next to an entry's label.
#[derive(Debug, Clone, Default)]
pub enum LegendSwatch {
    /// Filled rounded square. Default for fill-based marks (bars, pie, etc.).
    #[default]
    Square,
    /// Point with the scatter series' shape, fill and outline.
    Marker { marker: line::marker::Marker, opacity: f32 },
    /// Horizontal line with an optional marker overlay — used for line and
    /// area series.
    Line {
        style: line::LineStyle,
        marker: Option<line::marker::Marker>,
    },
    /// Square filled with the series' hatch, for hatched bars, areas and
    /// pie slices.
    Pattern(crate::pattern::Pattern),
}

impl LegendSwatch {
    /// A square, hatched when the series has a pattern.
    fn fill(pattern: Option<&crate::pattern::Pattern>) -> Self {
        pattern.cloned().map_or(Self::Square, Self::Pattern)
    }
}

/// A single entry in the chart legend.
#[derive(Debug, Clone)]
pub struct LegendEntry {
    /// The display name for this entry.
    pub name: String,
    /// Optional color for the swatch. When `None`, the palette index is used.
    pub color: Option<crate::color::Color>,
    /// Visual style of the swatch preceding the label.
    pub swatch: LegendSwatch,
    /// Optional raw numeric value shown in a second column to the right
    /// of the name. The legend renderer formats it via the precedence
    /// chain (legend override > mark override > data scale > default).
    /// When any entry has a value, the legend lays out as a two-column
    /// table; otherwise it stays in single-column mode.
    pub value: Option<f64>,
}

/// Represents a visual mark in a chart (bars, lines, scatter, etc.)
#[derive(Debug, Clone)]
pub enum Mark {
    Area(Area),
    Band(Band),
    Bars(Bars),
    BoxPlot(BoxPlot),
    Choropleth(Choropleth),
    Line(Line),
    Pie(Pie),
    Gauge(Gauge),
    Diagram(Diagram),
    Treemap(Treemap),
    Waterfall(Waterfall),
    Xy(Xy),
    Rule(Rule),
    Tick(Tick),
    Heatmap(Heatmap),
    Violin(Violin),
    Text(Text),
    Annotation(Annotation),
}

impl Mark {
    /// Extract legend entries from this mark.
    ///
    /// Returns entries with names and optional colors for the legend.
    /// Only marks that have names set will produce entries.
    pub fn legend_entries(&self) -> Vec<LegendEntry> {
        match self {
            Mark::Area(area) => area
                .series
                .iter()
                .filter_map(|s| {
                    s.name.as_ref().map(|name| LegendEntry {
                        name: name.clone(),
                        color: s.color,
                        swatch: match &s.pattern {
                            Some(pattern) => LegendSwatch::Pattern(pattern.clone()),
                            None => LegendSwatch::Line {
                                style: s.style.clone(),
                                marker: s.marker.clone(),
                            },
                        },
                        value: None,
                    })
                })
                .collect(),
            Mark::Bars(bars) => bars
                .series
                .iter()
                .filter_map(|s| {
                    s.name.as_ref().map(|name| LegendEntry {
                        name: name.clone(),
                        color: s.color,
                        swatch: LegendSwatch::fill(s.pattern.as_ref()),
                        value: None,
                    })
                })
                .collect(),
            Mark::Line(line) => line
                .name
                .as_ref()
                .map(|name| {
                    vec![LegendEntry {
                        name: name.clone(),
                        color: line.color,
                        swatch: LegendSwatch::Line {
                            style: line.style.clone(),
                            marker: line.marker.clone(),
                        },
                        value: None,
                    }]
                })
                .unwrap_or_default(),
            Mark::Pie(pie) => pie
                .slices
                .iter()
                .filter_map(|s| {
                    s.name.as_ref().map(|name| LegendEntry {
                        name: name.clone(),
                        color: s.color,
                        swatch: LegendSwatch::fill(s.pattern.as_ref()),
                        value: Some(s.value()),
                    })
                })
                .collect(),
            Mark::Xy(xy) => xy
                .name
                .as_ref()
                .map(|name| {
                    vec![LegendEntry {
                        name: name.clone(),
                        color: xy.color,
                        swatch: LegendSwatch::Marker {
                            marker: xy.marker.clone(),
                            opacity: xy.opacity,
                        },
                        value: None,
                    }]
                })
                .unwrap_or_default(),
            Mark::BoxPlot(bp) => bp
                .entries
                .iter()
                .filter_map(|e| {
                    e.name.as_ref().map(|name| LegendEntry {
                        name: name.clone(),
                        color: e.color,
                        swatch: LegendSwatch::Square,
                        value: None,
                    })
                })
                .collect(),
            Mark::Violin(v) => v
                .entries
                .iter()
                .filter_map(|e| {
                    e.name.as_ref().map(|name| LegendEntry {
                        name: name.clone(),
                        color: e.color,
                        swatch: LegendSwatch::Square,
                        value: None,
                    })
                })
                .collect(),
            // A scale legend explains a diagram colored by value, so its
            // per-value entries stay out of the series legend.
            Mark::Diagram(d) if d.scale_legend.is_some() && d.color_domain.is_some() => Vec::new(),
            Mark::Diagram(d) => d
                .entries
                .iter()
                .map(|e| LegendEntry {
                    name: e.name.clone(),
                    color: e.color,
                    swatch: LegendSwatch::Square,
                    value: None,
                })
                .collect(),
            Mark::Treemap(tm) => tm
                .items
                .iter()
                .map(|item| LegendEntry {
                    name: item.label.clone(),
                    color: item.color,
                    swatch: LegendSwatch::Square,
                    value: None,
                })
                .collect(),
            // Rule, Band, Tick, Gauge, Heatmap, Choropleth, Text and
            // Annotation don't contribute to legend. Text and Annotation
            // are layers composed atop another mark; they don't claim their
            // own legend entry.
            Mark::Rule(_)
            | Mark::Annotation(_)
            | Mark::Band(_)
            | Mark::Tick(_)
            | Mark::Gauge(_)
            | Mark::Waterfall(_)
            | Mark::Heatmap(_)
            | Mark::Choropleth(_)
            | Mark::Text(_) => Vec::new(),
        }
    }

    /// Returns this mark's scale-legend request, when it owns one: a color
    /// bar for [`Choropleth`], [`Heatmap`] and scalar [`Diagram`]s, color
    /// steps for banded diagrams such as filled contours, and a size key
    /// for an [`Xy`] with a size encoding. The scene uses this to reserve
    /// edge space for inset scale legends and to draw them.
    pub fn scale_legend_config(&self) -> Option<crate::data::legend::Scale<'_>> {
        use crate::data::legend::{Key, Scale};
        match self {
            Mark::Choropleth(c) => {
                let key = match &c.quantiles {
                    Some(ranks) if ranks.ranges.is_empty() => return None,
                    Some(_) => Key::Steps,
                    None => Key::Gradient,
                };
                c.legend_config().map(|l| Scale::new(l, c.legend_title_value(), key))
            }
            Mark::Heatmap(h) => h
                .legend_config()
                .map(|l| Scale::new(l, h.legend_title_value(), Key::Gradient)),
            Mark::Diagram(d) => {
                d.color_domain?;
                let key = if d.bins.is_some() { Key::Steps } else { Key::Gradient };
                d.scale_legend
                    .as_ref()
                    .map(|l| Scale::new(l, d.legend_title.as_deref(), key))
            }
            Mark::Xy(xy) => {
                let largest = xy.largest_diameter()?;
                xy.size_legend_config()
                    .map(|l| Scale::new(l, xy.size_legend_title_value(), Key::Sizes { largest }))
            }
            // Every other mark contributes nothing to the scale-legend
            // surface. Listed explicitly so adding a future variant
            // forces a deliberate decision rather than silently
            // defaulting to None.
            Mark::Annotation(_)
            | Mark::Area(_)
            | Mark::Band(_)
            | Mark::Bars(_)
            | Mark::BoxPlot(_)
            | Mark::Gauge(_)
            | Mark::Line(_)
            | Mark::Pie(_)
            | Mark::Rule(_)
            | Mark::Text(_)
            | Mark::Tick(_)
            | Mark::Treemap(_)
            | Mark::Violin(_)
            | Mark::Waterfall(_) => None,
        }
    }
}

impl From<Area> for Mark {
    fn from(area: Area) -> Self {
        Mark::Area(area)
    }
}

impl From<Bars> for Mark {
    fn from(bars: Bars) -> Self {
        Mark::Bars(bars)
    }
}

impl From<BoxPlot> for Mark {
    fn from(bp: BoxPlot) -> Self {
        Mark::BoxPlot(bp)
    }
}

impl From<Line> for Mark {
    fn from(line: Line) -> Self {
        Mark::Line(line)
    }
}

impl From<Pie> for Mark {
    fn from(pie: Pie) -> Self {
        Mark::Pie(pie)
    }
}

impl From<Gauge> for Mark {
    fn from(gauge: Gauge) -> Self {
        Mark::Gauge(gauge)
    }
}

impl From<Waterfall> for Mark {
    fn from(waterfall: Waterfall) -> Self {
        Mark::Waterfall(waterfall)
    }
}

impl From<Xy> for Mark {
    fn from(xy: Xy) -> Self {
        Mark::Xy(xy)
    }
}

impl From<Rule> for Mark {
    fn from(rule: Rule) -> Self {
        Mark::Rule(rule)
    }
}

impl From<Band> for Mark {
    fn from(band: Band) -> Self {
        Mark::Band(band)
    }
}

impl From<Tick> for Mark {
    fn from(tick: Tick) -> Self {
        Mark::Tick(tick)
    }
}

impl From<Heatmap> for Mark {
    fn from(heatmap: Heatmap) -> Self {
        Mark::Heatmap(heatmap)
    }
}

impl From<Diagram> for Mark {
    fn from(d: Diagram) -> Self {
        Self::Diagram(d)
    }
}

impl From<Treemap> for Mark {
    fn from(treemap: Treemap) -> Self {
        Mark::Treemap(treemap)
    }
}

impl From<Violin> for Mark {
    fn from(violin: Violin) -> Self {
        Mark::Violin(violin)
    }
}

impl From<Choropleth> for Mark {
    fn from(c: Choropleth) -> Self {
        Mark::Choropleth(c)
    }
}

impl From<Text> for Mark {
    fn from(t: Text) -> Self {
        Mark::Text(t)
    }
}

impl From<Annotation> for Mark {
    fn from(a: Annotation) -> Self {
        Mark::Annotation(a)
    }
}

pub mod alignment;
pub mod animation;
pub mod brush;
pub mod bullet;
pub mod cartesian;
pub mod chart;
pub mod color;
pub mod data;
pub mod design;
pub mod encoding;
pub mod facet;
pub mod feature;
pub mod field;
pub mod geo;
pub mod geometry;
pub mod item;
pub mod map;
pub mod palette;
pub mod parts;
pub mod pattern;
pub mod polar;
pub mod props;
pub mod record;
pub mod scale;
pub mod sparkline;
pub mod spatial;
pub mod specialty;
#[cfg(feature = "spectral")]
pub mod spectral;
pub mod stats;
pub mod sync;
pub mod target;
#[cfg(feature = "tatami")]
pub mod tatami;
pub mod text;
pub mod theme;
pub mod vector;
pub mod widget;

// Make our imports look like iced's built-in widgets
#[doc(hidden)]
pub use iced_core as core;

// Re-export iced::Function for `.with()` partial application
pub use core::Function;

// Re-export commonly used items for convenience
pub use self::chart::{chart, donut, hover};
pub use color::{Color, Pair};
pub use data::{Action, Data, Datum};
pub use design::Design;
pub use palette::{Palette, Resolved};
pub use scale::{Scale, Transform, XScale};
pub use target::Target;

pub use data::data;
pub use geo::{GeoData, MapScope, ProjectionKind};

pub use data::axis::{self, Axis, Orientation};
pub use data::legend;
pub use data::mark::diagram::{
    Diagram, RadarStyle, exploded_pie, funnel, hierarchical_treemap, radar, radar_with_style, radial_bars, rings,
    sankey, sunburst,
};
pub use data::mark::text::text;
pub use data::mark::{
    self, Annotation, Area, Band, BandOrientation, Bars, BoxPlot, Choropleth, ChoroplethEntry, Gauge, Heatmap,
    LegendEntry, Line, LineStyle, MapPoint, Mark, Pie, Rule, Text, TextAlign, TextItem, Tick, Treemap, Violin,
    Waterfall, Xy, annotation, area, areas, band, bar, bars, boxplot, bubble_map, bubble_map_with_labels, choropleth,
    choropleth_entry, choropleth_entry_available, entry, entry_from_data, gauge, heatmap, line, map_point, pie, rule,
    tick, treemap, violin, violin_entry, violin_from_data, waterfall, xy,
};
pub use data::tooltip::{ColoredText, Swatch, Tooltip, TooltipEntry};

pub use map::Map;
pub use sparkline::sparkline;

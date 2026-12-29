//! Property descriptors for gauge charts.

use crate::map::Map;

/// A property of a gauge chart.
#[derive(Debug, Clone, PartialEq)]
pub enum Property {
    /// Current value to display
    Value(f64),
    /// Arc sweep angle in degrees
    Sweep(f32),
    /// Arc thickness as proportion of radius
    Thickness(f32),
    /// Whether to show the center value label
    ShowValue(bool),
    /// Spacing between value text and unit label
    Spacing(f32),
    /// Gap before the tick marks in logical pixels.
    TickGap(f32),
    /// Major marks including both endpoints.
    MajorTicks(u16),
    /// Minor marks between each pair of major marks.
    MinorTicks(u8),
    /// Whether to show tick labels
    ShowTickLabels(bool),
    /// Whether to use gradient arc mode
    Gradient(bool),
    /// Whether to show a needle indicator
    ShowNeedle(bool),
    /// Needle line width in pixels
    NeedleWidth(f32),
}

impl Map for Property {}

impl Property {
    /// Applies this property to a Gauge mark.
    pub fn apply(&self, gauge: &mut crate::data::mark::gauge::Gauge) {
        match self {
            Property::Value(v) => gauge.value = *v,
            Property::Sweep(v) => gauge.sweep = v.clamp(90.0, 360.0),
            Property::Thickness(v) => gauge.thickness = v.clamp(0.05, 0.5),
            Property::ShowValue(v) => gauge.show_value = *v,
            Property::Spacing(v) => gauge.label_spacing = *v,
            Property::TickGap(v) => gauge.tick_gap = v.is_finite().then(|| v.max(0.)),
            Property::MajorTicks(v) => gauge.major_ticks = Some((*v).max(2)),
            Property::MinorTicks(v) => gauge.minor_ticks = Some(*v),
            Property::ShowTickLabels(v) => gauge.show_tick_labels = *v,
            Property::Gradient(v) => gauge.gradient = *v,
            Property::ShowNeedle(v) => gauge.show_needle = *v,
            Property::NeedleWidth(v) => gauge.needle_width = v.max(0.5),
        }
    }
}

pub use Property::{
    Gradient, MajorTicks, MinorTicks, NeedleWidth, ShowNeedle, ShowTickLabels, ShowValue, Spacing, Sweep, Thickness,
    TickGap, Value,
};

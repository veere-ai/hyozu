use crate::core::Size;
use crate::data::axis::tick;
use crate::mark::gauge::Gauge;

/// Geometry shared by the text and the painted sweep. The pivot can be
/// below the middle of the plot, or outside it for an unlabelled short arc.
pub(super) struct Dial {
    pub radius: f32,
    pub pivot: f32,
    pub value: f32,
    pub unit: f32,
    pub subtitle: f32,
}

impl Dial {
    pub const VALUE_SIZE: f32 = 0.35;

    pub fn fit(data: &Gauge, size: Size, sweep: f32) -> Self {
        let inner = 1. - data.thickness;
        let half = sweep / 2.;
        let mut width = half.min(std::f32::consts::FRAC_PI_2).sin();
        // Relative to the pivot, the outer edge reaches farthest below
        // it. For a short sweep the inner corner is the lowest point.
        let edge = -half.cos();
        let mut bottom = edge.max(inner * edge);
        if data.show_needle {
            bottom = bottom.max(data.pivot_radius);
        }

        // Measure the labels in radii, keeping fixed spacing in pixels.
        // Keep the number under the arc even for sweeps shorter than 180°.
        let value = if data.show_needle {
            inner * 0.35
        } else {
            (edge.max(0.) - 1.) * inner * 0.5
        };
        let has_unit = data.show_value && data.unit.is_some();
        let unit = if data.show_value {
            value + Self::VALUE_SIZE * 0.5
        } else {
            value
        };
        let subtitle = if has_unit { unit + Self::VALUE_SIZE * 0.25 } else { unit };
        let mut top = 1.;
        let mut margin = 0.;
        if let Some(ticks) = &data.ticks
            && matches!(ticks.style, tick::Style::Outset | tick::Style::Cross)
        {
            margin = ticks.mark_length.max(0.);
            if data.show_tick_labels {
                // The tick text is 10% of the radius, offset by 60% of that size.
                width += 0.16;
                top += 0.12;
                bottom += 0.12;
            }
        }
        let height = (size.height - 2. * margin).max(0.);
        let spacing = data.label_spacing.clamp(0., height / 4.);
        let mut radius = height / (top + bottom);
        let mut text_bottom = None;
        if data.show_value || data.subtitle.is_some() {
            width = width.max(inner * 0.90);
            let (tail, gaps) = if data.subtitle.is_some() {
                (subtitle + 0.07, usize::from(data.show_value) + usize::from(has_unit))
            } else if has_unit {
                (unit + 0.12, 1)
            } else {
                (value + 0.23, 0)
            };
            let gaps = gaps as f32 * spacing;
            radius = radius.min((height - gaps) / (top + tail));
            text_bottom = Some((tail, gaps));
        }
        let radius = radius.min((size.width / 2. - margin) / width).max(0.);
        let mut below = bottom * radius;
        if let Some((tail, gaps)) = text_bottom {
            below = below.max(radius * tail + gaps);
        }
        let pivot = (size.height + top * radius - below) / 2.;
        let unit = pivot + unit * radius + if data.show_value { spacing } else { 0. };
        Self {
            radius,
            pivot,
            value: pivot + value * radius,
            unit,
            subtitle: if has_unit {
                unit + Self::VALUE_SIZE * 0.25 * radius + spacing
            } else {
                unit
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Dial;
    use crate::core::Size;

    #[test]
    fn half_sweep_fills_the_plot_and_full_sweep_stays_centered() {
        let size = Size::new(480., 200.);
        let gauge = crate::gauge(0.6).range(0., 1.).subtitle("of target");
        let half = Dial::fit(&gauge, size, std::f32::consts::PI);
        assert!((half.radius - 200.).abs() < 0.01);
        assert!((half.pivot - 200.).abs() < 0.01);
        let full = Dial::fit(&gauge, size, std::f32::consts::TAU);
        assert_eq!((full.radius, full.pivot), (100., 100.));
        let dial = Dial::fit(&gauge.needle(true).unit("EUR"), size, std::f32::consts::PI);
        assert!(dial.pivot < dial.value && dial.value < dial.unit && dial.unit < dial.subtitle);
        assert!(dial.subtitle + 0.06 * dial.radius <= size.height);
    }
}

use super::graduation::Marks;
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
    pub baseline: bool,
    pub font_size: f32,
    gap: f32,
}

impl Dial {
    pub const VALUE_SIZE: f32 = 0.35;
    pub const CAPTION_SIZE: f32 = 0.35;

    /// Stack fitted paragraphs upward from the baseline. Measured heights
    /// account for long captions that had to shrink to fit the dial width.
    pub fn align(&mut self, value: f32, unit: f32, subtitle: f32) {
        if self.baseline {
            let mut y = self.pivot;
            for (position, height) in [
                (&mut self.subtitle, subtitle),
                (&mut self.unit, unit),
                (&mut self.value, value),
            ] {
                if height > 0. {
                    *position = y - height * 0.5;
                    y -= height + self.gap;
                }
            }
        }
    }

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
        let rim = Marks::outside(data);
        let mut top = 1. + rim.scale;
        let horizontal = width * rim.pixels;
        let lower = edge.max(0.) * rim.pixels;
        width *= top;
        bottom += edge.max(0.) * rim.scale;
        let baseline =
            !data.show_needle && (data.subtitle.is_some() || has_unit) && (sweep - std::f32::consts::PI).abs() < 1e-5;
        if let Some(ticks) = &data.ticks
            && matches!(ticks.style, tick::Style::Outset | tick::Style::Cross)
            && data.show_tick_labels
        {
            // A label spans up to .24 radii and clears the stroke by .035.
            width += 0.28;
            top += 0.17;
            bottom += 0.17;
        }
        let height = (size.height - rim.pixels - lower).max(0.);
        let spacing = data.label_spacing.clamp(0., height / 4.);
        let mut radius = height / (top + bottom);
        let mut text_bottom = None;
        if !baseline && (data.show_value || data.subtitle.is_some()) {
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
        let radius = radius.min((size.width / 2. - horizontal) / width).max(0.);
        let mut below = bottom * radius + lower;
        if let Some((tail, gaps)) = text_bottom {
            below = below.max(radius * tail + gaps);
        }
        let pivot = (size.height + top * radius + rim.pixels - below) / 2.;
        let unit = pivot + unit * radius + if data.show_value { spacing } else { 0. };
        // A semicircle's number has at most 1.4 inner radii of width.
        // Its outer corners stay in the circle up to .7 radii above the base.
        let mut font_size = radius * Self::VALUE_SIZE;
        let gap = spacing.min(radius * inner * 0.07);
        if baseline && data.show_value {
            let mut ems = 1.;
            let mut room = radius * inner * 0.7;
            if has_unit {
                room -= gap;
                ems += 0.5;
            }
            if data.subtitle.is_some() {
                room -= gap;
                ems += Self::CAPTION_SIZE;
            }
            font_size = font_size.min(room / ems);
        }
        Self {
            radius,
            baseline,
            font_size,
            gap,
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
        let mut measured = half;
        measured.align(70., 0., 24.);
        assert_eq!(measured.subtitle + 12., measured.pivot);
        assert!(measured.value + 35. < measured.subtitle - 12.);
        let full = Dial::fit(&gauge, size, std::f32::consts::TAU);
        assert_eq!((full.radius, full.pivot), (100., 100.));
        let dial = Dial::fit(&gauge.needle(true).unit("EUR"), size, std::f32::consts::PI);
        assert!(dial.pivot < dial.value && dial.value < dial.unit && dial.unit < dial.subtitle);
        assert!(dial.subtitle + 0.06 * dial.radius <= size.height);
    }
}

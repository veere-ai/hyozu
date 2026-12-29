//! Dial graduations. Work in radius units until the sweep has been fitted.
//! Explicit gaps and tick lengths keep their logical pixel size.
use crate::data::axis::tick::{Alignment, Frequency, Style, Ticks};
use crate::mark::gauge::Gauge;

#[derive(Default, Clone, Copy)]
pub(super) struct Length {
    pub pixels: f32,
    pub scale: f32,
}

impl Length {
    fn new(pixels: Option<f32>, scale: f32) -> Self {
        match pixels {
            Some(pixels) => Self {
                pixels: pixels.max(0.),
                scale: 0.,
            },
            None => Self { pixels: 0., scale },
        }
    }

    pub fn at(self, radius: f32) -> f32 {
        self.pixels + self.scale * radius
    }
}

#[derive(Default)]
pub(super) struct Marks {
    pub gap: Length,
    pub major: Length,
}

impl Marks {
    pub fn of(data: &Gauge, ticks: &Ticks) -> Self {
        let auto = matches!(ticks.frequency, Frequency::EveryItem) && ticks.mark_length == Ticks::default().mark_length;
        Self {
            gap: Length::new(data.tick_gap, 0.072),
            major: Length::new((!auto).then_some(ticks.mark_length), 0.08),
        }
    }

    pub fn outside(data: &Gauge) -> Length {
        let Some(ticks) = &data.ticks else {
            return Length::default();
        };
        let marks = Self::of(data, ticks);
        match ticks.style {
            Style::Outset => Length {
                pixels: marks.gap.pixels + marks.major.pixels,
                scale: marks.gap.scale + marks.major.scale,
            },
            Style::Cross => Length {
                pixels: marks.major.pixels * 0.5,
                scale: marks.major.scale * 0.5,
            },
            _ => Length::default(),
        }
    }
}

/// The positions shaped during layout also drive the marks in draw.
pub(super) fn values(data: &Gauge, ticks: &Ticks, length: f32) -> Vec<f64> {
    let range = data.max - data.min;
    if !length.is_finite() || length <= 0. || !range.is_finite() || range <= 0. {
        return Vec::new();
    }
    let ends = || vec![data.min, data.max];
    let interval = |step, alignment| {
        Ticks {
            frequency: Frequency::Interval(step),
            alignment,
            ..Ticks::default()
        }
        .interval(data.min, data.max)
        .map_or_else(ends, |(values, _)| values)
    };
    match &ticks.frequency {
        Frequency::Interval(step) => interval(*step, ticks.alignment),
        Frequency::Custom(vals) => vals.iter().copied().filter(|v| v.is_finite()).collect(),
        Frequency::FirstAndLast => ends(),
        Frequency::EveryNthItem(n) => interval(*n as f64, Alignment::SnapToStart),
        Frequency::EveryItem if data.major_ticks.is_some() || !data.show_tick_labels => {
            // Keep the middle mark on the crown of the dial at every size.
            let intervals = data.major_ticks.map_or_else(
                || usize::from((length / 68.).round().max(1.) as u16) * 2,
                |count| usize::from(count - 1),
            );
            (0..=intervals)
                .map(|i| data.min + range * (i as f64 / intervals as f64))
                .collect()
        }
        Frequency::EveryItem => {
            let raw = range / f64::from((length / 64.).clamp(2., 10.));
            let magnitude = 10.0_f64.powf(raw.log10().floor());
            let step = match raw / magnitude {
                r if r <= 1.5 => 1.,
                r if r <= 3.5 => 2.,
                r if r <= 7.5 => 5.,
                _ => 10.,
            };
            interval(step * magnitude, ticks.alignment)
        }
    }
}

pub(super) fn minors(data: &Gauge, ticks: &Ticks, span: f32) -> u8 {
    if let Some(count) = data.minor_ticks {
        return count;
    }
    if !matches!(ticks.frequency, Frequency::EveryItem) || ticks.style == Style::Cross {
        return 0;
    }
    match span {
        n if n >= 64. => 9,
        n if n >= 24. => 4,
        n if n >= 12. => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{Frequency, Marks, Ticks, minors, values};
    use crate::gauge;

    #[test]
    fn automatic_graduations_adapt_and_leave_explicit_positions_alone() {
        let ticks = Ticks::default();
        let auto = gauge(0.4).range(0., 1.).show_tick_labels(false);
        assert_eq!(Marks::outside(&auto).at(80.), 0.);
        assert!(values(&auto, &ticks, 280.).len() < values(&auto, &ticks, 640.).len());
        assert!(minors(&auto, &ticks, 34.) > 0);
        let explicit = Ticks {
            frequency: Frequency::Custom(vec![0.1, 0.7]),
            ..ticks.clone()
        };
        assert_eq!(minors(&auto, &explicit, 200.), 0);
        let authored = auto.major_ticks(3).minor_ticks(0).tick_gap(8.);
        assert_eq!(values(&authored, &ticks, 400.), [0., 0.5, 1.]);
        assert_eq!(values(&authored, &explicit, 400.), [0.1, 0.7]);
        assert_eq!(minors(&authored, &ticks, 200.), 0);
        assert_eq!(Marks::of(&authored, &ticks).gap.at(150.), 8.);
    }
}

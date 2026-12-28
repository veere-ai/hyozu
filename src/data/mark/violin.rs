use crate::color::Color;
use crate::data::axis::{self, Axis, Kind, Orientation};

pub use super::bar::Direction;
pub use super::boxplot::Stats as BoxStats;

#[derive(Debug, Clone)]
pub struct Entry {
    count: Option<usize>,
    /// Density curve points: (value, density) pairs, sorted by value
    pub(crate) density: Vec<(f64, f64)>,
    /// Optional box plot stats overlay
    pub(crate) stats: Option<BoxStats>,
    pub(crate) name: Option<String>,
    pub(crate) color: Option<Color>,
}

/// Creates a violin entry from pre-computed density points.
pub fn violin_entry(density: impl Into<Vec<(f64, f64)>>) -> Entry {
    Entry {
        count: None,
        density: density.into(),
        stats: None,
        name: None,
        color: None,
    }
}

/// Creates a violin entry by computing KDE from finite observations.
pub fn violin_from_data(values: &[f64]) -> Entry {
    let sorted = super::boxplot::sample(values);
    let Some(stats) = BoxStats::from_sorted(&sorted) else {
        return Entry {
            count: Some(0),
            ..violin_entry(vec![])
        };
    };
    let n = sorted.len();
    let min = stats.min;
    let max = stats.max;

    // Compute bandwidth using Silverman's rule of thumb
    let mean: f64 = sorted.iter().sum::<f64>() / n as f64;
    let variance: f64 = sorted.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64;
    let std_dev = variance.sqrt();
    let bandwidth = 1.06 * std_dev * (n as f64).powf(-0.2);
    let bandwidth = if bandwidth <= 0.0 { 1.0 } else { bandwidth };

    // Extend range slightly beyond data
    let range = max - min;
    let extend = range * 0.1 + bandwidth;
    let kde_min = min - extend;
    let kde_max = max + extend;

    // Evaluate KDE at regular intervals
    let num_points = 64;
    let step = (kde_max - kde_min) / (num_points - 1) as f64;

    let density: Vec<(f64, f64)> = (0..num_points)
        .map(|i| {
            let x = kde_min + i as f64 * step;
            let density = sorted
                .iter()
                .map(|&xi| gaussian_kernel((x - xi) / bandwidth))
                .sum::<f64>()
                / (n as f64 * bandwidth);
            (x, density)
        })
        .collect();

    Entry {
        count: Some(n),
        density,
        stats: Some(stats),
        name: None,
        color: None,
    }
}

fn gaussian_kernel(x: f64) -> f64 {
    (-(x * x) / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

impl Entry {
    /// Number of finite observations, unknown for pre-computed densities.
    pub fn count(&self) -> Option<usize> {
        self.count
    }

    /// The overlay's sample extrema and quartiles, absent for an empty sample
    /// or a density without an explicit overlay.
    pub fn stats(&self) -> Option<&BoxStats> {
        self.stats.as_ref()
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn with_color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    pub fn with_stats(mut self, min: f64, q1: f64, median: f64, q3: f64, max: f64) -> Self {
        self.stats = Some(BoxStats::new(min, q1, median, q3, max));
        self
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct Violin {
    pub(crate) entries: Vec<Entry>,
    pub(crate) direction: Direction,
    pub(crate) width: f32,     // max width proportion, default 0.8
    pub(crate) show_box: bool, // overlay mini box plot
}

/// Creates a violin chart from entries.
pub fn violin(entries: impl Into<Vec<Entry>>) -> Violin {
    Violin {
        entries: entries.into(),
        direction: Direction::default(),
        width: 0.8,
        show_box: true,
    }
}

impl Violin {
    pub fn horizontal(mut self) -> Self {
        self.direction = Direction::Horizontal;
        self
    }

    pub fn vertical(mut self) -> Self {
        self.direction = Direction::Vertical;
        self
    }

    pub fn show_box(mut self, show: bool) -> Self {
        self.show_box = show;
        self
    }

    pub fn with_width(mut self, width: f32) -> Self {
        self.width = width.clamp(0.1, 1.0);
        self
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    // Axis factory methods
    pub fn x_axis(&self) -> Axis {
        match self.direction {
            Direction::Vertical => Axis::groups(Orientation::Bottom, self.entries.iter().map(Entry::name)),
            Direction::Horizontal => Axis::new(Orientation::Bottom)
                .with_kind(Kind::Scalar)
                .with_ticks(axis::tick::Ticks::continuous()),
        }
    }

    pub fn y_axis(&self) -> Axis {
        match self.direction {
            Direction::Vertical => Axis::new(Orientation::Left)
                .with_kind(Kind::Scalar)
                .with_ticks(axis::tick::Ticks::continuous()),
            Direction::Horizontal => Axis::groups(Orientation::Left, self.entries.iter().map(Entry::name)),
        }
    }
}

impl From<Violin> for crate::Data {
    fn from(v: Violin) -> Self {
        use crate::data::IntoData;
        v.into_data()
    }
}

impl<const N: usize> From<[Entry; N]> for Violin {
    fn from(entries: [Entry; N]) -> Self {
        violin(entries.to_vec())
    }
}

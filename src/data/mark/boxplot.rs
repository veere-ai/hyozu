use crate::color::Color;
use crate::data::axis::{self, Axis, Kind, Orientation};

pub use super::bar::Direction;

/// The five values drawn by a box or a violin's box overlay.
#[derive(Debug, Clone)]
pub struct Stats {
    pub(crate) min: f64,
    pub(crate) q1: f64,
    pub(crate) median: f64,
    pub(crate) q3: f64,
    pub(crate) max: f64,
}

impl Stats {
    /// The endpoints are the whiskers, which may exclude outliers.
    pub fn new(min: f64, q1: f64, median: f64, q3: f64, max: f64) -> Self {
        Self {
            min,
            q1,
            median,
            q3,
            max,
        }
    }

    pub(super) fn from_sorted(sorted: &[f64]) -> Option<Self> {
        let min = *sorted.first()?;
        let max = *sorted.last()?;
        let quantile = |p: f64| {
            let k = p * (sorted.len() - 1) as f64;
            let f = k.floor() as usize;
            let c = (f + 1).min(sorted.len() - 1);
            let weight = k - f as f64;
            let delta = sorted[c] - sorted[f];
            if delta.is_finite() {
                sorted[f] + weight * delta
            } else {
                // Opposite finite extremes can overflow their difference.
                (1. - weight) * sorted[f] + weight * sorted[c]
            }
        };
        Some(Self::new(min, quantile(0.25), quantile(0.5), quantile(0.75), max))
    }

    /// Lower whisker. Violin overlays use the sample minimum.
    pub fn min(&self) -> f64 {
        self.min
    }

    /// First quartile.
    pub fn q1(&self) -> f64 {
        self.q1
    }

    /// Second quartile.
    pub fn median(&self) -> f64 {
        self.median
    }

    /// Third quartile.
    pub fn q3(&self) -> f64 {
        self.q3
    }

    /// Upper whisker. Violin overlays use the sample maximum.
    pub fn max(&self) -> f64 {
        self.max
    }
}

pub(super) fn sample(values: &[f64]) -> Vec<f64> {
    let mut sorted: Vec<_> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    sorted
}

/// A single box plot entry with pre-computed or raw statistics.
#[derive(Debug, Clone)]
pub struct Entry {
    stats: Option<Stats>,
    count: Option<usize>,
    outliers: Vec<f64>,
    pub(crate) name: Option<String>,
    pub(crate) color: Option<Color>,
}

/// Creates a box plot entry from pre-computed statistics.
pub fn entry(min: f64, q1: f64, median: f64, q3: f64, max: f64) -> Entry {
    Entry {
        stats: Some(Stats::new(min, q1, median, q3, max)),
        count: None,
        outliers: Vec::new(),
        name: None,
        color: None,
    }
}

/// Computes a box from finite observations. An empty sample keeps its
/// category but contributes no box or value to the axis.
pub fn entry_from_data(values: &[f64]) -> Entry {
    let sorted = sample(values);
    let mut stats = Stats::from_sorted(&sorted);
    let mut outliers = Vec::new();
    if let Some(s) = &mut stats {
        let margin = 1.5 * (s.q3 - s.q1);
        let first = sorted.partition_point(|&v| v < s.q1 - margin);
        let end = sorted.partition_point(|&v| v <= s.q3 + margin);
        s.min = sorted[first];
        s.max = sorted[end - 1];
        outliers.extend_from_slice(&sorted[..first]);
        outliers.extend_from_slice(&sorted[end..]);
    }
    Entry {
        stats,
        count: Some(sorted.len()),
        outliers,
        name: None,
        color: None,
    }
}

impl Entry {
    /// Number of finite observations, unknown for pre-computed entries.
    pub fn count(&self) -> Option<usize> {
        self.count
    }

    /// The plotted whiskers and quartiles, absent for an empty sample.
    pub fn stats(&self) -> Option<&Stats> {
        self.stats.as_ref()
    }

    /// The observations drawn beyond the whiskers.
    pub fn outliers(&self) -> &[f64] {
        &self.outliers
    }

    pub(crate) fn extent(&self) -> impl Iterator<Item = f64> {
        self.stats()
            .into_iter()
            .flat_map(|s| [s.min, s.max].into_iter().chain(self.outliers.iter().copied()))
    }

    /// Sets the name for this entry (used in legends and axis labels).
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets the color for this entry.
    pub fn with_color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Sets explicit outlier values for this entry.
    pub fn with_outliers(mut self, outliers: impl Into<Vec<f64>>) -> Self {
        self.outliers = outliers.into();
        self
    }

    /// Returns the name of this entry, if set.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

/// A box plot specification showing statistical distributions.
#[derive(Debug, Clone)]
pub struct BoxPlot {
    pub(crate) entries: Vec<Entry>,
    pub(crate) direction: Direction,
    /// Box width proportion (like bar Size), default 0.6
    pub(crate) width: f32,
}

/// Creates a box plot from entries.
pub fn boxplot(entries: impl Into<Vec<Entry>>) -> BoxPlot {
    BoxPlot {
        entries: entries.into(),
        direction: Direction::default(),
        width: 0.6,
    }
}

impl BoxPlot {
    /// Sets the direction to horizontal.
    pub fn horizontal(mut self) -> Self {
        self.direction = Direction::Horizontal;
        self
    }

    /// Sets the direction to vertical.
    pub fn vertical(mut self) -> Self {
        self.direction = Direction::Vertical;
        self
    }

    /// Sets the box width proportion (clamped to [0.1, 1.0]).
    pub fn with_width(mut self, width: f32) -> Self {
        self.width = width.clamp(0.1, 1.0);
        self
    }

    /// Returns the direction of the box plot.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Returns the entries.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Creates the appropriate x-axis for this box plot.
    pub fn x_axis(&self) -> Axis {
        match self.direction {
            Direction::Vertical => Axis::groups(Orientation::Bottom, self.entries.iter().map(Entry::name)),
            Direction::Horizontal => Axis::new(Orientation::Bottom)
                .with_kind(Kind::Scalar)
                .with_ticks(axis::tick::Ticks::continuous()),
        }
    }

    /// Creates the appropriate y-axis for this box plot.
    pub fn y_axis(&self) -> Axis {
        match self.direction {
            Direction::Vertical => Axis::new(Orientation::Left)
                .with_kind(Kind::Scalar)
                .with_ticks(axis::tick::Ticks::continuous()),
            Direction::Horizontal => Axis::groups(Orientation::Left, self.entries.iter().map(Entry::name)),
        }
    }
}

impl From<BoxPlot> for crate::Data {
    fn from(bp: BoxPlot) -> Self {
        use crate::data::IntoData;
        bp.into_data()
    }
}

// Allow creating from array of entries
impl<const N: usize> From<[Entry; N]> for BoxPlot {
    fn from(entries: [Entry; N]) -> Self {
        boxplot(entries.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxplot_and_violin_share_quartiles_but_draw_different_whiskers() {
        let sample = [100., 3., 4., 1., 2., -100., 5., 6.];
        let boxes = boxplot([entry_from_data(&sample)]);
        let violins = crate::violin([crate::violin_from_data(&sample)]);
        let b = &boxes.entries()[0];
        let v = &violins.entries()[0];
        assert_eq!(b.count(), Some(8));
        assert_eq!(v.count(), Some(8));
        assert_eq!(b.outliers(), &[-100., 100.]);
        let whiskers = b.stats().expect("box");
        let overlay = v.stats().expect("overlay");
        for stats in [whiskers, overlay] {
            assert_eq!((stats.q1(), stats.median(), stats.q3()), (1.75, 3.5, 5.25));
        }
        assert_eq!((whiskers.min(), whiskers.max()), (1., 6.));
        assert_eq!((overlay.min(), overlay.max()), (-100., 100.));
    }

    #[test]
    fn empty_samples_have_no_stats_and_precomputed_entries_have_no_count() {
        for sample in [&[][..], &[f64::NAN, f64::INFINITY]] {
            let b = entry_from_data(sample);
            let v = crate::violin_from_data(sample);
            assert_eq!((b.count(), v.count()), (Some(0), Some(0)));
            assert!(b.stats().is_none() && v.stats().is_none());
            assert!(b.outliers().is_empty() && b.extent().next().is_none());
        }
        let b = entry(1., 2., 3., 4., 5.).with_outliers([12.]);
        let v = crate::violin_entry([(0., 1.)]).with_stats(1., 2., 3., 4., 5.);
        assert_eq!((b.count(), v.count()), (None, None));
        assert_eq!(b.outliers(), &[12.]);
        assert_eq!(v.stats().expect("overlay").median(), 3.);
    }
}

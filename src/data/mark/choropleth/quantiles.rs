//! Observed limits for rank-based choropleth colors and their key.

use super::ChoroplethEntry;

#[derive(Debug, Clone)]
pub(crate) struct Quantiles {
    pub(crate) ranges: Vec<(f64, f64)>,
}

impl Quantiles {
    pub(super) fn of(entries: &[ChoroplethEntry], count: u8) -> Self {
        let mut values: Vec<_> = entries
            .iter()
            .filter_map(|entry| entry.value.filter(|v| v.is_finite()))
            .collect();
        values.sort_by(f64::total_cmp);
        let bins = usize::from(count).min(values.len());
        let mut ranges: Vec<(f64, f64)> = Vec::with_capacity(bins);
        let mut previous = 0;
        for (index, &value) in values.iter().enumerate() {
            let rank = index * bins / values.len();
            if let Some((_, high)) = ranges.last_mut()
                && (rank == previous || value == *high)
            {
                *high = value;
            } else {
                ranges.push((value, value));
                previous = rank;
            }
        }
        Self { ranges }
    }

    pub(crate) fn unit(&self, index: usize) -> f32 {
        if self.ranges.len() <= 1 {
            return 0.5;
        }
        index as f32 / (self.ranges.len() - 1) as f32
    }

    pub(crate) fn position(&self, value: f64) -> f32 {
        self.unit(self.ranges.partition_point(|&(_, high)| high < value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{choropleth_entry, choropleth_entry_available};

    #[test]
    fn ties_share_a_color_and_missing_values_have_no_rank() {
        let mut entries: Vec<_> = [6., 2., 1., 2., 2., 8., f64::NAN]
            .into_iter()
            .enumerate()
            .map(|(i, x)| choropleth_entry(i.to_string(), x))
            .collect();
        entries.push(choropleth_entry_available("blank"));
        let ranks = Quantiles::of(&entries, 3);
        assert_eq!(ranks.ranges, [(1., 2.), (6., 8.)]);
        assert_eq!(ranks.position(2.), 0.);
        assert_eq!(ranks.position(6.), 1.);
        assert!(Quantiles::of(&entries[6..], 5).ranges.is_empty());
        assert_eq!(Quantiles::of(&entries[3..5], 5).position(2.), 0.5);
    }
}

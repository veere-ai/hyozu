//! Equal-area tile layouts for choropleths.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use super::GeoData;
use crate::core::{Point, Rectangle, Size};
use crate::feature::Id;

/// A grid of equal squares keyed by geographic feature ID.
/// Each tile keeps its feature's original name, value and interaction target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tiles(Arc<[(Id, u16, u16)]>);

impl Tiles {
    /// Place feature IDs in zero-based (column, row) cells, starting at the
    /// upper left. A repeated ID or occupied cell keeps its first placement.
    pub fn new<I: Into<Id>>(cells: impl IntoIterator<Item = (I, u16, u16)>) -> Self {
        let mut ids = HashSet::new();
        let mut occupied = HashSet::new();
        Self(
            cells
                .into_iter()
                .filter_map(|(id, x, y)| {
                    let id = id.into();
                    if ids.contains(&id) || !occupied.insert((x, y)) {
                        return None;
                    }
                    ids.insert(id.clone());
                    Some((id, x, y))
                })
                .collect(),
        )
    }

    /// A compact map keyed by USPS codes. DC has its own cell when
    /// present in the atlas. Empty cells preserve relative positions.
    pub fn us_states() -> Self {
        static GRID: OnceLock<Tiles> = OnceLock::new();
        GRID.get_or_init(|| {
            let rows = [
                "AK .. .. .. .. .. .. .. .. .. ME",
                ".. .. .. .. .. .. .. .. .. VT NH",
                "WA ID MT ND MN WI MI .. NY MA RI",
                "OR NV WY SD IA IL IN OH PA NJ CT",
                "CA UT CO NE MO KY WV VA MD DE ..",
                ".. AZ NM KS AR TN NC SC DC .. ..",
                ".. .. .. OK LA MS AL GA .. .. ..",
                "HI .. .. TX .. .. .. .. FL .. ..",
            ];
            Tiles::new(rows.into_iter().enumerate().flat_map(|(y, row)| {
                row.split_whitespace()
                    .enumerate()
                    .filter_map(move |(x, id)| (id != "..").then_some((id, x as u16, y as u16)))
            }))
        })
        .clone()
    }

    pub(crate) fn layout(&self, atlas: &GeoData, size: Size) -> impl Iterator<Item = (Id, Rectangle)> {
        let (columns, rows) = self.0.iter().fold((1., 1.), |(w, h): (f32, f32), &(_, x, y)| {
            (w.max(f32::from(x) + 1.), h.max(f32::from(y) + 1.))
        });
        let pitch = (size.width / columns).min(size.height / rows);
        let side = pitch * 0.92;
        let left = (size.width - columns * pitch + pitch - side) / 2.;
        let top = (size.height - rows * pitch + pitch - side) / 2.;
        self.0.iter().filter_map(move |(id, x, y)| {
            atlas.id_index().contains_key(id).then(|| {
                let origin = Point::new(left + f32::from(*x) * pitch, top + f32::from(*y) * pitch);
                (id.clone(), Rectangle::new(origin, Size::new(side, side)))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_has_one_unique_cell_per_state_and_dc() {
        let grid = Tiles::us_states();
        assert_eq!(grid.0.len(), 51);
        for id in ["AK", "HI", "DC", "RI"] {
            assert!(grid.0.iter().any(|tile| tile.0.as_str() == id));
        }
    }

    #[test]
    fn custom_tiles_keep_the_first_placement() {
        let grid = Tiles::new([("A", 0, 0), ("A", 0, 1), ("B", 0, 0), ("B", 0, 1)]);
        assert_eq!(&*grid.0, &[("A".into(), 0, 0), ("B".into(), 0, 1)]);
    }
}

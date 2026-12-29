//! Equal-area tile layouts for choropleths.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use super::GeoData;
use crate::core::{Point, Size};
use crate::feature::Id;
use crate::widget::canvas::Path;
use crate::widget::renderer::geometry::path::lyon_path::Event;
use crate::widget::renderer::geometry::path::lyon_path::iterator::PathIterator;

/// A grid of equal squares keyed by geographic feature ID.
/// Each tile keeps its feature's original name, value and interaction target.
#[derive(Debug, Clone, PartialEq)]
pub struct Tiles {
    cells: Arc<[(Id, u16, u16)]>,
    radius: f32,
}

// The radius setter maps NaN to zero.
impl Eq for Tiles {}

impl Tiles {
    /// Place feature IDs in zero-based (column, row) cells, starting at the
    /// upper left. A repeated ID or occupied cell keeps its first placement.
    pub fn new<I: Into<Id>>(cells: impl IntoIterator<Item = (I, u16, u16)>) -> Self {
        let mut ids = HashSet::new();
        let mut occupied = HashSet::new();
        Self {
            cells: cells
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
            radius: 0.,
        }
    }

    /// Set corner radius in logical pixels. Zero keeps corners square.
    /// The radius cannot exceed half the side of a tile.
    pub fn radius(mut self, pixels: f32) -> Self {
        self.radius = pixels.max(0.);
        self
    }

    /// A compact map keyed by USPS codes with 4 px corners. DC has its own cell when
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
            .radius(4.)
        })
        .clone()
    }

    pub(crate) fn layout(&self, atlas: &GeoData, size: Size) -> impl Iterator<Item = (Id, Vec<(f32, f32)>)> {
        let (columns, rows) = self.cells.iter().fold((1., 1.), |(w, h): (f32, f32), &(_, x, y)| {
            (w.max(f32::from(x) + 1.), h.max(f32::from(y) + 1.))
        });
        let pitch = (size.width / columns).min(size.height / rows);
        let side = pitch * 0.92;
        let left = (size.width - columns * pitch + pitch - side) / 2.;
        let top = (size.height - rows * pitch + pitch - side) / 2.;
        let shape = outline(side, self.radius);
        self.cells
            .iter()
            .filter(move |(id, _, _)| atlas.id_index().contains_key(id))
            .map(move |(id, x, y)| {
                let x = left + f32::from(*x) * pitch;
                let y = top + f32::from(*y) * pitch;
                (id.clone(), shape.iter().map(|(dx, dy)| (x + dx, y + dy)).collect())
            })
    }
}

// Flatten one outline per grid layout. The translated rings supply fills,
// hover outlines and hit testing, so the transparent corners stay inert.
fn outline(side: f32, radius: f32) -> Vec<(f32, f32)> {
    if radius == 0. || side <= 0. {
        return vec![(0., 0.), (side, 0.), (side, side), (0., side)];
    }
    let path = Path::rounded_rectangle(Point::ORIGIN, Size::new(side, side), radius.min(side / 2.).into());
    path.raw()
        .iter()
        .flattened(0.05)
        .filter_map(|event| match event {
            Event::Begin { at } | Event::Line { to: at, .. } => Some((at.x, at.y)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_has_one_unique_cell_per_state_and_dc() {
        let grid = Tiles::us_states();
        assert_eq!(grid.cells.len(), 51);
        for id in ["AK", "HI", "DC", "RI"] {
            assert!(grid.cells.iter().any(|tile| tile.0.as_str() == id));
        }
    }

    #[test]
    fn custom_tiles_keep_the_first_placement() {
        let grid = Tiles::new([("A", 0, 0), ("A", 0, 1), ("B", 0, 0), ("B", 0, 1)]);
        assert_eq!(&*grid.cells, &[("A".into(), 0, 0), ("B".into(), 0, 1)]);
    }
}

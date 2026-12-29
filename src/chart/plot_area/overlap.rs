//! Coincident observations share a circle. Each mark paints once and its
//! rows retain separate pointer targets inside the mark's sector.

use std::f32::consts::{FRAC_PI_2, TAU};

use super::{AxisSide, pie, xy};
use crate::core::Point;
use crate::line::marker::Shape;
use crate::mark::xy::{CoordKind, Overlap};
use crate::widget::canvas::Path;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Layout<'a> {
    rows: Vec<Row<'a>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    secondary: bool,
    mode: Overlap,
    diameter: u32,
    x: u64,
    y: u64,
}

struct Row<'a> {
    key: Key,
    mark: usize,
    diameter: &'a mut f32,
    share: &'a mut Option<Share>,
}

impl<'a> Layout<'a> {
    pub fn collect(&mut self, mark: usize, side: AxisSide, data: &crate::Xy, state: &'a mut xy::State) {
        let Some(mode) = data.overlap else { return };
        if data.coord_kind != CoordKind::Cartesian
            || data.strip_categories().is_some()
            || data.size_by.is_some()
            || data.marker.shape != Shape::Circle
            || data.opacity <= 0.
        {
            return;
        }
        state.shares.resize(data.points.len(), None);
        // IEEE signed zeros represent one coordinate. Keep every other
        // finite value distinct, including points that project to one pixel.
        let bits = |v: f64| if v == 0. { 0 } else { v.to_bits() };
        for ((p, diameter), share) in data.points.iter().zip(&mut state.resolved_sizes).zip(&mut state.shares) {
            if p.x.is_finite() && p.y.is_finite() && diameter.is_finite() && *diameter > 0. {
                let key = Key {
                    secondary: side == AxisSide::Secondary,
                    mode,
                    diameter: diameter.to_bits(),
                    x: bits(p.x),
                    y: bits(p.y),
                };
                self.rows.push(Row {
                    key,
                    mark,
                    diameter,
                    share,
                });
            }
        }
    }

    pub fn place(mut self) {
        // A stable sort keeps marks in palette order and rows in source order.
        self.rows.sort_by_key(|row| row.key);
        for group in self.rows.chunk_by_mut(|a, b| a.key == b.key) {
            let total = group.len();
            if total < 2 {
                continue;
            }
            let mode = group[0].key.mode;
            let diameter = *group[0].diameter;
            let size = match mode {
                Overlap::Equal => diameter + 2. * (total - 1).min(3) as f32,
                Overlap::Proportional => diameter * (1. + 0.52 * (total - 1) as f32).sqrt(),
            };
            let same_mark = |a: &Row<'_>, b: &Row<'_>| a.mark == b.mark;
            let units = match mode {
                Overlap::Equal => group.chunk_by(same_mark).count(),
                Overlap::Proportional => total,
            };
            let mut before = 0;
            for rows in group.chunk_by_mut(same_mark) {
                let count = rows.len();
                let start = before as f32 / units as f32;
                before += if mode == Overlap::Equal { 1 } else { count };
                let end = before as f32 / units as f32;
                for (index, row) in rows.iter_mut().enumerate() {
                    *row.diameter = size;
                    *row.share = Some(Share {
                        mode,
                        start,
                        end,
                        index,
                        count,
                        total,
                    });
                }
            }
        }
    }
}

/// Start and end are clockwise turns from the chosen mode's origin.
#[derive(Clone, Copy)]
pub(super) struct Share {
    mode: Overlap,
    start: f32,
    end: f32,
    index: usize,
    pub count: usize,
    pub total: usize,
}

impl Share {
    fn origin(self) -> f32 {
        match self.mode {
            Overlap::Equal => 0.,
            Overlap::Proportional => -FRAC_PI_2,
        }
    }

    pub fn path(self, center: Point, radius: f32) -> Option<Path> {
        if self.index != 0 {
            return None;
        }
        if self.count == self.total {
            return Some(Path::circle(center, radius));
        }
        let start = self.start * TAU + self.origin();
        let end = self.end * TAU + self.origin();
        Some(pie::slice_path(center, 0., radius, start, end, 0., 0.))
    }

    pub fn contains(self, center: Point, cursor: Point) -> bool {
        if cursor == center {
            return self.start == 0. && self.index == 0;
        }
        let delta = cursor - center;
        let turn = ((delta.y.atan2(delta.x) - self.origin()).rem_euclid(TAU) / TAU).fract();
        if !(self.start..self.end).contains(&turn) {
            return false;
        }
        let fraction = (turn - self.start) / (self.end - self.start);
        self.index == ((fraction * self.count as f32) as usize).min(self.count - 1)
    }
}

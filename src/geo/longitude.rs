//! A continuous longitude frame for regional maps crossing the date line.

use std::borrow::Cow;

use super::{GeoBounds, GeoFeature, MapScope, us_inset};

type Ring = Vec<(f32, f32)>;

impl GeoBounds {
    /// Preserve the usual projection for ordinary crops and presets.
    pub(super) fn meridian(self) -> f32 {
        if self.min_lon < -180. || self.max_lon > 180. {
            self.min_lon.midpoint(self.max_lon)
        } else {
            0.
        }
    }
}

impl MapScope {
    /// Longitude in this scope's continuous degree interval. For example,
    /// a crop from 165° to 190° places −172° at 188°. Use the original
    /// longitude for data readback and this one for geographic placement.
    #[must_use]
    pub fn longitude(self, lon: f32) -> f32 {
        around(self.bounds().meridian(), lon)
    }

    /// Visible land in the same degree interval as [Self::longitude].
    /// Split at the opposite meridian before filtering so a closing edge
    /// never crosses the middle of a focused view.
    #[must_use]
    pub fn rings(self, feature: &GeoFeature) -> Cow<'_, [Vec<(f32, f32)>]> {
        let bounds = self.bounds();
        let center = bounds.meridian();
        if center == 0.
            && let Some(extent) = feature.bounds()
            && extent.min_lon >= -180.
            && extent.max_lon <= 180.
            && feature
                .polygons
                .iter()
                .all(|ring| ring.windows(2).all(|p| (p[0].0 - p[1].0).abs() <= 180.))
        {
            let visible = extent.intersects(&bounds)
                || (self == Self::UnitedStates
                    && feature
                        .polygons
                        .iter()
                        .flatten()
                        .any(|&(x, y)| us_inset(x, y).is_some()));
            return Cow::Borrowed(if visible { &feature.polygons } else { &[] });
        }

        Cow::Owned(
            feature
                .polygons
                .iter()
                .flat_map(|ring| split(center, ring.clone()))
                .filter(|ring| {
                    let Some(&(x, y)) = ring.first() else { return false };
                    let mut extent = GeoBounds::new(x, y, x, y);
                    for &(x, y) in ring {
                        if self == Self::UnitedStates && us_inset(x, y).is_some() {
                            return true;
                        }
                        extent.extend(x, y);
                    }
                    bounds.intersects(&extent)
                })
                .collect(),
        )
    }
}

/// Preserve both distinct edge coordinates of a full-width view.
pub(super) fn around(center: f32, lon: f32) -> f32 {
    if (center - 180. ..=center + 180.).contains(&lon) {
        return lon;
    }
    // Translate by whole turns. Subtracting the center in f32 first can
    // lose a bit for the same event expressed in the other convention.
    let delta = f64::from(lon) - f64::from(center);
    (f64::from(lon) - 360. * (delta / 360.).round()) as f32
}

/// Unroll adjacent vertices along the short arc. If the resulting ring
/// crosses the cut, keep both halves on their own side of the map.
pub(super) fn split(center: f32, mut ring: Ring) -> impl Iterator<Item = Ring> {
    let mut previous = center;
    let mut west = center;
    let mut east = center;
    for (lon, _) in &mut ring {
        *lon = around(previous, *lon);
        previous = *lon;
        west = west.min(*lon);
        east = east.max(*lon);
    }

    let boundary = if east > center + 180. {
        Some((center + 180., 360.))
    } else if west < center - 180. {
        Some((center - 180., -360.))
    } else {
        None
    };
    let other = boundary.map(|(edge, shift)| {
        let mut far = clip(&ring, edge, shift > 0.);
        for (x, _) in &mut far {
            *x -= shift;
        }
        ring = clip(&ring, edge, shift < 0.);
        far
    });
    std::iter::once(ring).chain(other).filter(|piece| piece.len() >= 3)
}

/// Clip a closed polygon against one meridian, including its closing edge.
fn clip(ring: &[(f32, f32)], edge: f32, east: bool) -> Ring {
    let Some(&(mut x, mut y)) = ring.last() else {
        return Vec::new();
    };
    let inside = |lon| if east { lon >= edge } else { lon <= edge };
    let mut result = Vec::new();
    for &(next_x, next_y) in ring {
        if inside(x) != inside(next_x) {
            let t = (edge - x) / (next_x - x);
            result.push((edge, y + (next_y - y) * t));
        }
        if inside(next_x) {
            result.push((next_x, next_y));
        }
        (x, y) = (next_x, next_y);
    }
    if ring.first() == ring.last() && result.first() != result.last() {
        result.push(result[0]);
    }
    result
}

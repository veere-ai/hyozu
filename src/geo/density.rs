//! Screen-space observation density over an existing geographic plane.

use std::cell::RefCell;
use std::sync::Arc;

use super::{MapScope, Projection, ProjectionKind};
use crate::core::image::Handle;
use crate::core::{Color, Point, Size};

/// A relative density reading. Every location has unit weight, regardless
/// of its bubble size or category. The peak is local to this viewport and
/// set of records. This is not a rate per unit of geographic area.
#[derive(Clone, Debug, PartialEq)]
pub struct Density {
    points: Arc<[(f32, f32)]>,
    bandwidth: f32,
}

impl Density {
    /// Retain the active records' coordinates, including coincident points.
    pub fn new(points: &[crate::MapPoint]) -> Self {
        Self {
            points: points
                .iter()
                .map(|p| (p.get_lon() as f32, p.get_lat() as f32))
                .filter(|(lon, lat)| lon.is_finite() && (-90.0..=90.0).contains(lat))
                .collect(),
            bandwidth: 16.,
        }
    }

    /// Standard deviation of the Gaussian in logical pixels. Default 16.
    pub fn bandwidth(mut self, pixels: f32) -> Self {
        if pixels.is_finite() && pixels > 0. {
            self.bandwidth = pixels;
        }
        self
    }

    /// Number of active observations, before smoothing.
    pub fn count(&self) -> usize {
        self.points.len()
    }
}

#[derive(PartialEq)]
struct Key {
    source: Density,
    scope: MapScope,
    projection: ProjectionKind,
    size: Size,
}

/// One field and one painted image per map. Neither hover nor theme
/// changes recompute the field. A new filter replaces the prior grid.
pub(crate) struct Grid {
    key: Key,
    width: usize,
    height: usize,
    values: Vec<f32>,
    painted: RefCell<Option<(Vec<Color>, Handle)>>,
}

impl Grid {
    pub fn layout(
        cache: &mut Option<Self>,
        source: Option<&Density>,
        scope: MapScope,
        projection: ProjectionKind,
        fitted: &Projection,
        size: Size,
    ) {
        let Some(source) = source.filter(|source| {
            source.count() != 0
                && size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.
                && size.height > 0.
        }) else {
            *cache = None;
            return;
        };
        let key = Key {
            source: source.clone(),
            scope,
            projection,
            size,
        };
        if cache.as_ref().is_some_and(|grid| grid.key == key) {
            return;
        }
        // Four samples per standard deviation, capped independently on
        // both axes. Work is linear in observations plus bounded blur.
        let axis = |length: f32| (length / (source.bandwidth * 0.25).max(1.)).ceil().clamp(1., 768.) as usize;
        let width = axis(size.width);
        let height = axis(size.height);
        let mut grid = Self {
            key,
            width,
            height,
            values: vec![0.; width * height],
            painted: RefCell::default(),
        };
        for &(lon, lat) in source.points.iter() {
            let (x, y) = fitted.project(lon, lat);
            if let Some(weights) = grid.weights(Point::new(x, y)) {
                for (i, w) in weights {
                    grid.values[i] += w;
                }
            }
        }
        // Transpose on each pass to keep both convolutions contiguous.
        let horizontal = blur(&grid.values, width, source.bandwidth * width as f32 / size.width);
        grid.values = blur(&horizontal, height, source.bandwidth * height as f32 / size.height);
        let peak = grid.values.iter().copied().fold(0., f32::max);
        if peak > 0. {
            for sample in &mut grid.values {
                *sample /= peak;
            }
        }
        *cache = Some(grid);
    }

    // Splat and read in the same cell-centred frame as the raster.
    fn weights(&self, p: Point) -> Option<[(usize, f32); 4]> {
        let size = self.key.size;
        if !(0.0..=size.width).contains(&p.x) || !(0.0..=size.height).contains(&p.y) {
            return None;
        }
        let x = (p.x * self.width as f32 / size.width - 0.5).clamp(0., (self.width - 1) as f32);
        let y = (p.y * self.height as f32 / size.height - 0.5).clamp(0., (self.height - 1) as f32);
        let i = x as usize + y as usize * self.width;
        let right = (i + 1).min(self.values.len() - 1);
        let down = (i + self.width).min(self.values.len() - 1);
        let diagonal = (down + 1).min(self.values.len() - 1);
        let (u, v) = (x.fract(), y.fract());
        Some([
            (i, (1. - u) * (1. - v)),
            (right, u * (1. - v)),
            (down, (1. - u) * v),
            (diagonal, u * v),
        ])
    }

    pub fn sample(&self, p: Point) -> Option<(f32, usize)> {
        let level: f32 = self.weights(p)?.iter().map(|&(i, w)| self.values[i] * w).sum();
        (level >= 0.005).then_some((level, self.key.source.count()))
    }

    pub fn image(&self, stops: &[Color]) -> Handle {
        if let Some((colors, image)) = &*self.painted.borrow()
            && colors == stops
        {
            return image.clone();
        }
        let ramp: Vec<_> = (0..=255)
            .map(|i| {
                let t = i as f32 / 255.;
                let mut ink = crate::palette::sample_gradient(stops, t);
                ink.a *= (t * 4.).min(1.);
                ink.into_rgba8()
            })
            .collect();
        let rgba: Vec<_> = self
            .values
            .iter()
            .flat_map(|v| ramp[(v * 255.).round() as usize])
            .collect();
        let image = Handle::from_rgba(self.width as u32, self.height as u32, rgba);
        self.painted.replace(Some((stops.to_vec(), image.clone())));
        image
    }
}

fn blur(input: &[f32], width: usize, sigma: f32) -> Vec<f32> {
    let height = input.len() / width;
    let sigma = sigma.max(f32::MIN_POSITIVE);
    let radius = ((3. * sigma).ceil() as usize).min(width - 1);
    let kernel: Vec<_> = (0..=radius)
        .map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp())
        .collect();
    let mut output = vec![0.; input.len()];
    for (y, row) in input.chunks_exact(width).enumerate() {
        for x in 0..width {
            let start = x.saturating_sub(radius);
            let end = (x + radius + 1).min(width);
            output[x * height + y] = row[start..end]
                .iter()
                .enumerate()
                .map(|(i, v)| kernel[x.abs_diff(start + i)] * v)
                .sum();
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::GeoBounds;
    use crate::map_point;

    #[test]
    fn density_counts_records_across_the_seam_and_refilters() {
        let size = Size::new(420., 320.);
        let scope = MapScope::Custom(GeoBounds::new(163., -31., 191., -8.));
        let projection = ProjectionKind::Equirectangular;
        let fit = Projection::new(projection).fit_scope(size.width, size.height, scope);
        let field = Density::new(&[
            map_point(-18., -178., 2.),
            map_point(-18., 182., 3.),
            map_point(-18., 170., 90.),
        ]);
        let mut cache = None;
        Grid::layout(&mut cache, Some(&field), scope, projection, &fit, size);
        let sample = |cache: &Option<Grid>, lon| {
            let (x, y) = fit.project(lon, -18.);
            cache.as_ref().and_then(|grid| grid.sample(Point::new(x, y)))
        };
        assert!(matches!(sample(&cache, 182.), Some((v, 3)) if v > 0.98));
        assert!(matches!(sample(&cache, 170.), Some((v, 3)) if (0.48..=0.51).contains(&v)));
        let filtered = Density::new(&[map_point(-18., 170., 90.)]);
        Grid::layout(&mut cache, Some(&filtered), scope, projection, &fit, size);
        assert_eq!(sample(&cache, 182.), None);
        assert!(matches!(sample(&cache, 170.), Some((v, 1)) if v > 0.98));
    }
}

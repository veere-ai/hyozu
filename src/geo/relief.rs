//! Inverse sampling of cell-centred global rasters on the fitted plot.

use std::cell::RefCell;
use std::sync::Arc;

use super::{MapScope, Projection, ProjectionKind};
use crate::core::image::Handle;
use crate::core::{Color, Size};

/// A global north-up equirectangular shaded-relief atlas. Pixel centres
/// start half a cell east of 180° W and half a cell south of 90° N.
/// No external resources are fetched by the renderer.
pub struct Relief {
    shade: Grid,
    elevation: Option<Grid>,
    levels: Vec<Level>,
}

struct Level {
    width: u32,
    load: fn() -> Option<Arc<Relief>>,
}

impl Relief {
    /// Supply one byte of intensity per cell, from shadow (0) through
    /// neutral (128) to highlight (255), in row-major order.
    pub fn new(width: u32, height: u32, shade: Vec<u8>) -> Option<Self> {
        Some(Self {
            shade: Grid::new(width, height, shade)?,
            elevation: None,
            levels: Vec::new(),
        })
    }

    /// Supply optional hypsometric tint at an independent resolution.
    /// One byte per cell, 128 at sea level and steps of 64 m. Values
    /// below 128 identify the seabed.
    pub fn elevation(mut self, width: u32, height: u32, elevation: Vec<u8>) -> Option<Self> {
        self.elevation = Some(Grid::new(width, height, elevation)?);
        Some(self)
    }

    /// Register a lazily loaded higher-resolution level by global pixel
    /// width. The loader may share decoded data across charts.
    pub fn detail(mut self, width: u32, load: fn() -> Option<Arc<Relief>>) -> Self {
        if width as usize > self.shade.width {
            self.levels.push(Level { width, load });
            self.levels.sort_by_key(|level| level.width);
        }
        self
    }

    fn select(self: &Arc<Self>, world: f32) -> Arc<Self> {
        let mut width = self.shade.width as f32;
        for level in &self.levels {
            if world <= width {
                break;
            }
            width = level.width as f32;
        }
        self.levels
            .iter()
            .rev()
            .filter(|l| l.width as f32 <= width)
            .find_map(|level| (level.load)())
            .unwrap_or_else(|| Arc::clone(self))
    }
}

struct Grid {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Grid {
    fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        (!data.is_empty() && width.checked_mul(height)? == data.len()).then_some(Self { width, height, data })
    }

    fn row(&self, latitude: f32) -> Row<'_> {
        let y = ((90. - latitude) / 180. * self.height as f32 - 0.5).clamp(0., (self.height - 1) as f32);
        let row = |index: usize| {
            let start = index.min(self.height - 1) * self.width;
            &self.data[start..start + self.width]
        };
        Row {
            top: row(y as usize),
            bottom: row(y as usize + 1),
            fraction: y.fract(),
        }
    }
}

struct Row<'a> {
    top: &'a [u8],
    bottom: &'a [u8],
    fraction: f32,
}

impl Row<'_> {
    // Interpolate across the date line, including the half cells on both sides.
    fn at(&self, east: f32) -> u8 {
        let n = self.top.len();
        let x = east * n as f32 + 0.5;
        let right = (x as usize).min(n);
        let left = if right == 0 { n - 1 } else { right - 1 };
        let right = if right == n { 0 } else { right };
        let between = |a: f32, b: f32, f: f32| a + f * (b - a);
        let sample = |r: &[u8]| between(r[left] as f32, r[right] as f32, x.fract());
        (between(sample(self.top), sample(self.bottom), self.fraction) + 0.5) as u8
    }
}

#[derive(PartialEq)]
struct Key {
    scope: MapScope,
    projection: ProjectionKind,
    size: Size,
    width: u32,
    height: u32,
}

/// Resolved colors only. Changes to the map's theme or either endpoint
/// invalidate the painted image without resampling the atlas.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Inks {
    pub land: Color,
    pub surface: Color,
    pub deep: Option<Color>,
    pub high: Option<Color>,
}

/// Layout computes the inverse map once per fitted viewport. Theme changes
/// only recolor those samples. Pointer movement reuses the same image handle.
pub(crate) struct Raster {
    key: Key,
    source: Arc<Relief>,
    samples: Vec<u16>,
    painted: RefCell<Option<(Inks, Handle)>>,
}

impl Raster {
    pub fn layout(
        cache: &mut Option<Self>,
        source: &Arc<Relief>,
        scope: MapScope,
        projection: ProjectionKind,
        fitted: &Projection,
        size: Size,
        density: f32,
    ) {
        if !size.width.is_finite()
            || !size.height.is_finite()
            || !density.is_finite()
            || size.width <= 0.
            || size.height <= 0.
            || scope == MapScope::UnitedStates
        {
            *cache = None;
            return;
        }
        let density = density.clamp(1., 3.).min(2048. / size.width.max(size.height));
        let width = (size.width * density).ceil().clamp(1., 2048.) as u32;
        let height = (size.height * density).ceil().clamp(1., 2048.) as u32;
        let key = Key {
            scope,
            projection,
            size,
            width,
            height,
        };
        if cache
            .as_ref()
            .is_some_and(|image| image.key == key && Arc::ptr_eq(&image.source, source))
        {
            return;
        }

        let world = fitted
            .parallel(size.height / 2.)
            .map_or(0., |p| 360. * p.pixels_per_degree * density);
        let level = source.select(world);
        let mut samples = vec![0; width as usize * height as usize];
        for (y, row) in samples.chunks_mut(width as usize).enumerate() {
            let Some(line) = fitted.parallel((y as f32 + 0.5) * size.height / height as f32) else {
                continue;
            };
            let shade = level.shade.row(line.latitude);
            let elevation = level.elevation.as_ref().map(|g| g.row(line.latitude));
            for (x, cell) in row.iter_mut().enumerate() {
                let Some(lon) = line.longitude((x as f32 + 0.5) * size.width / width as f32) else {
                    continue;
                };
                let east = ((lon + 180.) / 360.).rem_euclid(1.);
                let height = elevation.as_ref().map_or(128, |e| e.at(east));
                // Reserve zero for transparent pixels outside the globe.
                *cell = u16::from_be_bytes([height, shade.at(east)]).max(1);
            }
        }
        *cache = Some(Self {
            key,
            source: Arc::clone(source),
            samples,
            painted: RefCell::new(None),
        });
    }

    pub fn image(&self, inks: Inks) -> Handle {
        let mut painted = self.painted.borrow_mut();
        if let Some((previous, handle)) = &*painted
            && *previous == inks
        {
            return handle.clone();
        }
        let palette = ramp(inks);
        let mut rgba = Vec::with_capacity(self.samples.len() * 4);
        for &sample in &self.samples {
            rgba.extend_from_slice(&palette[sample as usize]);
        }
        let image = Handle::from_rgba(self.key.width, self.key.height, rgba);
        *painted = Some((inks, image.clone()));
        image
    }
}

// Keep the relief low-contrast under data. The painted surface defines
// the sea and the caller's land ink defines the continental lowlands.
fn ramp(ink: Inks) -> Vec<[u8; 4]> {
    let Inks {
        land,
        surface,
        deep,
        high,
    } = ink;
    let mut colors = Vec::with_capacity(65536);
    let dark = crate::palette::to_oklch(surface).l < 0.6;
    let rgb = |ink: Color| {
        let [r, g, b, _] = ink.into_rgba8();
        [r, g, b].map(f32::from)
    };
    let deep = deep
        .map(rgb)
        .unwrap_or(if dark { [15., 38., 59.] } else { [142., 186., 211.] });
    let high = high
        .map(rgb)
        .unwrap_or(if dark { [142., 134., 111.] } else { [241., 226., 200.] });
    for elevation in -128i32..128 {
        let (base, target, strength) = if elevation < 0 {
            (
                surface.into_rgba8(),
                deep,
                0.2 + (-elevation as f32 / 128.).sqrt() * 0.72,
            )
        } else {
            (land.into_rgba8(), high, (elevation as f32 / 128.).sqrt() * 0.86)
        };
        let tint: [f32; 3] = std::array::from_fn(|i| base[i] as f32 * (1. - strength) + target[i] * strength);
        for shade in 0..256 {
            let light = (shade as f32 - 128.) * 0.68;
            let [r, g, b] = tint.map(|c| (c + light + 0.5) as u8);
            colors.push([r, g, b, 255]);
        }
    }
    colors[0] = [0; 4];
    colors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::GeoBounds;

    #[test]
    fn relief_ink_edits_recolor_only_their_side_of_sea_level() {
        let source = Relief::new(2, 1, vec![128; 2])
            .and_then(|grid| grid.elevation(2, 1, vec![0, 255]))
            .expect("seabed and mountain");
        let size = Size::new(2., 1.);
        let scope = MapScope::Custom(GeoBounds::new(-180., -90., 180., 90.));
        let projection = Projection::equirectangular().fit_scope(size.width, size.height, scope);
        let mut raster = None;
        Raster::layout(
            &mut raster,
            &Arc::new(source),
            scope,
            ProjectionKind::Equirectangular,
            &projection,
            size,
            1.,
        );
        let raster = raster.expect("projected atlas");
        let defaults = Inks {
            land: Color::BLACK,
            surface: Color::BLACK,
            deep: None,
            high: None,
        };
        let bytes = |inks| match raster.image(inks) {
            Handle::Rgba { pixels, .. } => pixels,
            _ => panic!("expected RGBA"),
        };
        let first = bytes(defaults);
        let deep = Inks {
            deep: Some(Color::from_rgb8(6, 79, 113)),
            ..defaults
        };
        let water = bytes(deep);
        assert_ne!(&first[..4], &water[..4]);
        assert_eq!(&first[4..], &water[4..]);
        let both = bytes(Inks {
            high: Some(Color::from_rgb8(152, 204, 177)),
            ..deep
        });
        assert_eq!(&water[..4], &both[..4]);
        assert_ne!(&water[4..], &both[4..]);
        assert_eq!(bytes(defaults), first);
    }
}

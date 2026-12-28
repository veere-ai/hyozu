use crate::core::Rectangle;

use super::{Affine, Path, Quad, Run, Unrecorded, frame};

/// One drawing step of a [`Recording`](super::Recording), in paint order.
#[derive(Debug, Clone)]
pub enum Primitive {
    /// Starts or ends a clip region.
    Clip(Clip),
    /// A widget quad.
    Quad(Quad),
    /// A filled or stroked outline.
    Path(Path),
    /// A decoded, axis-aligned raster. Its surroundings remain vector.
    #[cfg(feature = "raster")]
    Image(Image),
    /// Positioned glyphs.
    Text(Run),
    /// A region drawn by means a recording can't hold.
    Unrecorded(Unrecorded),
}

/// A clip region's bounds. Every push is matched by a pop, and clips never
/// nest: the bounds of a push are already intersected with the layer they
/// draw in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clip {
    /// Clips what follows to the rectangle.
    Push(Rectangle),
    /// Ends the last pushed clip.
    Pop,
}

impl Primitive {
    /// Moves a primitive a frame recorded by the renderer transformation
    /// it is drawn under.
    pub(super) fn transformed(self, affine: &Affine) -> Self {
        match self {
            Primitive::Path(path) => Primitive::Path(path.transformed(affine)),
            #[cfg(feature = "raster")]
            Primitive::Image(image) => Primitive::Image(Image {
                bounds: frame::transformed(affine, image.bounds),
                ..image
            }),
            Primitive::Text(run) => Primitive::Text(run.transformed(affine)),
            Primitive::Unrecorded(unrecorded) => Primitive::Unrecorded(Unrecorded::new(
                unrecorded.reason(),
                frame::transformed(affine, unrecorded.bounds()),
            )),
            primitive @ (Primitive::Clip(_) | Primitive::Quad(_)) => primitive,
        }
    }
}

/// An embedded RGBA raster at its logical bounds.
#[cfg(feature = "raster")]
#[derive(Debug, Clone)]
pub struct Image {
    bounds: Rectangle,
    width: u32,
    height: u32,
    pixels: crate::core::Bytes,
}

#[cfg(feature = "raster")]
impl Image {
    pub(super) fn capture(image: crate::core::Image, bounds: Rectangle, transform: &Affine) -> Option<Self> {
        let crate::core::image::Handle::Rgba {
            width, height, pixels, ..
        } = image.handle
        else {
            return None;
        };
        let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        (len > 0
            && pixels.len() == len
            && image.rotation.0 == 0.
            && image.opacity == 1.
            && image.border_radius == Default::default()
            && transform.m12 == 0.
            && transform.m21 == 0.
            && transform.m11 > 0.
            && transform.m22 > 0.)
            .then_some(Self {
                bounds,
                width,
                height,
                pixels,
            })
    }

    /// Destination in the same logical coordinates as other primitives.
    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }

    /// Source pixel width.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Source pixel height.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed, top-to-bottom sRGB RGBA with unassociated alpha.
    pub fn rgba(&self) -> &[u8] {
        &self.pixels
    }
}

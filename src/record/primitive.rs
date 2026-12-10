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
            Primitive::Text(run) => Primitive::Text(run.transformed(affine)),
            Primitive::Unrecorded(unrecorded) => Primitive::Unrecorded(Unrecorded::new(
                unrecorded.reason(),
                frame::transformed(affine, unrecorded.bounds()),
            )),
            primitive @ (Primitive::Clip(_) | Primitive::Quad(_)) => primitive,
        }
    }
}

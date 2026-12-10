use crate::core::Rectangle;

/// Something the screen draws that a recording can't hold as vectors.
///
/// It marks the region a writer must draw some other way, such as a
/// picture of that region, and report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unrecorded {
    reason: Reason,
    bounds: Rectangle,
}

/// Why an [`Unrecorded`] region holds no vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// A raster image.
    Image,
    /// An SVG image.
    Svg,
    /// A blurred or offset quad shadow.
    Shadow,
    /// An editable text editor.
    Editor,
    /// A group drawn at partial opacity or with a blend mode.
    Composite,
    /// A group turned by a rotation.
    Rotation,
    /// A clip with rounded corners; the recording clips to its rectangle.
    RoundedClip,
    /// A glyph whose face the font database doesn't hold.
    Face,
}

impl Unrecorded {
    pub(super) fn new(reason: Reason, bounds: Rectangle) -> Self {
        Self { reason, bounds }
    }

    /// Why the region holds no vectors.
    pub fn reason(&self) -> Reason {
        self.reason
    }

    /// The region, in the recording's coordinates.
    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }
}

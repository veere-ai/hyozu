//! Record what a chart draws as vector primitives.
//!
//! The chart widget, like the rest of an iced composition, is generic over
//! its renderer. Build the same element for a [`Recorder`] instead of
//! iced's renderer and [`Recording::new`] lays it out and draws it once.
//! The recording keeps the screen's paths and their fill and stroke, its
//! gradients, its text as positioned glyph runs with their face and size,
//! and its clips, all in the order the screen paints them.
//!
//! Whatever the screen draws that a recording can't hold as vectors, such
//! as an encoded file or a blurred shadow, becomes an [`Unrecorded`] region
//! rather than disappearing.
mod face;
mod frame;
mod path;
mod plot;
mod primitive;
mod quad;
mod recorder;
mod recording;
mod text;
mod unrecorded;

#[cfg(test)]
mod tests;

pub use face::Face;
pub use path::{Fill, Paint, Path, Segment, Stroke};
pub use plot::{CategoryAxis, Hit, NumericAxis, Strip};
#[cfg(feature = "raster")]
pub use primitive::Image;
pub use primitive::{Clip, Primitive};
pub use quad::Quad;
pub use recorder::Recorder;
pub use recording::Recording;
pub use text::{Glyph, Run};
pub use unrecorded::{Reason, Unrecorded};

use crate::widget::renderer::geometry::path::lyon_path;

/// The affine transform the screen's canvas frames draw through.
type Affine = lyon_path::math::Transform;

/// How much `affine` scales lengths, as the square root of its area
/// factor.
fn scale(affine: &Affine) -> f32 {
    (affine.m11 * affine.m22 - affine.m12 * affine.m21).abs().sqrt()
}

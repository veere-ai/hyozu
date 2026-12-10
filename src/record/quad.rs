use crate::core::{Background, Border, Rectangle, renderer};

use super::Affine;

/// A rectangle with rounded corners and an inner border, as a widget fills
/// it: chart backgrounds, tooltip boxes, swatches.
#[derive(Debug, Clone, PartialEq)]
pub struct Quad {
    bounds: Rectangle,
    border: Border,
    background: Background,
}

impl Quad {
    /// Records `quad` through a renderer transformation, which only scales
    /// and translates.
    pub(super) fn new(quad: renderer::Quad, background: Background, affine: &Affine) -> Self {
        let scale = super::scale(affine);
        let origin = affine.transform_point(crate::widget::renderer::geometry::path::lyon_path::math::point(
            quad.bounds.x,
            quad.bounds.y,
        ));
        Self {
            bounds: Rectangle {
                x: origin.x,
                y: origin.y,
                width: quad.bounds.width * scale,
                height: quad.bounds.height * scale,
            },
            border: Border {
                color: quad.border.color,
                width: quad.border.width * scale,
                radius: quad.border.radius * scale,
            },
            background,
        }
    }

    /// The outer bounds; the border is drawn inside them.
    pub fn bounds(&self) -> Rectangle {
        self.bounds
    }

    /// The border's width, color and corner radii.
    pub fn border(&self) -> Border {
        self.border
    }

    /// The fill inside the corners.
    pub fn background(&self) -> &Background {
        &self.background
    }
}

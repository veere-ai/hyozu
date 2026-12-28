use super::Segment;
use crate::core::Point;
use crate::widget::canvas::{Path, path};

/// A pixel-space symbol, including room for the stroke at the frame edges.
#[derive(Debug, Clone)]
pub(crate) struct Icon {
    pub(crate) path: Path,
    pub(crate) stroke: Option<f32>,
    pub(crate) extent: f32,
}

impl Icon {
    pub(super) fn new(segments: Vec<Segment>, stroke: Option<f32>, size: f32) -> Option<Self> {
        const FRAME: f32 = 24.0;
        if segments.len() > 128
            || !matches!(segments.first(), Some(Segment::Move(_)))
            || !(4.0..=64.0).contains(&size)
            || stroke.is_some_and(|width| !(0.1..=6.0).contains(&width))
        {
            return None;
        }

        let scale = size / FRAME;
        let stroke = stroke.map(|width| width * scale);
        let inset = stroke.unwrap_or_default() / 2.0;
        let pixel = |p: Point| {
            let frame = 0.0..=FRAME;
            (frame.contains(&p.x) && frame.contains(&p.y))
                .then_some(Point::new(p.x * scale + inset, p.y * scale + inset))
        };
        let mut builder = path::Builder::new();
        let mut drawn = false;
        for segment in segments {
            match segment {
                Segment::Move(p) => builder.move_to(pixel(p)?),
                Segment::Line(p) => builder.line_to(pixel(p)?),
                Segment::Quadratic { control, to } => builder.quadratic_curve_to(pixel(control)?, pixel(to)?),
                Segment::Cubic { first, second, to } => {
                    builder.bezier_curve_to(pixel(first)?, pixel(second)?, pixel(to)?)
                }
                Segment::Close => builder.close(),
            }
            drawn |= !matches!(segment, Segment::Move(_) | Segment::Close);
        }
        drawn.then(|| Self {
            path: builder.build(),
            stroke,
            extent: size + 2.0 * inset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_icon_leaves_the_note_unchanged() {
        for x in [-1., 25., f32::NAN] {
            let curve = Segment::Quadratic {
                control: Point::new(x, 10.),
                to: Point::new(12., 24.),
            };
            let note =
                crate::annotation(0, 0)
                    .title("Peak")
                    .icon(vec![Segment::Move(Point::ORIGIN), curve], Some(2.), 15.);
            assert!(note.note.icon.is_none());
            assert_eq!(note.title_text(), Some("Peak"));
        }
    }
}

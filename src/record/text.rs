use std::ops::Range;
use std::sync::PoisonError;

use crate::core::{Color, Point, Radians, Rectangle, Size};
use crate::widget::graphics;
use crate::widget::graphics::text::cosmic_text;
use crate::widget::renderer::geometry::path::lyon_path;

use super::{Affine, Face, Primitive, Reason, Unrecorded};

/// Glyphs shaped with one face at one size and color, positioned where the
/// screen draws them.
#[derive(Debug, Clone)]
pub struct Run {
    face: Face,
    size: f32,
    color: Color,
    rotation: Radians,
    text: String,
    glyphs: Vec<Glyph>,
}

/// One shaped glyph of a [`Run`].
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    id: u16,
    origin: Point,
    cluster: Range<usize>,
}

impl Run {
    /// The face the glyph ids index into.
    pub fn face(&self) -> &Face {
        &self.face
    }

    /// The font size, in the recording's units.
    pub fn size(&self) -> f32 {
        self.size
    }

    /// The fill color.
    pub fn color(&self) -> Color {
        self.color
    }

    /// How far the glyphs' baseline turns clockwise from the x axis.
    pub fn rotation(&self) -> Radians {
        self.rotation
    }

    /// The source text the glyphs were shaped from.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The glyphs, in shaping order.
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }

    /// The part of [`Run::text`] that `glyph` renders.
    pub fn cluster(&self, glyph: &Glyph) -> &str {
        self.text.get(glyph.cluster.clone()).unwrap_or_default()
    }

    /// Moves the run by a renderer transformation applied after the frame
    /// that drew it.
    pub(super) fn transformed(self, affine: &Affine) -> Self {
        Self {
            size: self.size * super::scale(affine),
            rotation: Radians(self.rotation.0 + rotation(affine).0),
            glyphs: self
                .glyphs
                .into_iter()
                .map(|glyph| Glyph {
                    origin: map(affine, glyph.origin),
                    ..glyph
                })
                .collect(),
            ..self
        }
    }
}

impl Glyph {
    /// The glyph's id in its run's [`Face`].
    pub fn id(&self) -> u16 {
        self.id
    }

    /// Where the glyph's baseline starts.
    pub fn origin(&self) -> Point {
        self.origin
    }
}

/// Records the glyphs of a laid out `buffer` drawn in `color`, where
/// `placement` maps the buffer's own coordinates to the recording's.
///
/// Glyph origins follow the screen's text pipeline: a glyph's offset in
/// its line plus the line's baseline. A glyph whose face the font
/// database no longer holds is reported, never dropped.
pub(super) fn shape(buffer: &cosmic_text::Buffer, placement: &Affine, color: Color) -> Vec<Primitive> {
    let scale = super::scale(placement);
    let rotation = rotation(placement);
    let mut font_system = graphics::text::font_system()
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let database = font_system.raw().db();
    let mut faces: Vec<((cosmic_text::fontdb::ID, u16), Option<Face>)> = Vec::new();
    let mut primitives = Vec::new();

    for line in buffer.layout_runs() {
        let mut pending: Option<Pending> = None;
        for glyph in line.glyphs {
            let local = Point::new(
                glyph.x + glyph.font_size * glyph.x_offset,
                line.line_y + glyph.y - glyph.font_size * glyph.y_offset,
            );
            let at = map(placement, local);
            let size = glyph.font_size * scale;
            let color = glyph.color_opt.map_or(color, |c| {
                Color::from_rgba8(c.r(), c.g(), c.b(), f32::from(c.a()) / 255.0)
            });
            let key = (glyph.font_id, glyph.font_weight.0);
            let face = match faces.iter().find(|(k, _)| *k == key) {
                Some((_, face)) => face.clone(),
                None => {
                    let face = Face::resolve(database, glyph.font_id, glyph.font_weight);
                    faces.push((key, face.clone()));
                    face
                }
            };
            let Some(face) = face else {
                primitives.extend(
                    pending
                        .take()
                        .map(|run| Primitive::Text(run.finish(line.text, rotation))),
                );
                let bounds = Rectangle::new(
                    Point::new(at.x, at.y - glyph.ascender * scale),
                    Size::new(glyph.w * scale, (glyph.ascender + glyph.descender) * scale),
                );
                primitives.push(Primitive::Unrecorded(Unrecorded::new(Reason::Face, bounds)));
                continue;
            };
            let recorded = Glyph {
                id: glyph.glyph_id,
                origin: at,
                cluster: glyph.start..glyph.end,
            };
            match &mut pending {
                Some(run) if run.face == face && run.size == size && run.color == color => {
                    run.glyphs.push(recorded);
                }
                _ => {
                    primitives.extend(
                        pending
                            .take()
                            .map(|run| Primitive::Text(run.finish(line.text, rotation))),
                    );
                    pending = Some(Pending {
                        face,
                        size,
                        color,
                        glyphs: vec![recorded],
                    });
                }
            }
        }
        primitives.extend(
            pending
                .take()
                .map(|run| Primitive::Text(run.finish(line.text, rotation))),
        );
    }
    primitives
}

/// Glyphs gathered for a [`Run`] while their face, size and color hold.
struct Pending {
    face: Face,
    size: f32,
    color: Color,
    glyphs: Vec<Glyph>,
}

impl Pending {
    /// Closes the run over the slice of `line` its clusters cover.
    fn finish(self, line: &str, rotation: Radians) -> Run {
        let start = self.glyphs.iter().map(|glyph| glyph.cluster.start).min().unwrap_or(0);
        let end = self.glyphs.iter().map(|glyph| glyph.cluster.end).max().unwrap_or(start);
        let glyphs = self
            .glyphs
            .into_iter()
            .map(|glyph| Glyph {
                cluster: glyph.cluster.start - start..glyph.cluster.end - start,
                ..glyph
            })
            .collect();
        Run {
            face: self.face,
            size: self.size,
            color: self.color,
            rotation,
            text: line.get(start..end).unwrap_or_default().to_owned(),
            glyphs,
        }
    }
}

fn map(affine: &Affine, point: Point) -> Point {
    let point = affine.transform_point(lyon_path::math::point(point.x, point.y));
    Point::new(point.x, point.y)
}

fn rotation(affine: &Affine) -> Radians {
    Radians(affine.m12.atan2(affine.m11))
}

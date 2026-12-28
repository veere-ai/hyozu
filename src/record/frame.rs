use crate::core::text::Paragraph as _;
use crate::core::{Image, Point, Radians, Rectangle, Size, Svg, Vector, alignment, text};
use crate::widget::graphics;
use crate::widget::renderer::geometry::path::lyon_path;
use crate::widget::renderer::geometry::{self, LineDash};

use super::{Affine, Fill, Paint, Path, Primitive, Reason, Stroke, Unrecorded};

/// A recorded primitive and the clip it draws under, in the coordinates of
/// whoever drew it.
#[derive(Debug, Clone)]
pub struct Item {
    pub clip: Rectangle,
    pub primitive: Primitive,
}

/// What a recording [`Frame`] drew, split into the passes the screen draws
/// a frame's geometry in: meshes, then images, then text.
#[derive(Debug, Clone, Default)]
pub struct Geometry {
    pub meshes: Vec<Item>,
    pub images: Vec<Item>,
    pub text: Vec<Item>,
}

impl graphics::cache::Cached for Geometry {
    type Cache = Geometry;

    fn load(cache: &Self::Cache) -> Self {
        cache.clone()
    }

    fn cache(self, _group: graphics::cache::Group, _previous: Option<Self::Cache>) -> Self::Cache {
        self
    }
}

/// A canvas frame that records each path and text run instead of
/// tessellating it.
///
/// It keeps the order the screen's frame produces: geometry pasted from
/// clipped drafts comes before the frame's own fills and strokes, and text
/// a plain translation or scale moves draws in the text pass above both.
pub struct Frame {
    clip: Rectangle,
    current: Affine,
    saved: Vec<Affine>,
    pasted: Vec<Item>,
    own: Vec<Item>,
    images: Vec<Item>,
    text: Vec<Item>,
}

impl Frame {
    pub(super) fn new(clip: Rectangle) -> Self {
        Self {
            clip,
            current: Affine::identity(),
            saved: Vec::new(),
            pasted: Vec::new(),
            own: Vec::new(),
            images: Vec::new(),
            text: Vec::new(),
        }
    }

    fn item(&self, primitive: Primitive) -> Item {
        Item {
            clip: self.clip,
            primitive,
        }
    }

    /// The current transform's turn, when it only turns, scales evenly and
    /// translates; `None` for a shear, a reflection or an uneven scale.
    fn turn(&self) -> Option<Radians> {
        let t = &self.current;
        let even = (t.m11 - t.m22).abs() < 1e-4 && (t.m12 + t.m21).abs() < 1e-4;
        (even && super::scale(t) > 0.0).then(|| Radians(t.m12.atan2(t.m11)))
    }

    /// The transform's corners of an axis-aligned rectangle, the way the
    /// screen fills one: its origin and size move, and it stays upright.
    fn rectangle(&self, top_left: Point, size: Size) -> geometry::Path {
        let origin = self
            .current
            .transform_point(lyon_path::math::point(top_left.x, top_left.y));
        let extent = self
            .current
            .transform_vector(lyon_path::math::vector(size.width, size.height));
        geometry::Path::rectangle(Point::new(origin.x, origin.y), Size::new(extent.x, extent.y))
    }
}

impl geometry::frame::Backend for Frame {
    type Geometry = Geometry;

    fn width(&self) -> f32 {
        self.clip.width
    }

    fn height(&self) -> f32 {
        self.clip.height
    }

    fn size(&self) -> Size {
        self.clip.size()
    }

    fn center(&self) -> Point {
        Point::new(self.clip.width / 2.0, self.clip.height / 2.0)
    }

    fn push_transform(&mut self) {
        self.saved.push(self.current);
    }

    fn pop_transform(&mut self) {
        if let Some(saved) = self.saved.pop() {
            self.current = saved;
        }
    }

    fn translate(&mut self, translation: Vector) {
        self.current = self
            .current
            .pre_translate(lyon_path::math::vector(translation.x, translation.y));
    }

    fn rotate(&mut self, angle: impl Into<Radians>) {
        self.current = self.current.pre_rotate(lyon_path::math::Angle::radians(angle.into().0));
    }

    fn scale(&mut self, scale: f32) {
        self.scale_nonuniform(Vector::new(scale, scale));
    }

    fn scale_nonuniform(&mut self, scale: impl Into<Vector>) {
        let scale = scale.into();
        self.current = self.current.pre_scale(scale.x, scale.y);
    }

    fn draft(&mut self, clip_bounds: Rectangle) -> Self {
        Self::new(clip_bounds)
    }

    fn paste(&mut self, frame: Self) {
        self.pasted.extend(frame.pasted);
        self.pasted.extend(frame.own);
        self.images.extend(frame.images);
        self.text.extend(frame.text);
    }

    fn stroke<'a>(&mut self, path: &geometry::Path, stroke: impl Into<geometry::Stroke<'a>>) {
        let stroke = Stroke::new(stroke.into(), &self.current);
        let path = Path::new(path, &self.current, Paint::Stroke(stroke));
        self.own.push(self.item(Primitive::Path(path)));
    }

    fn stroke_rectangle<'a>(&mut self, top_left: Point, size: Size, stroke: impl Into<geometry::Stroke<'a>>) {
        // The screen strokes a rectangle solid, without its dash pattern.
        let stroke = geometry::Stroke {
            line_dash: LineDash::default(),
            ..stroke.into()
        };
        let identity = Affine::identity();
        let path = Path::new(
            &self.rectangle(top_left, size),
            &identity,
            Paint::Stroke(Stroke::new(stroke, &identity)),
        );
        self.own.push(self.item(Primitive::Path(path)));
    }

    fn stroke_text<'a>(&mut self, text: impl Into<geometry::Text>, stroke: impl Into<geometry::Stroke<'a>>) {
        let text = text.into();
        let stroke = stroke.into();
        text.draw_with(|glyph, _color| self.stroke(&glyph, stroke.clone()));
    }

    fn fill(&mut self, path: &geometry::Path, fill: impl Into<geometry::Fill>) {
        let path = Path::new(path, &self.current, Paint::Fill(Fill::new(fill.into())));
        self.own.push(self.item(Primitive::Path(path)));
    }

    fn fill_rectangle(&mut self, top_left: Point, size: Size, fill: impl Into<geometry::Fill>) {
        let path = Path::new(
            &self.rectangle(top_left, size),
            &Affine::identity(),
            Paint::Fill(Fill::new(fill.into())),
        );
        self.own.push(self.item(Primitive::Path(path)));
    }

    fn fill_text(&mut self, text: impl Into<geometry::Text>) {
        let text = text.into();
        let Some(rotation) = self.turn() else {
            // The screen fills glyph outlines under a shear or a stretch.
            text.draw_with(|path, color| self.fill(&path, color));
            return;
        };
        let paragraph = graphics::text::Paragraph::with_text(text::Text {
            content: &text.content,
            bounds: Size::new(text.max_width, f32::INFINITY),
            size: text.size,
            line_height: text.line_height,
            font: text.font,
            align_x: text.align_x,
            align_y: text.align_y,
            shaping: text.shaping,
            wrapping: text.wrapping,
            ellipsis: text.ellipsis,
            letter_spacing: text.letter_spacing,
            font_features: text.font_features.clone(),
            font_variations: text.font_variations.clone(),
            weight: None,
            hint_factor: None,
        });
        let x = match text.align_x {
            text::Alignment::Default | text::Alignment::Left | text::Alignment::Justified => text.position.x,
            text::Alignment::Center => text.position.x - paragraph.min_width() / 2.0,
            text::Alignment::Right => text.position.x - paragraph.min_width(),
        };
        let y = match text.align_y {
            alignment::Vertical::Top => text.position.y,
            alignment::Vertical::Center => text.position.y - paragraph.min_height() / 2.0,
            alignment::Vertical::Bottom => text.position.y - paragraph.min_height(),
        };
        let placement = Affine::translation(x, y).then(&self.current);
        let runs = super::text::shape(paragraph.buffer(), &placement, text.color);
        // Upright text joins the text pass; turned text is filled in place
        // among the frame's meshes, as glyph outlines are on screen.
        let upright = rotation.0.abs() < 1e-6;
        for primitive in runs {
            let item = self.item(primitive);
            if upright {
                self.text.push(item);
            } else {
                self.own.push(item);
            }
        }
    }

    fn draw_image(&mut self, bounds: Rectangle, _image: impl Into<Image>) {
        let bounds = transformed(&self.current, bounds);
        #[cfg(feature = "raster")]
        if let Some(image) = super::Image::capture(_image.into(), bounds, &self.current) {
            self.images.push(self.item(Primitive::Image(image)));
            return;
        }
        self.images
            .push(self.item(Primitive::Unrecorded(Unrecorded::new(Reason::Image, bounds))));
    }

    fn draw_svg(&mut self, bounds: Rectangle, _svg: impl Into<Svg>) {
        let bounds = transformed(&self.current, bounds);
        let item = self.item(Primitive::Unrecorded(Unrecorded::new(Reason::Svg, bounds)));
        self.images.push(item);
    }

    fn into_geometry(self) -> Geometry {
        let mut meshes = self.pasted;
        meshes.extend(self.own);
        Geometry {
            meshes,
            images: self.images,
            text: self.text,
        }
    }
}

/// The axis-aligned bounds of a rectangle moved by `affine`.
pub fn transformed(affine: &Affine, bounds: Rectangle) -> Rectangle {
    let corners = [
        (bounds.x, bounds.y),
        (bounds.x + bounds.width, bounds.y),
        (bounds.x, bounds.y + bounds.height),
        (bounds.x + bounds.width, bounds.y + bounds.height),
    ]
    .map(|(x, y)| affine.transform_point(lyon_path::math::point(x, y)));
    let (min_x, max_x) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
        (lo.min(p.x), hi.max(p.x))
    });
    let (min_y, max_y) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
        (lo.min(p.y), hi.max(p.y))
    });
    Rectangle::new(Point::new(min_x, min_y), Size::new(max_x - min_x, max_y - min_y))
}

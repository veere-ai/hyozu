use std::any::Any;

use crate::axis::Kind;
use crate::core::text::Paragraph as _;
use crate::core::{
    Background, Color, Font, Point, Rectangle, Transformation, Vector, alignment, image, renderer, text,
};
use crate::widget::graphics;
use crate::widget::renderer::geometry;
use crate::widget::renderer::geometry::path::lyon_path;

use super::frame::{Frame, Geometry, Item};
use super::plot::{CategoryAxis, NumericAxis, Plots};
use super::{Affine, Clip, Primitive, Quad, Reason, Unrecorded};

/// A renderer that records what a widget draws as vector primitives.
///
/// It lays out and shapes text with the same paragraphs as iced's wgpu
/// renderer and keeps the screen's paint order: layers draw in the order
/// they open, and within a layer quads draw first, then meshes, then
/// images, then text. Build a [`Recording`](super::Recording) to drive it.
pub struct Recorder {
    settings: renderer::Settings,
    scale: Option<renderer::Scale>,
    layers: Vec<Layer>,
    current: usize,
    previous: Vec<usize>,
    transformations: Vec<Transformation>,
    descendants: Vec<Rectangle>,
    labels: Vec<Rectangle>,
    plots: Plots,
}

/// One clip region of a [`Recorder`], with its primitives in the passes
/// the screen draws them in.
#[derive(Default)]
struct Layer {
    bounds: Rectangle,
    quads: Vec<Item>,
    meshes: Vec<Item>,
    images: Vec<Item>,
    text: Vec<Item>,
}

impl Layer {
    fn new(bounds: Rectangle) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }

    /// Places `item`, drawn under a renderer transformation, in this
    /// layer. Nothing outside the layer reaches the screen.
    fn clipped(&self, item: Item, affine: &Affine, transformation: Transformation) -> Option<Item> {
        let clip = self.bounds.intersection(&(item.clip * transformation))?;
        Some(Item {
            clip,
            primitive: item.primitive.transformed(affine),
        })
    }
}

impl Recorder {
    /// A recorder whose root layer clips to `bounds`.
    ///
    /// Metrics hinting stays off so text is shaped at its logical size,
    /// the way a vector page places it.
    pub(super) fn new(bounds: Rectangle) -> Self {
        Self {
            settings: renderer::Settings {
                metrics_hinting: false,
                ..renderer::Settings::default()
            },
            scale: None,
            layers: vec![Layer::new(bounds)],
            current: 0,
            previous: Vec::new(),
            transformations: Vec::new(),
            descendants: Vec::new(),
            labels: Vec::new(),
            plots: Plots::default(),
        }
    }

    /// Only the vector recorder needs to keep the label layer's final
    /// placements. A paragraph can produce several runs in the text pass.
    pub(crate) fn labels<R: text::Renderer>(renderer: &mut R, labels: &[(&R::Paragraph, Point, Color)]) {
        let Some(recorder) = (renderer as &mut dyn Any).downcast_mut::<Self>() else {
            return;
        };
        let clip = recorder.layer().bounds;
        let transform = recorder.transformation();
        for &(paragraph, anchor, color) in labels {
            if color.a > 0.
                && let Some(bounds) = (Rectangle::new(anchor, paragraph.min_bounds()) * transform).intersection(&clip)
            {
                recorder.labels.push(bounds);
            }
        }
    }

    /// Rows can be present even when the axis has no visible ticks.
    pub(crate) fn data_rows_overflow<R: text::Renderer>(renderer: &mut R) {
        if let Some(recorder) = (renderer as &mut dyn Any).downcast_mut::<Self>() {
            recorder.plots.data_rows_overflow = true;
        }
    }

    pub(crate) fn bar_readings_overflow<R: text::Renderer>(renderer: &mut R) {
        if let Some(recorder) = (renderer as &mut dyn Any).downcast_mut::<Self>() {
            recorder.plots.bar_readings_overflow = true;
        }
    }

    /// Record the final layout once per guide, including rotated labels.
    pub(crate) fn axis<R: text::Renderer>(
        renderer: &mut R,
        axis: &crate::Axis,
        state: &crate::chart::guide::State<R::Paragraph>,
        count: usize,
        colors: impl FnOnce() -> (Color, Color),
    ) {
        let Some(recorder) = (renderer as &mut dyn Any).downcast_mut::<Self>() else {
            return;
        };
        let mut labels = state.label_info[..count]
            .iter()
            .filter(|(_, text)| !text.trim().is_empty())
            .peekable();
        if labels.peek().is_none() {
            return;
        }
        if axis.is_categorical() || axis.labels.values.is_some() {
            let (primary, secondary) = colors();
            let subtitle = state.subtitles.iter().take(count).flatten().next();
            recorder.plots.categories.push(CategoryAxis {
                orientation: axis.orientation(),
                labels: labels.map(|(_, text)| text.clone()).collect(),
                primary: (state.label_font.weight, primary),
                subtitle: subtitle.map(|line| (line.raw().font().weight, secondary)),
            });
        } else if matches!(axis.kind(), Kind::Scalar | Kind::ScalarAnchored) {
            recorder.plots.axes.push(NumericAxis {
                orientation: axis.orientation(),
                labels: labels.cloned().collect(),
            });
        }
    }

    /// Capture one panel before a broken axis splits its draw into several clips.
    pub(crate) fn plot<Message, R: text::Renderer + geometry::Renderer>(
        renderer: &mut R,
        area: &crate::chart::plot_area::PlotArea<'_, Message, R>,
        tree: &crate::core::widget::Tree,
        layout: crate::core::Layout,
        viewport: &Rectangle,
        hidden: &std::collections::HashSet<String>,
    ) {
        let Some(recorder) = (renderer as &mut dyn Any).downcast_mut::<Self>() else {
            return;
        };
        let transform = recorder.transformation();
        if let Some(clip) = recorder.layer().bounds.intersection(&(*viewport * transform)) {
            recorder.plots.capture(area, tree, layout, hidden, transform, clip);
        }
    }

    /// The primitives recorded so far, in paint order. Each layer's
    /// primitives sit inside clips the layer bounds.
    pub(super) fn finish(self) -> (Vec<Primitive>, Vec<Rectangle>, Plots) {
        let mut primitives = Vec::new();
        for layer in self.layers {
            let mut open = None;
            for item in layer
                .quads
                .into_iter()
                .chain(layer.meshes)
                .chain(layer.images)
                .chain(layer.text)
            {
                if open != Some(item.clip) {
                    if open.is_some() {
                        primitives.push(Primitive::Clip(Clip::Pop));
                    }
                    primitives.push(Primitive::Clip(Clip::Push(item.clip)));
                    open = Some(item.clip);
                }
                primitives.push(item.primitive);
            }
            if open.is_some() {
                primitives.push(Primitive::Clip(Clip::Pop));
            }
        }
        (primitives, self.labels, self.plots)
    }

    fn transformation(&self) -> Transformation {
        self.transformations.last().copied().unwrap_or(Transformation::IDENTITY)
    }

    /// The renderer transformation, which only scales and translates, as
    /// an affine transform.
    fn affine(&self) -> Affine {
        let transformation = self.transformation();
        let scale = transformation.scale_factor();
        let translation = transformation.translation();
        Affine::scale(scale, scale).then_translate(lyon_path::math::vector(translation.x, translation.y))
    }

    fn layer(&mut self) -> &mut Layer {
        &mut self.layers[self.current]
    }

    /// Opens a layer clipped to `bounds`, inside any content clip that
    /// is open.
    fn push_clip(&mut self, bounds: Rectangle) {
        let bounds = bounds * self.transformation();
        let bounds = self
            .descendants
            .last()
            .map_or(bounds, |parent| parent.intersection(&bounds).unwrap_or_default());
        self.previous.push(self.current);
        self.current = self.layers.len();
        self.layers.push(Layer::new(bounds));
    }

    fn pop_clip(&mut self) {
        if let Some(previous) = self.previous.pop() {
            self.current = previous;
        }
    }

    /// Continues the current layer's clip in a new layer above every layer
    /// opened so far.
    fn split(&mut self) {
        let bounds = self.layers[self.current].bounds;
        self.current = self.layers.len();
        self.layers.push(Layer::new(bounds));
    }

    /// Marks a region the recording can't hold at this point of the paint
    /// order.
    fn note(&mut self, reason: Reason, bounds: Rectangle) {
        let bounds = bounds * self.transformation();
        let layer = self.layer();
        let clip = layer.bounds;
        layer.quads.push(Item {
            clip,
            primitive: Primitive::Unrecorded(Unrecorded::new(reason, bounds)),
        });
    }

    /// Records shaped text in the current layer's text pass.
    fn text(&mut self, primitives: Vec<Primitive>, clip_bounds: Rectangle) {
        let transformation = self.transformation();
        let layer = self.layer();
        let Some(clip) = layer.bounds.intersection(&(clip_bounds * transformation)) else {
            return;
        };
        layer
            .text
            .extend(primitives.into_iter().map(|primitive| Item { clip, primitive }));
    }
}

impl renderer::Renderer for Recorder {
    fn start_composite(&mut self, bounds: Rectangle, opacity: f32, blend: renderer::BlendMode) {
        self.push_clip(bounds);
        let isolated = matches!(blend, renderer::BlendMode::Normal | renderer::BlendMode::PassThrough);
        if opacity < 1.0 || !isolated {
            self.note(Reason::Composite, bounds);
        }
    }

    fn start_rotation(&mut self, source: Rectangle, placement: renderer::Rotation) {
        self.start_composite(source, 1.0, renderer::BlendMode::Normal);
        self.note(Reason::Rotation, placement.bounds());
    }

    fn start_rotated_clip(&mut self, visible: Rectangle, frame: renderer::Rotation, radii: [f32; 4]) {
        self.start_content_clip(visible, frame.frame, radii);
        if frame.radians != 0.0 {
            self.note(Reason::Rotation, frame.bounds());
        }
    }

    fn end_opacity(&mut self) {
        self.pop_clip();
        self.split();
    }

    fn start_content_clip(&mut self, visible: Rectangle, frame: Rectangle, radii: [f32; 4]) {
        self.push_clip(visible);
        let bounds = self.layers[self.current].bounds;
        self.descendants.push(bounds);
        if radii.iter().any(|radius| *radius > 0.0) {
            self.note(Reason::RoundedClip, frame);
        }
    }

    fn end_content_clip(&mut self) {
        let _ = self.descendants.pop();
        self.pop_clip();
        self.split();
    }

    fn start_layer(&mut self, bounds: Rectangle) {
        self.push_clip(bounds);
    }

    fn end_layer(&mut self) {
        self.pop_clip();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.transformations.push(self.transformation() * transformation);
    }

    fn end_transformation(&mut self) {
        let _ = self.transformations.pop();
    }

    fn fill_quad(&mut self, quad: renderer::Quad, background: impl Into<Background>) {
        let shadow = quad.shadow;
        if shadow.color.a > 0.0 && (shadow.blur_radius > 0.0 || shadow.offset != Vector::ZERO) {
            let spread = shadow.blur_radius;
            let bounds = Rectangle {
                x: quad.bounds.x + shadow.offset.x - spread,
                y: quad.bounds.y + shadow.offset.y - spread,
                width: quad.bounds.width + 2.0 * spread,
                height: quad.bounds.height + 2.0 * spread,
            };
            self.note(Reason::Shadow, bounds);
        }
        let affine = self.affine();
        let layer = self.layer();
        let clip = layer.bounds;
        layer.quads.push(Item {
            clip,
            primitive: Primitive::Quad(Quad::new(quad, background.into(), &affine)),
        });
    }

    fn allocate_image(
        &self,
        _handle: &image::Handle,
        callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
    ) {
        callback(Err(image::Error::Unsupported));
    }

    fn hint(&mut self, scale: renderer::Scale) {
        self.scale = Some(scale);
    }

    fn scale(&self) -> Option<renderer::Scale> {
        self.scale
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        *self = Self {
            settings: self.settings,
            scale: self.scale,
            ..Self::new(new_bounds)
        };
    }

    fn settings(&self) -> renderer::Settings {
        self.settings
    }
}

impl text::Renderer for Recorder {
    type Paragraph = graphics::text::Paragraph;
    type Editor = graphics::text::Editor;

    const ICON_FONT: Font = Font::new("Iced-Icons");
    const CHECKMARK_ICON: char = '\u{f00c}';
    const ARROW_DOWN_ICON: char = '\u{e800}';
    const ICED_LOGO: char = '\u{e801}';
    const SCROLL_UP_ICON: char = '\u{e802}';
    const SCROLL_DOWN_ICON: char = '\u{e803}';
    const SCROLL_LEFT_ICON: char = '\u{e804}';
    const SCROLL_RIGHT_ICON: char = '\u{e805}';

    fn fill_paragraph(&mut self, paragraph: &Self::Paragraph, position: Point, color: Color, clip_bounds: Rectangle) {
        // A hinted paragraph is laid out in physical pixels; undo the
        // factor so its glyphs land at their logical size.
        let unhinted = paragraph.hint_factor().map_or(1.0, |factor| 1.0 / factor);
        let placement = Affine::scale(unhinted, unhinted)
            .then_translate(lyon_path::math::vector(position.x, position.y))
            .then(&self.affine());
        let primitives = super::text::shape(paragraph.buffer(), &placement, color);
        self.text(primitives, clip_bounds);
    }

    fn fill_editor(&mut self, _editor: &Self::Editor, _position: Point, _color: Color, clip_bounds: Rectangle) {
        self.note(Reason::Editor, clip_bounds);
    }

    fn fill_text(&mut self, text: text::Text, position: Point, color: Color, clip_bounds: Rectangle) {
        let paragraph = graphics::text::Paragraph::with_text(text.as_ref());
        let bounds = paragraph.min_bounds();
        let x = match text.align_x {
            text::Alignment::Default | text::Alignment::Left | text::Alignment::Justified => position.x,
            text::Alignment::Center => position.x - bounds.width / 2.0,
            text::Alignment::Right => position.x - bounds.width,
        };
        let y = match text.align_y {
            alignment::Vertical::Top => position.y,
            alignment::Vertical::Center => position.y - bounds.height / 2.0,
            alignment::Vertical::Bottom => position.y - bounds.height,
        };
        let placement = Affine::translation(x, y).then(&self.affine());
        let primitives = super::text::shape(paragraph.buffer(), &placement, color);
        self.text(primitives, clip_bounds);
    }
}

impl geometry::Renderer for Recorder {
    type Geometry = Geometry;
    type Frame = Frame;

    fn new_frame(&self, bounds: Rectangle) -> Frame {
        Frame::new(bounds)
    }

    fn draw_geometry(&mut self, geometry: Geometry) {
        let affine = self.affine();
        let transformation = self.transformation();
        let layer = &mut self.layers[self.current];
        let place = |items: Vec<Item>, layer: &Layer| -> Vec<Item> {
            items
                .into_iter()
                .filter_map(|item| layer.clipped(item, &affine, transformation))
                .collect()
        };
        let meshes = place(geometry.meshes, layer);
        let images = place(geometry.images, layer);
        let text = place(geometry.text, layer);
        layer.meshes.extend(meshes);
        layer.images.extend(images);
        layer.text.extend(text);
    }
}

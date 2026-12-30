//! Measured, aligned chart readings. Custom templates stay intact.
use super::Layer;
use crate::Tooltip;
use crate::chart::hover;
use crate::core::alignment::Vertical;
use crate::core::font::Weight;
use crate::core::renderer::Quad;
use crate::core::text::{self, Paragraph, Text};
use crate::core::{Border, Color, Font, Point, Rectangle, Shadow, Size, Transformation, Vector};
use crate::design::Design;

struct Run {
    text: Text,
    size: Size,
}

impl Run {
    fn new<P: Paragraph>(content: String, face: &Text<()>) -> Self {
        let text = face.with_content(content);
        let size = P::with_text(text.as_ref()).min_bounds();
        Self { text, size }
    }

    fn wrap<P: Paragraph>(&mut self, width: f32) {
        if self.size.width > width {
            self.text.bounds.width = width;
            self.text.wrapping = text::Wrapping::WordOrGlyph;
            self.size = P::with_text(self.text.as_ref()).min_bounds();
        }
    }

    fn draw(mut self, renderer: &mut impl text::Renderer, x: f32, y: f32, color: Color, clip: Rectangle) {
        // A transformed rectangle must have finite dimensions.
        self.text.bounds.width = self.text.bounds.width.min(self.size.width.ceil() + 1.);
        self.text.bounds.height = self.size.height.ceil();
        renderer.fill_text(self.text, Point::new(x, y), color, clip);
    }
}

struct Row {
    color: Color,
    reference: bool,
    name: Option<Run>,
    value: Run,
}

fn place(anchor: Point, right: f32, size: Size, room: Rectangle, gap: f32) -> Point {
    let x = if anchor.x + gap + size.width <= right.min(room.x + room.width) {
        anchor.x + gap
    } else {
        anchor.x - gap - size.width
    };
    Point::new(
        x.max(room.x).min(room.x + room.width - size.width),
        (anchor.y - size.height / 2.)
            .max(room.y)
            .min(room.y + room.height - size.height),
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::chart) fn draw_tooltip_box<R: text::Renderer>(
    layer: Layer,
    renderer: &mut R,
    design: &dyn Design,
    tooltip: &Tooltip,
    entries: &[hover::Row],
    labels: Option<hover::Labels>,
    anchor: Point,
    right_limit_x: f32,
    chart: Rectangle,
    ink: Color,
    viewport: &Rectangle,
) {
    let em = design.font_size();
    let base = Text {
        content: (),
        bounds: Size::INFINITE,
        size: em.into(),
        font: design.font(),
        align_x: text::Alignment::Left,
        align_y: Vertical::Top,
        line_height: text::LineHeight::Relative(1.4),
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
        ellipsis: text::Ellipsis::None,
        hint_factor: renderer.hint_factor(),
        font_features: Vec::new(),
        font_variations: Vec::new(),
        letter_spacing: Default::default(),
        weight: None,
    };
    let structured = labels.is_some();
    let bold = Text {
        font: Font {
            weight: Weight::Bold,
            ..base.font
        },
        ..base.clone()
    };
    let title = Text {
        size: (em * 1.1).into(),
        font: Font {
            weight: Weight::Semibold,
            ..base.font
        },
        ..base.clone()
    };
    let labels = labels.unwrap_or_else(|| hover::Labels {
        heading: None,
        rows: entries
            .iter()
            .map(|row| hover::Label {
                name: None,
                value: row.format(tooltip),
                color: row.color,
                reference: false,
            })
            .collect(),
    });
    let mut heading = labels.heading.map(|s| Run::new::<R::Paragraph>(s, &title));
    let mut rows: Vec<_> = labels
        .rows
        .into_iter()
        .map(|row| Row {
            color: row.color,
            reference: row.reference,
            name: row.name.map(|s| Run::new::<R::Paragraph>(s, &base)),
            value: Run::new::<R::Paragraph>(row.value, if structured { &bold } else { &base }),
        })
        .collect();
    let name = rows
        .iter()
        .filter_map(|r| r.name.as_ref())
        .map(|n| n.size.width)
        .fold(0., f32::max);
    let value = rows.iter().map(|r| r.value.size.width).fold(0., f32::max);
    let pad = em;
    let swatch = if tooltip.swatch { em * 1.35 } else { 0. };
    let gap = if name > 0. { em * 2. } else { 0. };
    let heading_width = heading.as_ref().map_or(0., |h| h.size.width);
    let natural = (name + value + gap + swatch).max(heading_width) + 2. * pad;
    let room = |size| layer.bounds(chart, *viewport, size).intersection(viewport);
    let Some(available) = room(Size::new(natural + 4., 0.)) else {
        return;
    };
    let width = natural
        .min(available.width - 4.)
        .max(2. * pad + swatch + if structured { value } else { em });
    let inner = width - 2. * pad;
    let space = inner - swatch;
    let stacked = name > 0. && space - value - gap + 0.001 < name.min(4. * em);
    let label_width = if stacked { space } else { (space - value - gap).max(0.) };
    if let Some(h) = &mut heading {
        h.wrap::<R::Paragraph>(inner);
    }
    for row in &mut rows {
        if let Some(name) = &mut row.name {
            name.wrap::<R::Paragraph>(label_width);
        }
        if !structured {
            row.value.wrap::<R::Paragraph>(space);
        }
    }

    let row_gap = em * 0.6;
    let heading_height = heading.as_ref().map_or(0., |h| h.size.height + em * 1.2);
    let row_height = |row: &Row| {
        let name = row.name.as_ref().map_or(0., |name| name.size.height);
        if stacked {
            name + row.value.size.height
        } else {
            name.max(row.value.size.height)
        }
    };
    let height = 2. * pad
        + heading_height
        + rows.iter().map(row_height).sum::<f32>()
        + row_gap * rows.len().saturating_sub(1) as f32;
    let Some(room) = room(Size::new(width + 4., height + 4.)) else {
        return;
    };
    let room = room.shrink(2.);
    // An indivisible value or tall stack can still exceed the viewport.
    // Keep the complete reading together in this last resort.
    let scale = (room.width / width).min(room.height / height).min(1.);
    if scale <= 0. {
        return;
    }
    let origin = place(
        anchor,
        right_limit_x,
        Size::new(width * scale, height * scale),
        room,
        em,
    );
    let surface = Color {
        a: 1.,
        ..design.background_color()
    };
    let rule = design
        .divider_color()
        .resolve(surface, design.text_pair(), &design.seed(), None);
    let transform = Transformation::translate(origin.x, origin.y) * Transformation::scale(scale);
    renderer.with_transformation(transform, |renderer| {
        let card = Rectangle::with_size(Size::new(width, height));
        renderer.fill_quad(
            Quad {
                bounds: card,
                border: Border {
                    width: 1.,
                    radius: (em * 0.75).into(),
                    color: rule,
                },
                shadow: Shadow {
                    color: Color::BLACK.scale_alpha(0.15),
                    offset: Vector::new(0., 3.),
                    blur_radius: 12.,
                },
                ..Quad::default()
            },
            surface,
        );
        if let Some(heading) = heading {
            heading.draw(renderer, pad, pad, ink, card);
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle {
                        x: pad,
                        y: pad + heading_height - em * 0.6,
                        width: inner,
                        height: 1.,
                    },
                    ..Quad::default()
                },
                rule,
            );
        }
        let mut y = pad + heading_height;
        for row in rows {
            let h = row_height(&row);
            let color = if tooltip.colored_text { row.color } else { ink };
            if tooltip.swatch {
                let size = em * 0.66;
                let thickness = if row.reference { size / 3. } else { size };
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle {
                            x: pad,
                            y: y + em * 0.7 - thickness / 2.,
                            width: size,
                            height: thickness,
                        },
                        border: Border::default().rounded(thickness / 2.),
                        ..Quad::default()
                    },
                    row.color,
                );
            }
            let x = pad + swatch;
            if let Some(name) = row.name {
                name.draw(renderer, x, y, color, card);
            }
            let value_x = if structured {
                width - pad - row.value.size.width
            } else {
                x
            };
            let value_y = if stacked { y + h - row.value.size.height } else { y };
            row.value.draw(renderer, value_x, value_y, color, card);
            y += h + row_gap;
        }
    });
}

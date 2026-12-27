use super::*;
use crate::core::renderer::Renderer as _;
use crate::core::widget::Tree;
use crate::core::{Color, Layout, Length, Point, Rectangle, Size, Theme, Widget, layout, mouse, renderer};
use crate::widget::renderer::geometry::{Renderer as _, Style};
use crate::widget::{Widget as _, canvas};

mod endpoints;

const MARKS: [Color; 4] = [
    Color::from_rgb(1.0, 0.0, 0.0),
    Color::from_rgb(0.0, 1.0, 0.0),
    Color::from_rgb(0.0, 0.0, 1.0),
    Color::from_rgb(1.0, 0.0, 1.0),
];

/// Bars over Jan to Apr on a fixed 0 to 6 axis, each painted its own color.
fn bars(values: [f64; 4]) -> crate::Data {
    let mut series = crate::bar(values);
    for (index, color) in MARKS.into_iter().enumerate() {
        series.set_point_color(index, color);
    }
    crate::data(crate::bars([series]))
        .x_axis_labels(["Jan", "Feb", "Mar", "Apr"])
        .y_axis_bounds(0., 6.)
}

fn record(data: &crate::Data) -> Recording {
    record_at(data, Size::new(480.0, 320.0))
}

fn record_at(data: &crate::Data, size: Size) -> Recording {
    let chart = crate::chart::<(), Theme, Recorder>(data)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();
    Recording::new(chart, &Theme::Light, size)
}

/// The filled paths painted in one of the bar colors, in paint order.
fn marks(recording: &Recording) -> Vec<(Color, Rectangle)> {
    recording
        .primitives()
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Path(path) => match path.paint() {
                Paint::Fill(fill) => match fill.style() {
                    Style::Solid(color) if MARKS.contains(color) => Some((*color, path.bounds())),
                    _ => None,
                },
                Paint::Stroke(_) => None,
            },
            _ => None,
        })
        .collect()
}

fn runs(recording: &Recording) -> Vec<&Run> {
    recording
        .primitives()
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(run) => Some(run),
            _ => None,
        })
        .collect()
}

#[test]
fn a_recorded_bar_chart_has_one_path_per_bar_in_draw_order() {
    let data = bars([3., 5., 2., 4.]);
    let recording = record(&data);
    let marks = marks(&recording);

    let colors: Vec<Color> = marks.iter().map(|(color, _)| *color).collect();
    assert_eq!(colors, MARKS, "each bar is one path, painted in data order");
    assert!(
        marks.windows(2).all(|pair| pair[0].1.x < pair[1].1.x),
        "bars run left to right: {marks:?}"
    );
    let heights: Vec<f32> = marks.iter().map(|(_, bounds)| bounds.height).collect();
    let unit = heights[0] / 3.0;
    for (height, value) in heights.iter().zip([3.0, 5.0, 2.0, 4.0]) {
        assert!(
            (height - value * unit).abs() < 0.5,
            "height {height} for {value}: {heights:?}"
        );
    }
    assert_eq!(recording.unrecorded().count(), 0, "a plain bar chart records whole");
}

#[test]
fn a_recorded_chart_keeps_its_axis_labels_as_text() {
    let data = bars([3., 5., 2., 4.]);
    let recording = record(&data);
    let runs = runs(&recording);

    for label in ["Jan", "Feb", "Mar", "Apr"] {
        let run = runs.iter().find(|run| run.text() == label).unwrap_or_else(|| {
            panic!(
                "{label} is a text run: {:?}",
                runs.iter().map(|run| run.text()).collect::<Vec<_>>()
            )
        });
        assert_eq!(run.glyphs().len(), label.len(), "{label} keeps a glyph per letter");
        assert!(run.size() > 0.0);
        assert!(!run.face().data().is_empty(), "{label} carries its face's bytes");
        assert!(
            run.glyphs()
                .windows(2)
                .all(|pair| pair[0].origin().x < pair[1].origin().x)
        );
        assert_eq!(run.cluster(&run.glyphs()[0]), &label[..1]);
    }
    let marks = marks(&recording);
    let jan = runs
        .iter()
        .find(|run| run.text() == "Jan")
        .map(|run| run.glyphs()[0].origin());
    assert!(
        jan.is_some_and(|origin| origin.y > marks[0].1.y + marks[0].1.height),
        "Jan sits below its bar"
    );
}

/// Prefer the full series path over the swatch in its legend.
fn stroke_bounds(recording: &Recording, color: Color) -> Rectangle {
    recording
        .primitives()
        .iter()
        .filter_map(|primitive| {
            if let Primitive::Path(path) = primitive
                && let Paint::Stroke(stroke) = path.paint()
                && stroke.style() == &Style::Solid(color)
            {
                Some(path.bounds())
            } else {
                None
            }
        })
        .max_by(|a, b| a.width.total_cmp(&b.width))
        .expect("a line painted in the requested color")
}

fn plate(recording: &Recording, color: Color) -> Rectangle {
    recording
        .primitives()
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.background() == &crate::core::Background::Color(color) => Some(quad.bounds()),
            _ => None,
        })
        .expect("a label painted with the requested fill")
}

#[test]
fn measured_endpoint_stays_on_its_authored_side_after_chart_clipping() {
    use crate::axis::Order;
    use crate::line::label::{Position, Show};

    for (order, position) in [(Order::Forward, Position::Right), (Order::Reverse, Position::Left)] {
        let label = (position + Show::LastOnly)
            .format(|_| "−€123,456".into())
            .color(MARKS[3])
            .fill(MARKS[1]);
        let data = crate::data(crate::line([3., 1., 4.]).color(MARKS[0]).data_labels(label))
            .x_axis(|axis| axis.with_order(order).none())
            .y_axis_bounds(0., 6.);
        let recording = record(&data);
        let line = stroke_bounds(&recording, MARKS[0]);
        let bounds = plate(&recording, MARKS[1]);
        let gap = match order {
            Order::Forward => bounds.x - (line.x + line.width),
            Order::Reverse => line.x - (bounds.x + bounds.width),
        };
        assert!(
            (gap - 6.).abs() < 0.01,
            "the endpoint keeps its gap: {line:?}, {bounds:?}"
        );
        assert!(bounds.x >= 0. && bounds.x + bounds.width <= recording.size().width + 0.01);
        let glyphs: Vec<_> = runs(&recording)
            .into_iter()
            .filter(|run| run.color() == MARKS[3])
            .flat_map(Run::glyphs)
            .collect();
        assert!(
            !glyphs.is_empty(),
            "the endpoint keeps its explicit ink even at low contrast"
        );
        assert!(glyphs.iter().all(|glyph| bounds.expand(0.5).contains(glyph.origin())));
    }
}

#[test]
fn a_changed_data_point_moves_its_recorded_mark() {
    let before = marks(&record(&bars([3., 5., 2., 4.])));
    let after = marks(&record(&bars([3., 5., 2., 1.])));

    assert_eq!(before[..3], after[..3], "unchanged bars stay put");
    let (moved, was) = (after[3].1, before[3].1);
    assert!(
        moved.y > was.y,
        "a smaller value lowers the bar's top: {was:?} → {moved:?}"
    );
    assert!((moved.height * 4.0 - was.height).abs() < 0.5);
    assert_eq!(moved.x, was.x);
}

/// Opens three layers in a row, one inside another, then draws a canvas
/// frame whose clipped draft sits in a fourth.
struct Layers;

impl crate::core::widget::Meta for Layers {}

impl Widget<(), Theme, Recorder> for Layers {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Recorder, limits: &layout::Limits) {
        tree.size = limits.bounds();
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Recorder,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let quad = |bounds| renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        };
        renderer.with_layer(
            Rectangle::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0)),
            |renderer| {
                renderer.fill_quad(quad(Rectangle::new(Point::ORIGIN, Size::new(5.0, 5.0))), Color::BLACK);
            },
        );
        renderer.with_layer(
            Rectangle::new(Point::new(20.0, 0.0), Size::new(10.0, 10.0)),
            |renderer| {
                renderer.fill_quad(
                    quad(Rectangle::new(Point::new(20.0, 0.0), Size::new(5.0, 5.0))),
                    Color::BLACK,
                );
                renderer.with_layer(Rectangle::new(Point::new(22.0, 2.0), Size::new(4.0, 4.0)), |renderer| {
                    renderer.fill_quad(
                        quad(Rectangle::new(Point::new(22.0, 2.0), Size::new(5.0, 5.0))),
                        Color::BLACK,
                    );
                });
            },
        );
        let mut frame = canvas::Frame::new(renderer, Size::new(100.0, 100.0));
        frame.with_clip(Rectangle::new(Point::new(40.0, 0.0), Size::new(10.0, 10.0)), |frame| {
            frame.fill_rectangle(Point::new(40.0, 0.0), Size::new(20.0, 20.0), Color::BLACK);
        });
        let geometry = frame.into_geometry();
        renderer.with_layer(
            Rectangle::new(Point::new(35.0, 0.0), Size::new(10.0, 10.0)),
            |renderer| {
                renderer.draw_geometry(geometry);
            },
        );
    }
}

#[test]
fn clips_are_recorded_in_the_order_they_are_pushed() {
    let recording = Recording::new(Layers.boxed(), &Theme::Light, Size::new(100.0, 100.0));

    let clips: Vec<Clip> = recording
        .primitives()
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Clip(clip) => Some(*clip),
            _ => None,
        })
        .collect();
    let square = |x, y, side| Rectangle::new(Point::new(x, y), Size::new(side, side));
    assert_eq!(clips, [
        Clip::Push(square(0.0, 0.0, 10.0)),
        Clip::Pop,
        Clip::Push(square(20.0, 0.0, 10.0)),
        Clip::Pop,
        Clip::Push(square(22.0, 2.0, 4.0)),
        Clip::Pop,
        Clip::Push(Rectangle::new(Point::new(40.0, 0.0), Size::new(5.0, 10.0))),
        Clip::Pop,
    ]);
    let last = recording.primitives().iter().rev().nth(1);
    assert!(
        matches!(last, Some(Primitive::Path(path)) if path.bounds() == square(40.0, 0.0, 20.0)),
        "the clipped draft keeps its whole outline under its clip: {last:?}"
    );
}

use super::*;
use crate::core::renderer::Renderer as _;
use crate::core::widget::Tree;
use crate::core::{Color, Layout, Length, Point, Rectangle, Size, Theme, Widget, layout, mouse, renderer};
use crate::widget::renderer::geometry::{Renderer as _, Style};
use crate::widget::{Widget as _, canvas};

mod bar_labels;
mod category;
mod endpoints;
mod fills;
mod plot;
mod rows;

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
fn empty_boxplot_samples_leave_a_gap_and_keep_the_next_category() {
    for horizontal in [false, true] {
        let boxes = crate::boxplot([
            crate::entry_from_data(&[]).with_color(MARKS[0]),
            crate::entry_from_data(&[0.]).with_color(MARKS[1]),
        ]);
        let boxes = if horizontal { boxes.horizontal() } else { boxes };
        let recording = record(&crate::data(boxes).animate(false));
        let drawn = |color| {
            recording.primitives().iter().any(|p| {
                matches!(p, Primitive::Path(path)
                if matches!(path.paint(), Paint::Stroke(stroke) if stroke.style() == &Style::Solid(color)))
            })
        };
        assert!(!drawn(MARKS[0]));
        assert!(drawn(MARKS[1]));
    }
}

#[test]
fn recorded_label_bounds_follow_the_placed_values_only() {
    let value = "123,456,789,000";
    let label = crate::bar::Label::new().with_format(move |_| value.to_owned());
    let data = crate::data(crate::bars([4., 4.]).data_labels(label))
        .title("2026")
        .x_axis_labels(["2024", "2025"]);
    for (width, crowded) in [(144., true), (600., false)] {
        let recording = record_at(&data, Size::new(width, 200.));
        let labels = recording.data_label_bounds();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].intersection(&labels[1]).is_some(), crowded);
        let values: Vec<_> = runs(&recording).into_iter().filter(|run| run.text() == value).collect();
        assert_eq!(values.len(), labels.len());
        for (bounds, run) in labels.iter().zip(values) {
            assert!(bounds.contains(run.glyphs()[1].origin()));
        }
    }
}

#[test]
fn waterfall_width_sets_the_step_edges_and_connector_span() {
    use crate::waterfall::{self, EntryKind};

    let steps = waterfall::waterfall([
        waterfall::entry(3, EntryKind::Total).color(MARKS[0]),
        waterfall::entry(2, EntryKind::Increase).color(MARKS[1]),
    ]);
    for (bridge, fraction) in [(steps.clone(), 0.75), (steps.with_size(0.55), 0.55)] {
        let recording = record(&crate::data(bridge).animate(false).y_axis_bounds(0., 6.));
        let bars = marks(&recording);
        let [(_, left), (_, right)] = bars.as_slice() else {
            panic!("expected two waterfall steps");
        };
        let band = right.center_x() - left.center_x();
        assert!((left.width - band * fraction).abs() < 0.01);
        assert!(recording.primitives().iter().any(|primitive| {
            let Primitive::Path(path) = primitive else { return false };
            matches!(path.segments(), [Segment::Move(a), Segment::Line(b)]
                if a.y == b.y && (a.x - left.x - left.width).abs() < 0.01 && (b.x - right.x).abs() < 0.01)
        }));
    }
}

#[test]
fn horizontal_waterfall_keeps_signed_steps_labels_and_connectors_in_both_orders() {
    use crate::waterfall::EntryKind::*;
    use crate::waterfall::{self};

    let bridge = waterfall::waterfall([
        waterfall::entry(-4.1, Decrease).color(MARKS[0]).text("-4.1"),
        waterfall::entry(3.2, Increase).color(MARKS[1]).text("+3.2"),
        waterfall::entry(1.5, Increase).color(MARKS[2]).text("+1.5"),
        waterfall::entry(0.6, Total).color(MARKS[3]).text("+0.6"),
    ])
    .with_size(0.55)
    .horizontal();
    for reverse in [false, true] {
        let data = crate::data(bridge.clone())
            .animate(false)
            .y_axis_labels(["Revenue", "Cost of sales", "Operating costs", "Total"])
            .y_axis(|axis| if reverse { axis.reverse() } else { axis });
        let recording = record_at(&data, Size::new(410., 224.));
        let steps = marks(&recording);
        let [(_, first), (_, next), (_, last), (_, total)] = steps.as_slice() else {
            panic!("four steps")
        };
        assert_eq!(first.y < next.y, reverse);
        assert!((first.height - 0.55 * (first.center_y() - next.center_y()).abs()).abs() < 0.01);
        assert!((first.x - next.x).abs() < 0.01);
        assert!((first.x + first.width - total.x).abs() < 0.01);
        assert!((last.x + last.width - total.x - total.width).abs() < 0.01);
        let labels = recording.data_label_bounds();
        assert_eq!(labels.len(), 4);
        assert!(labels[0].x + labels[0].width < first.x);
        for (label, (_, step)) in labels.iter().zip(&steps).skip(1) {
            assert!(label.x > step.x + step.width);
        }
        for pair in steps.windows(2) {
            let (from, to) = (pair[0].1, pair[1].1);
            let end = if from == *first { from.x } else { from.x + from.width };
            let (upper, lower) = if reverse { (from, to) } else { (to, from) };
            assert!(recording.primitives().iter().any(|primitive| {
                let Primitive::Path(path) = primitive else {return false};
                matches!(path.segments(),[Segment::Move(a),Segment::Line(b)]
                    if a.x==b.x && (a.x-end).abs()<0.01 && (a.y-upper.y-upper.height).abs()<0.01 && (b.y-lower.y).abs()<0.01)
            }));
        }
    }
}

#[test]
fn compact_waterfall_labels_clear_the_high_and_low_bars() {
    use crate::waterfall::{self, EntryKind};

    let labels = ["-€4.1M", "+€3.2M", "+€1.5M", "+€0.6M"];
    let bridge = |labeled: bool| {
        let entry = |i: usize, value, kind| {
            let bar = waterfall::entry(value, kind).color(MARKS[i]);
            if labeled { bar.text(labels[i]) } else { bar }
        };
        crate::data(waterfall::waterfall([
            entry(0, -4_100_000, EntryKind::Total),
            entry(1, 3_200_000, EntryKind::Increase),
            entry(2, 1_500_000, EntryKind::Increase),
            entry(3, 600_000, EntryKind::Total),
        ]))
        .animate(false)
        .x_axis_labels(["Revenue", "Cost of sales", "Opex", "Total"])
        .y_axis_labels(|v: f64| format!("€{:.0}M", v / 1_000_000.))
    };
    let size = Size::new(336., 173.);
    let fixed = |labeled| {
        marks(&record_at(
            &bridge(labeled).y_axis_bounds(-7_000_000., 5_000_000.),
            size,
        ))
    };
    assert_eq!(fixed(false), fixed(true), "explicit headroom is sufficient");

    let recording = record_at(&bridge(true), size);
    let bars = marks(&recording);
    let runs = runs(&recording);
    assert_eq!(bars.len(), labels.len());
    for ((_, bar), label) in bars.iter().zip(labels) {
        let run = runs.iter().find(|run| run.text() == label).expect("waterfall label");
        let baseline = run.glyphs()[0].origin().y;
        let gap = if label.starts_with('-') {
            baseline - run.size() - bar.y - bar.height
        } else {
            bar.y - baseline
        };
        assert!(gap > 0., "{label} overlaps its bar by {}px", -gap);
    }
}

fn backed(recording: &Recording, label: Rectangle) -> bool {
    use crate::Design;

    let fill = crate::core::Background::Color(Theme::Light.background_color());
    recording.primitives().iter().any(|primitive| {
        matches!(primitive, Primitive::Quad(quad) if quad.background() == &fill
            && quad.bounds().is_within(&label.expand(0.01))
            && label.is_within(&quad.bounds().expand(0.01)))
    })
}

fn references(recording: &Recording, color: Color) -> impl Iterator<Item = (&Path, &Stroke)> {
    recording.primitives().iter().filter_map(move |primitive| {
        let Primitive::Path(path) = primitive else { return None };
        let Paint::Stroke(stroke) = path.paint() else {
            return None;
        };
        (stroke.style() == &Style::Solid(color)).then_some((path, stroke))
    })
}

fn reference(recording: &Recording, color: Color) -> (&Path, &Stroke) {
    references(recording, color).next().expect("reference line")
}

#[test]
fn a_crossing_line_clears_the_measured_bar_value_without_moving_it() {
    use crate::core::font::Weight;

    let selected = (0..=40)
        .map(|i| if i == 20 { 35_000. } else { f64::NAN })
        .collect::<Vec<_>>();
    let label = crate::bar::Label::new()
        .with_size(13.)
        .with_weight(Weight::Semibold)
        .with_format(|_| "$35,000".into());
    let bars = crate::bars([crate::bar(selected).with_labels(label)]);
    let trend = |ceiling: f64| {
        let values: Vec<_> = (0..=40).map(|i| (20_000. + i as f64 * 1000.).min(ceiling)).collect();
        crate::line(values)
    };
    let draw = |ceiling| {
        let marks = vec![
            bars.clone().into(),
            trend(ceiling).width(1.5).style(crate::LineStyle::Dashed).into(),
            trend(35_000.).width(3.).into(),
        ];
        record(&crate::data(marks).y_axis_bounds(0., 70_000.))
    };
    let crossing = draw(60_000.);
    let clear = draw(35_000.);
    let &[value] = crossing.data_label_bounds() else {
        panic!("one bar value")
    };
    assert_eq!(clear.data_label_bounds(), &[value]);
    assert!(value.y + value.height < crossing.plot_hits()[0].bounds().y);
    assert!(!backed(&clear, value));
    assert!(backed(&crossing, value));
}

#[test]
fn rules_clear_bar_values_and_use_the_space_between_bars_on_both_axes() {
    use crate::geometry::intersect;

    for horizontal in [false, true] {
        // Per-point colors keep each bar in a separate recorded path.
        let mut series = crate::bar([88., 50., 82., 89.]);
        for (index, color) in MARKS.into_iter().enumerate() {
            series.set_point_color(index, color);
        }
        let bars = crate::bars([series]).with_size(0.6);
        let rule = crate::rule(53.).color(MARKS[1]);
        let (bars, rule) = if horizontal {
            (bars.horizontal(), rule.vertical())
        } else {
            (bars, rule)
        };
        for caption in [false, true] {
            let rule = if caption {
                rule.clone().label("Goal")
            } else {
                rule.clone()
            };
            let data = crate::Data::from(vec![bars.clone().into(), rule.into()]).animate(false);
            let data = if horizontal {
                data.x_axis_bounds(0., 100.)
            } else {
                data.y_axis_bounds(0., 100.)
            };
            let recording = record(&data);
            let labels = recording.data_label_bounds();
            assert_eq!(labels.len(), 4 + usize::from(caption));
            let segments = reference(&recording, MARKS[1]).0.segments();
            let [Segment::Move(a), Segment::Line(b), Segment::Move(c), Segment::Line(d)] = segments else {
                panic!("the 50 label must interrupt the stroke: {segments:?}");
            };
            assert!(intersect::line_rect(*a, *d, labels[1]));
            for rect in labels {
                assert!(!intersect::line_rect(*a, *b, *rect));
                assert!(!intersect::line_rect(*c, *d, *rect));
            }
            if caption {
                assert!(!backed(&recording, labels[4]));
                let bars = marks(&recording);
                assert_eq!(bars.len(), 4);
                assert!(bars.iter().all(|(_, bar)| !labels[4].intersects(bar)));
                assert!(labels[..4].iter().all(|value| !labels[4].intersects(value)));
            }
        }
    }
}

#[test]
fn dashed_rules_submit_separate_strokes_around_measured_bar_labels() {
    use crate::LineStyle;
    use crate::geometry::intersect;

    for style in [LineStyle::Dashed, LineStyle::Dotted] {
        let bars = crate::bars([80., 50., 90.]).horizontal();
        let rule = crate::rule(53.).vertical().style(style).color(MARKS[1]);
        let data = crate::Data::from(vec![bars.into(), rule.into()])
            .x_axis_bounds(0., 100.)
            .animate(false);
        let recording = record(&data);
        let value = recording.data_label_bounds()[1];
        // iced walks a dashed path across subpath boundaries. Only two
        // distinct stroke calls keep the space over the digits clear.
        let runs: Vec<_> = references(&recording, MARKS[1])
            .map(|(path, stroke)| {
                assert!(!stroke.dash().is_empty());
                let [Segment::Move(a), Segment::Line(b)] = path.segments() else {
                    panic!("a dashed stroke must end at the gap");
                };
                assert!(!intersect::line_rect(*a, *b, value));
                (*a, *b)
            })
            .collect();
        assert_eq!(runs.len(), 2);
        assert!(intersect::line_rect(runs[0].1, runs[1].0, value));
    }
}

#[test]
fn a_rule_over_solid_bars_backs_only_its_caption() {
    let bars = crate::bars([8., 8., 8., 8.]).with_size(1.);
    let rule = crate::rule(4.).label("Target");
    let recording = record(&crate::Data::from(vec![bars.into(), rule.into()]).animate(false));
    let labels = recording.data_label_bounds();
    assert_eq!(labels.len(), 5);
    assert!(backed(&recording, labels[4]));
    assert!(labels[..4].iter().all(|&value| !backed(&recording, value)));
}

#[test]
fn rule_dash_patterns_use_the_same_caps_and_lengths_as_lines() {
    use crate::LineStyle;
    use crate::widget::canvas::LineCap;

    let data = crate::Data::from(vec![
        crate::bars([4., 5., 6.]).into(),
        crate::rule(3.).color(MARKS[0]).into(),
        crate::rule(2.).color(MARKS[1]).style(LineStyle::Dashed).into(),
        crate::rule(1.)
            .vertical()
            .color(MARKS[2])
            .style(LineStyle::Dotted)
            .into(),
    ])
    .animate(false);
    let recording = record(&data);
    let rule = |color| reference(&recording, color).1;
    assert!(rule(MARKS[0]).dash().is_empty());
    assert_eq!(rule(MARKS[1]).dash(), &[8., 4.]);
    assert_eq!(rule(MARKS[2]).dash(), &[1., 3.]);
    assert!(matches!(rule(MARKS[2]).cap(), LineCap::Round));
}

#[test]
fn unstyled_band_and_rule_labels_follow_the_chart_background() {
    let data = crate::Data::from(vec![
        crate::line([1., 2., 3., 2.]).into(),
        crate::band(1.5, 3.).vertical().label("Forecast").into(),
        crate::rule(1.).vertical().label("Close").into(),
        crate::rule(2.5).color(MARKS[0]).label("Fixed").into(),
    ])
    .animate(false);

    for (background, expected) in [(Color::WHITE, Color::BLACK), (Color::BLACK, Color::WHITE)] {
        // Keep the same black/white text pair as the surface changes.
        let theme = Theme::custom_with_fn("Surface", Theme::Light.seed(), |_| {
            let mut palette = *Theme::Light.palette();
            palette.background.base.color = background;
            palette.background.base.text = Color::BLACK;
            palette
        });
        let chart = crate::chart::<(), Theme, Recorder>(&data)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed();
        let recording = Recording::new(chart, &theme, Size::new(600., 340.));
        let labels = runs(&recording);
        let ink = |text: &str| labels.iter().find(|run| run.text() == text).expect("label").color();
        assert_eq!(ink("Forecast"), expected);
        assert_eq!(ink("Close"), expected);
        assert_eq!(ink("Fixed"), MARKS[0]);
    }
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

#[test]
fn callout_leader_contrasts_with_the_plot_while_the_title_keeps_its_color() {
    let fill = Color::from_rgb8(28, 87, 202);
    let gray = Color::from_rgb8(136, 136, 136);
    for (theme, ink) in [
        (Theme::Light, Color::WHITE),
        (Theme::Dark, Color::WHITE),
        (Theme::Light, gray),
    ] {
        let note = crate::annotation::entry(0, 0, 1)
            .offset(108., -20.)
            .background(fill)
            .color(ink)
            .title("Dispatch +15,310");
        let data = crate::data(vec![crate::line([1., 2., 3.]).into(), note.into()]).animate(false);
        let chart = crate::chart::<(), Theme, Recorder>(&data)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed();
        let recording = Recording::new(chart, &theme, Size::new(640., 300.));
        let title = runs(&recording)
            .into_iter()
            .find(|run| run.text() == "Dispatch +15,310")
            .expect("title");
        assert_eq!(title.color(), ink);
        let leader = recording
            .primitives()
            .iter()
            .find_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                let Paint::Stroke(stroke) = path.paint() else {
                    return None;
                };
                let Style::Solid(color) = stroke.style() else {
                    return None;
                };
                let bounds = path.bounds();
                ((bounds.width - 108.).abs() < 0.01 && (bounds.height - 20.).abs() < 0.01).then_some(*color)
            })
            .expect("connector to the badge");
        let plot = crate::design::Design::background_color(&theme);
        assert!(
            leader.relative_contrast(plot) >= 3.,
            "{leader:?} disappears on {plot:?}"
        );
        if ink.relative_contrast(plot) >= 3. {
            assert_eq!(leader, ink);
        }
    }
}

#[test]
fn annotation_text_size_moves_the_plate_and_connector_but_keeps_the_guide() {
    let callout = crate::annotation::entry(0, 0, 1)
        .subject(crate::annotation::Subject::Guide(crate::Orientation::Bottom))
        .offset(500., -500.)
        .background(MARKS[1])
        .color(MARKS[2])
        .title("Peak +95")
        .note("Inbound");
    let measure = |note: crate::Annotation, sizes| {
        let data = crate::data(vec![crate::line([1., 2., 1.]).into(), note.into()])
            .y_axis_bounds(0., 4.)
            .animate(false);
        let recording = record(&data);
        assert!(!recording.callout_overflow(), "the nudged note still fits");
        let plate = marks(&recording)
            .into_iter()
            .find(|m| m.0 == MARKS[1])
            .expect("plate")
            .1;
        let labels = runs(&recording);
        let title = labels.iter().find(|run| run.text() == "Peak +95").expect("title");
        let body = labels.iter().find(|run| run.text() == "Inbound").expect("body");
        assert_eq!((title.size(), body.size()), sizes);
        assert!(title.face().weight() > body.face().weight());
        assert!(title.glyphs()[0].origin().y < body.glyphs()[0].origin().y);
        assert!(
            title
                .glyphs()
                .iter()
                .chain(body.glyphs())
                .all(|g| plate.contains(g.origin()))
        );

        let guide = stroke_bounds(&recording, MARKS[2].scale_alpha(0.5));
        let [Segment::Move(anchor), Segment::Line(end)] = reference(&recording, MARKS[2]).0.segments() else {
            panic!("straight connector");
        };
        assert!(anchor.distance(guide.position()) < 0.01);
        assert!(end.distance(Point::new(plate.x, plate.y + plate.height)) < 0.01);
        (plate, guide)
    };

    let (small, guide) = measure(callout.clone(), (12., 11.));
    let (large, resized_guide) = measure(callout.text_size(26.), (26., 26.));
    assert_eq!(guide, resized_guide);
    assert!(large.width > small.width && large.height > small.height);
    assert!(large.x < small.x && (large.y - small.y).abs() < 0.01);
}

#[test]
fn oversized_annotation_keeps_its_size_and_omits_a_covered_connector() {
    let note = crate::annotation::entry(0, 0, 1)
        .title("Beyond the plot")
        .text_size(96.)
        .color(MARKS[2])
        .background(MARKS[1]);
    let data = crate::data(vec![crate::xy([(0., 1.), (1., 2.), (2., 1.)]).into(), note.into()])
        .y_axis_bounds(0., 4.)
        .animate(false);
    let recording = record_at(&data, Size::new(240., 150.));
    assert!(recording.callout_overflow());
    let plate = marks(&recording)
        .into_iter()
        .find(|m| m.0 == MARKS[1])
        .expect("plate")
        .1;
    assert!(plate.width > recording.size().width);
    assert!(
        runs(&recording)
            .iter()
            .any(|run| run.text() == "Beyond the plot" && run.size() == 96.)
    );
    assert!(references(&recording, MARKS[2]).next().is_none());
}

#[test]
fn annotation_only_reports_a_covered_anchor_for_a_requested_connector() {
    use crate::annotation;
    let overflows = |note: crate::Annotation| {
        let data = crate::data(vec![crate::line([1., 2., 1.]).into(), note.into()])
            .y_axis_bounds(0., 4.)
            .animate(false);
        record(&data).callout_overflow()
    };
    let centered = annotation::entry(0, 0, 1).offset(0., 0.);
    assert!(!overflows(centered.clone()));
    assert!(!overflows(centered.clone().title(" ")));
    assert!(overflows(centered.clone().note("Inbound")));
    let unlinked = centered.connector(annotation::Connector::None);
    assert!(!overflows(unlinked.clone().note("Inbound")));
    assert!(overflows(unlinked.title("Beyond the plot").text_size(96.)));
    assert!(!overflows(annotation::entry(0, 0, 3).title("Missing").text_size(256.)));
    assert!(!overflows(crate::annotation(1., 7.).title("Off chart").text_size(256.)));
}

#[test]
fn annotation_guide_projects_the_peak_to_the_axis_without_a_connector() {
    use crate::annotation::{Connector, Subject};

    let guide = |index| {
        crate::annotation::entry(0, 0, index)
            .color(MARKS[2])
            .subject(Subject::Guide(crate::Orientation::Bottom))
            .connector(Connector::None)
    };
    let line = crate::line([0., 3., 0.]).color(MARKS[0]);
    let data = crate::data(vec![line.into(), guide(1).into(), guide(3).into()])
        .y_axis_bounds(0., 4.)
        .animate(false);
    for size in [Size::new(240., 150.), Size::new(640., 300.)] {
        let recording = record_at(&data, size);
        let series = stroke_bounds(&recording, MARKS[0]);
        let mut guides = recording.primitives().iter().filter_map(|primitive| {
            let Primitive::Path(path) = primitive else { return None };
            let Paint::Stroke(stroke) = path.paint() else {
                return None;
            };
            (stroke.style() == &Style::Solid(MARKS[2].scale_alpha(0.5)) && !stroke.dash().is_empty())
                .then(|| path.bounds())
        });
        let projection = guides.next().expect("dashed guide");
        assert!(guides.next().is_none(), "missing datum has no guide");
        assert!((projection.x - series.center_x()).abs() < 0.01 && projection.width == 0.);
        assert!((projection.y - series.y).abs() < 0.01 && (projection.height - series.height).abs() < 0.01);
    }
}

#[test]
fn guide_dashes_keep_their_phase_across_a_second_series() {
    use crate::annotation::{End, Subject};
    use crate::line::marker::{Marker, Show};

    let ring = Marker::new()
        .size(8.)
        .stroke(MARKS[0])
        .stroke_width(2.)
        .show(Show::MinOnly);
    let crossing = crate::line([6., 5., 6.]).markers(ring);
    for (side, height) in [(crate::Orientation::Bottom, 9.), (crate::Orientation::Top, 1.)] {
        let series = crate::line([3., height, 4.]);
        let guide = crate::annotation::entry(0, 0, 1)
            .subject(Subject::Guide(side))
            .color(MARKS[2])
            .title("Change")
            .offset(40., -15.)
            .end(End::Dot);
        let data = crate::data(vec![series.into(), crossing.clone().into(), guide.into()])
            .y_axis_bounds(0., 10.)
            .animate(false);
        let recording = record(&data);
        let (_, dot) = marks(&recording)
            .into_iter()
            .find(|(ink, _)| *ink == MARKS[2])
            .expect("dot");
        let anchor = dot.center();
        let marker = reference(&recording, MARKS[0]).0.bounds().center();
        let (path, _) = reference(&recording, MARKS[2].scale_alpha(0.5));
        let mut near = false;
        let mut far = false;
        for dash in path.segments().chunks(2) {
            let [Segment::Move(start), Segment::Line(end)] = dash else {
                panic!("one dash")
            };
            assert!((start.y.max(end.y) <= marker.y - 5.99) || (start.y.min(end.y) >= marker.y + 5.99));
            let offset = anchor.distance(*start);
            if start.distance(marker) > 6.01 {
                assert!(
                    (offset / 12. - (offset / 12.).round()).abs() < 0.001,
                    "shifted dash at {offset}"
                );
            }
            near |= offset < anchor.distance(marker);
            far |= offset > anchor.distance(marker);
        }
        assert!(near && far);
        let halo = Style::Solid(MARKS[2].scale_alpha(0.18));
        assert!(recording.primitives().iter().any(|primitive| {
            let Primitive::Path(path) = primitive else { return false };
            matches!(path.paint(), Paint::Fill(fill) if fill.style() == &halo)
                && path.bounds().center().distance(anchor) < 0.01
                && path.bounds().width > dot.width
        }));
    }
}

#[test]
fn annotation_icon_and_title_fit_the_same_plate_at_the_plot_edge() {
    for (size, stroke, text_size) in [(12., None, None), (15., Some(2.), None), (15., Some(2.), Some(26.))] {
        let symbol = vec![
            Segment::Move(Point::ORIGIN),
            Segment::Line(Point::new(24., 12.)),
            Segment::Line(Point::new(0., 24.)),
            Segment::Close,
        ];
        let note = crate::annotation::entry(0, 0, 1)
            .connector(crate::annotation::Connector::None)
            .offset(400., -400.)
            .background(MARKS[1])
            .color(MARKS[3])
            .icon(symbol, stroke, size)
            .title("+120");
        let note = match text_size {
            Some(pixels) => note.text_size(pixels),
            None => note,
        };
        let data = crate::data(vec![crate::line([1., 2., 1.]).into(), note.into()]);
        let recording = record_at(&data, Size::new(240., 150.));
        let plate = marks(&recording)
            .into_iter()
            .find(|m| m.0 == MARKS[1])
            .expect("plate")
            .1;
        let symbol = recording
            .primitives()
            .iter()
            .find_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                match path.paint() {
                    Paint::Stroke(paint) if paint.style() == &Style::Solid(MARKS[3]) => {
                        assert!(matches!(paint.cap(), canvas::LineCap::Round));
                        assert!(matches!(paint.join(), canvas::LineJoin::Round));
                        assert_eq!(Some(paint.width()), stroke.map(|width| width * size / 24.));
                    }
                    Paint::Fill(paint) if paint.style() == &Style::Solid(MARKS[3]) => assert!(stroke.is_none()),
                    _ => return None,
                }
                Some(path.bounds())
            })
            .expect("vector icon");
        let title = runs(&recording)
            .into_iter()
            .find(|run| run.text() == "+120")
            .expect("title");
        assert_eq!(title.color(), MARKS[3]);
        assert!((symbol.width - size).abs() < 0.01 && (symbol.height - size).abs() < 0.01);
        assert!((symbol.center_y() - plate.center_y()).abs() < 0.01);
        assert!(symbol.x > plate.x && symbol.y > plate.y);
        assert!(
            title
                .glyphs()
                .iter()
                .all(|glyph| { glyph.origin().x > symbol.x + symbol.width && plate.contains(glyph.origin()) })
        );
        assert_eq!(recording.unrecorded().count(), 0);
    }
}

#[test]
fn xy_legend_distinguishes_filled_and_hollow_points_of_one_color() {
    use crate::line::marker::Marker;
    let series = |name: &str| {
        crate::xy([(0., 8.), (1., 5.)])
            .strip(["East", "West"])
            .horizontal()
            .with_name(name)
            .color(MARKS[0])
            .markers(Marker::new().size(8.))
    };
    let ring = |mark: crate::Xy| {
        mark.markers(
            Marker::new()
                .size(8.)
                .color(Color::TRANSPARENT)
                .stroke(MARKS[0])
                .stroke_width(2.),
        )
    };
    let data = |second: crate::Xy| {
        crate::Data::from(vec![series("Prior").into(), second.into()])
            .legend(crate::legend::Config::above())
            .animate(false)
    };
    let source = data(ring(series("Current")));
    let key = source.legend_key(&Theme::Light).expect("named XY series");
    assert_ne!(Some(key), data(series("Current")).legend_key(&Theme::Light));
    let chart = crate::chart::<(), Theme, Recorder>(&source).legend_only();
    let panel = Recording::new(chart.boxed(), &Theme::Light, Size::new(240., 32.));
    let filled = marks(&panel);
    assert_eq!(filled.len(), 1);
    let (outline, stroke) = reference(&panel, MARKS[0]);
    assert_eq!(stroke.width(), 2.);
    assert_eq!(outline.bounds().size(), filled[0].1.size());
    assert!(outline.bounds().x > filled[0].1.x);
    let chart = record(&source);
    let labels = runs(&chart);
    let row = |name| {
        labels.iter().find(|run| run.text() == name).expect("row").glyphs()[0]
            .origin()
            .y
    };
    assert!(row("East") < row("West"));
}

#[test]
fn horizontal_legend_shrinks_to_its_measured_entries() {
    let source = crate::data(crate::bars([
        crate::bar([1., 2.]).with_name("Sales"),
        crate::bar([3., 4.]).with_name("Costs"),
    ]))
    .legend(crate::legend::Config::above());
    let measure = |width, available| {
        let size = Size::new(available, 150.);
        let renderer = Recorder::new(Rectangle::with_size(size));
        let mut key = crate::chart::<(), Theme, Recorder>(&source)
            .padding(4)
            .width(width)
            .height(Length::Shrink)
            .legend_only();
        let mut tree = Tree::new(&key);
        key.diff(&mut tree);
        key.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
        tree.size
    };
    let compact = measure(Length::Shrink, 600.);
    assert!(compact.width < 300., "{compact:?}");
    assert_eq!(measure(Length::Shrink, 340.), compact);
    assert_eq!(measure(Length::Fill, 600.).width, 600.);
    let narrow = measure(Length::Shrink, compact.width - 2.);
    assert!(narrow.width < compact.width && narrow.height > compact.height);
}

#[test]
fn bar_legend_keys_explain_point_colors_without_splitting_the_series() {
    let mut series = crate::bar([4., -2.])
        .with_name("Variance")
        .legend_keys([("Gain", MARKS[1].into()), ("Decline", MARKS[0].into())]);
    series.set_point_color(0, MARKS[1]);
    series.set_point_color(1, MARKS[0]);
    let data = |series| crate::data(crate::bars([series])).legend(crate::legend::Config::above());
    let source = data(series.clone());
    let plot = record(&source);
    assert_eq!(plot.plot_hits().len(), 2);
    assert!(plot.plot_hits().iter().all(|hit| hit.series() == 0));
    assert_eq!(series.name(), Some("Variance"));
    let panel = |data: &crate::Data| {
        let key = crate::chart::<(), Theme, Recorder>(data).legend_only();
        Recording::new(key.boxed(), &Theme::Light, Size::new(260., 36.))
    };
    let key = panel(&source);
    assert_eq!(runs(&key).iter().map(|r| r.text()).collect::<Vec<_>>(), [
        "Gain", "Decline"
    ]);
    assert!(plate(&key, MARKS[1]).x < plate(&key, MARKS[0]).x);
    let restored = data(series.legend_keys(std::iter::empty::<(&str, crate::Color)>()));
    assert_ne!(source.legend_key(&Theme::Light), restored.legend_key(&Theme::Light));
    assert_eq!(runs(&panel(&restored))[0].text(), "Variance");
}

#[test]
fn shared_legend_reuses_the_native_swatch_and_leaves_local_settings_intact() {
    let trace = crate::line([1., 2., 1.]).with_name("North").color(MARKS[0]);
    let data = |line| crate::data(line).legend(crate::legend::Config::below());
    let source = data(trace.clone());
    let key = source.legend_key(&Theme::Light).expect("passive key");
    assert_eq!(
        data(trace.clone().width(5.)).legend_key(&Theme::Light),
        Some(key.clone())
    );
    for other in [
        trace.clone().style(crate::LineStyle::Dashed),
        trace.clone().markers(crate::line::marker::Shape::Circle),
        trace.clone().color(MARKS[1]),
    ] {
        assert_ne!(data(other).legend_key(&Theme::Light).as_ref(), Some(&key));
    }
    let interactive = data(trace).legend(crate::legend::Config::below().interactive(true));
    assert!(interactive.legend_key(&Theme::Light).is_none());

    let chart = || crate::chart::<(), Theme, Recorder>(&source).padding(0.);
    let size = Size::new(240., 120.);
    let panel = Recording::new(chart().legend_only().boxed(), &Theme::Light, size);
    let plot = Recording::new(chart().without_legend().boxed(), &Theme::Light, size);
    let whole = Recording::new(chart().boxed(), &Theme::Light, size);
    let has_name = |drawing: &Recording| runs(drawing).iter().any(|run| run.text() == "North");
    assert!(has_name(&panel) && !has_name(&plot) && has_name(&whole));
    assert_eq!(runs(&panel).len(), 1);
    assert!(stroke_bounds(&panel, MARKS[0]).width < stroke_bounds(&plot, MARKS[0]).width);
    assert_eq!(panel.unrecorded().count(), 0);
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
        // A 7 px dot has a 2 px halo and 4 px clearance to the label.
        assert!(
            (gap - 9.5).abs() < 0.01,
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

#[test]
fn a_backdrop_joins_date_line_parts_in_one_unstroked_path() {
    use crate::geo::{GeoBounds, GeoData, GeoFeature, MapScope, ProjectionKind};
    let coast = GeoData::new(vec![GeoFeature {
        id: "land".into(),
        name: String::new(),
        polygons: vec![vec![(178., -17.), (180., -17.), (180., -16.), (178., -16.)], vec![
            (-180., -17.),
            (-179., -17.),
            (-179., -16.),
            (-180., -16.),
        ]],
        properties: Default::default(),
    }]);
    let map = crate::choropleth([crate::choropleth_entry_available("land")])
        .available_color(MARKS[0])
        .scale_legend(None)
        .backdrop();
    let scope = MapScope::Custom(GeoBounds::new(165., -22., 190., -10.));
    let rendered = record(&crate::data(map).geo(coast, scope, ProjectionKind::NaturalEarth));
    let mut paths = rendered.primitives().iter().filter_map(|p| match p {
        Primitive::Path(path)
            if matches!(path.paint(), Paint::Fill(fill)
            if fill.style() == &Style::Solid(MARKS[0]) && fill.rule() == canvas::fill::Rule::EvenOdd) =>
        {
            Some(path)
        }
        _ => None,
    });
    let land = paths.next().expect("one land feature");
    assert!(paths.next().is_none());
    assert_eq!(
        land.segments().iter().filter(|s| matches!(s, Segment::Close)).count(),
        2
    );
    assert!(land.bounds().width < 65.);
    assert!(!rendered.primitives().iter().any(|p| matches!(p, Primitive::Path(path)
        if matches!(path.paint(), Paint::Stroke(_)) && path.bounds().intersects(&land.bounds()))));
}

#[cfg(feature = "raster")]
#[test]
fn relief_wraps_through_the_date_line_below_vector_points() {
    use crate::geo::{GeoBounds, GeoData, MapScope, Place, ProjectionKind, Relief};
    use std::sync::Arc;

    // The last and first cells meet at 180°. The projection spans the
    // seam and the raster must interpolate without moving the mark.
    let shade = Relief::new(4, 1, vec![210, 128, 128, 46]).expect("valid shade");
    let map = crate::choropleth(Vec::<(String, f64)>::new())
        .land_color(Color::from_rgb8(128, 128, 128))
        .scale_legend(None)
        .backdrop()
        .relief(Arc::new(shade))
        .graticule(true)
        .places(Arc::from([
            Place::new(165., 0., "West"),
            Place::new(165., 0., "Hidden"),
        ]));
    let point = crate::bubble_map([crate::map_point(0., -180., 1.)])
        .color(MARKS[0])
        .opacity(1.);
    let scope = MapScope::Custom(GeoBounds::new(150., -20., 210., 20.));
    let data = crate::Data::from(vec![map.into(), point.into()])
        .geo(GeoData::new(Vec::new()), scope, ProjectionKind::NaturalEarth)
        .animate(false);
    let recording = record(&data);
    assert_eq!(recording.unrecorded().count(), 0);
    let (index, image) = recording
        .primitives()
        .iter()
        .enumerate()
        .find_map(|(i, p)| {
            if let Primitive::Image(image) = p {
                Some((i, image))
            } else {
                None
            }
        })
        .expect("embedded terrain");
    let width = image.width() as usize;
    let mid = (image.height() as usize / 2) * width;
    let red = |x: usize| image.rgba()[4 * (mid + x)];
    assert!(red(width / 4) < red(width / 2) && red(width / 2) < red(width * 3 / 4));
    assert!(
        recording.primitives()[index + 1..]
            .iter()
            .any(|p| matches!(p,Primitive::Path(path)
        if matches!(path.paint(),Paint::Fill(fill) if fill.style()==&Style::Solid(MARKS[0]))
        && path.bounds().contains(image.bounds().center())))
    );
    let names = runs(&recording).into_iter().map(Run::text).collect::<Vec<_>>();
    assert!(names.contains(&"West") && !names.contains(&"Hidden"));
}

#[test]
fn ranked_tiles_record_feature_codes_and_measured_limits() {
    use crate::geo::{GeoData, GeoFeature, Tiles};
    let features = ["RI", "AK", "CA", "HI"]
        .map(|id| GeoFeature {
            id: id.into(),
            name: id.to_owned(),
            polygons: Vec::new(),
            properties: Default::default(),
        })
        .into();
    let map = crate::choropleth([("CA", 55.), ("RI", 88.), ("HI", 24.), ("AK", 99.)])
        .quantiles(2)
        .selected(["CA", "HI"])
        .scale_legend(crate::legend::Config::below());
    let data = crate::data(map)
        .geo_data(GeoData::new(features))
        .geo_tiles(Tiles::us_states());
    let recording = record(&data);
    let labels: Vec<_> = runs(&recording).into_iter().map(Run::text).collect();
    for label in ["RI", "AK", "CA", "HI", "24", "55", "99"] {
        assert!(labels.contains(&label), "{label} absent from {labels:?}");
    }
    assert_eq!(recording.unrecorded().count(), 0);
}

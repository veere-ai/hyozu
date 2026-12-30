use super::*;
use crate::core::font;
use crate::line::label::{Position, Show};
use crate::line::marker::Marker;

const AIR: [i32; 13] = [
    6790, 4580, 4870, 2660, 15760, 13550, 11340, 9130, 6920, 4710, 2500, 4790, 2580,
];
const COMBINED: [i32; 13] = [
    6790, 4580, 4870, 2660, 450, -1760, -3970, -6180, -8390, -10600, -12810, -10520, -12730,
];
const NO_BACKLOG: [i32; 13] = [6790, 4580, 4870, 2660, 450, 11050, 8840, 6630, 4420, 2210, 0, 2290, 80];
const LATE: [i32; 13] = [
    7300, 5600, 6400, 4700, 3000, 1300, -400, -2100, 700, -1000, -2700, 2000, 300,
];
const BASELINE: [i32; 13] = [
    7300, 5600, 6400, 4700, 3000, 5800, 4100, 2400, 7100, 5400, 3700, 2000, 300,
];
const SIZES: [Size; 2] = [Size::new(480., 250.), Size::new(940., 320.)];

#[test]
fn zero_points_fit_the_frame_and_stay_on_their_ticks() {
    let dots = crate::xy([(0., 0.), (1., 9.)]).markers(Marker::new().size(10.));
    for (series, strip) in [(dots.clone(), false), (dots.strip(["East", "West"]).horizontal(), true)] {
        let mut data = crate::data(series.color(MARKS[0])).animate(false);
        if strip {
            data = data.x_axis_bounds(0., 9.);
        }
        let recording = record(&data);
        let plot = recording.plot_bounds()[0];
        assert!(runs(&recording).iter().any(|run| run.text() == "0"));
        let mut clip = None;
        let mut points = Vec::new();
        for primitive in recording.primitives() {
            match primitive {
                Primitive::Clip(Clip::Push(bounds)) => clip = Some(*bounds),
                Primitive::Clip(Clip::Pop) => clip = None,
                Primitive::Path(path) if matches!(path.paint(), Paint::Fill(fill) if fill.style() == &Style::Solid(MARKS[0])) =>
                {
                    let bounds = path.bounds();
                    assert!(bounds.is_within(&clip.unwrap().expand(0.01)), "{bounds:?} in {clip:?}");
                    points.push(bounds.center());
                }
                _ => {}
            }
        }
        assert_eq!(points.len(), 2);
        assert!((points[0].x - plot.x).abs() < 0.01);
        if strip {
            assert!((points[1].x - (plot.x + plot.width)).abs() < 0.01);
        } else {
            assert!((points[0].y - (plot.y + plot.height)).abs() < 0.01);
        }
    }
}

#[test]
fn line_extrema_keep_their_outlines_inside_the_clip() {
    use crate::line::marker;

    let marker = Marker::new()
        .size(8.)
        .stroke(MARKS[1])
        .stroke_width(2.)
        .show(marker::Show::MinMaxFirst);
    let series = crate::line(COMBINED).color(MARKS[0]).markers(marker);
    let chart = record(&crate::data(series).animate(false));
    let plot = chart.plot_bounds()[0];
    let mut clip = None;
    let mut dots = Vec::new();
    for primitive in chart.primitives() {
        match primitive {
            Primitive::Clip(Clip::Push(bounds)) => clip = Some(*bounds),
            Primitive::Clip(Clip::Pop) => clip = None,
            Primitive::Path(path) if matches!(path.paint(), Paint::Stroke(s) if s.style() == &Style::Solid(MARKS[1])) =>
            {
                let bounds = path.bounds();
                assert!(bounds.is_within(&clip.unwrap().expand(0.01)), "{bounds:?} in {clip:?}");
                dots.push(bounds.center());
            }
            _ => {}
        }
    }
    assert_eq!(dots.len(), 2);
    assert!((dots[0].x - plot.x).abs() < 0.01);
}

#[test]
fn uncaptained_rules_clear_only_the_selected_line_rings_without_labels() {
    use crate::line::marker;

    let ring = Marker::new()
        .size(8.)
        .color(Color::TRANSPARENT)
        .stroke(MARKS[0])
        .stroke_width(4.)
        .show(marker::Show::MinOnly);
    let draw = |marker| {
        let line = crate::line([10., 0., 0., 10.]).markers(marker);
        let floor = crate::rule(0.).width(2.).color(MARKS[1]);
        let vertical = crate::rule(1.).vertical().width(2.).color(MARKS[2]);
        let data = crate::data(vec![line.into(), floor.into(), vertical.into()])
            .y_axis_bounds(-10., 10.)
            .animate(false);
        record(&data)
    };
    let recording = draw(ring.clone());
    assert!(recording.data_label_bounds().is_empty());
    let center = reference(&recording, MARKS[0]).0.bounds().center();
    for color in [MARKS[1], MARKS[2]] {
        let segments = reference(&recording, color).0.segments();
        let [
            Segment::Move(_),
            Segment::Line(left),
            Segment::Move(right),
            Segment::Line(_),
        ] = segments
        else {
            panic!("expected one gap over the first minimum: {segments:?}");
        };
        for end in [left, right] {
            assert!((end.distance(center) - 7.).abs() < 0.01, "{end:?} around {center:?}");
        }
    }
    let hidden = draw(ring.stroke(Color::TRANSPARENT));
    assert_eq!(reference(&hidden, MARKS[1]).0.segments().len(), 2);
}

#[test]
fn ticks_meet_their_spines_with_inset_marker_centers() {
    let dots = crate::xy([(0., 0.), (9., 9.)]).markers(Marker::new().size(12.));
    let data = crate::data(dots.clone())
        .secondary([dots.into()])
        .x_axis(|axis| axis.show_line(true).with_axis_color(MARKS[0]))
        .y_axis(|axis| axis.show_line(true).with_axis_color(MARKS[1]))
        .top_axis(|axis| axis.show_line(true).with_axis_color(MARKS[2]))
        .right_axis(|axis| axis.show_line(true).with_axis_color(MARKS[3]))
        .animate(false);
    let image = record(&data);
    for (index, color) in MARKS.into_iter().enumerate() {
        let paths: Vec<_> = image
            .primitives()
            .iter()
            .filter_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                matches!(path.paint(), Paint::Stroke(stroke) if stroke.style() == &Style::Solid(color))
                    .then(|| path.bounds())
            })
            .collect();
        let [ticks, spine] = paths.as_slice() else {
            panic!("axis {index}: {paths:?}")
        };
        let gap = match index {
            0 => ticks.y - spine.y,
            1 => spine.x - (ticks.x + ticks.width),
            2 => spine.y - (ticks.y + ticks.height),
            _ => ticks.x - spine.x,
        };
        assert!(gap.abs() < 0.01, "axis {index}: {ticks:?} vs {spine:?}");
    }
}

#[test]
fn strip_circles_use_a_two_pixel_surface_outline() {
    let data = crate::data(crate::xy([(0., 5.), (0., 6.)]).strip(["A"]).color(MARKS[0])).animate(false);
    for theme in [Theme::Light, Theme::Dark] {
        let chart = crate::chart::<(), Theme, Recorder>(&data).style(crate::chart::transparent);
        let image = Recording::new(chart.boxed(), &theme, SIZES[0]);
        let surface = crate::design::Design::background_color(&theme);
        let dots = marks(&image);
        assert_eq!(dots.len(), 2);
        for (_, dot) in dots {
            assert!((dot.width - 9.).abs() < 0.01);
            assert!(image.primitives().iter().any(|primitive| {
                matches!(primitive, Primitive::Path(path)
                    if path.bounds() == dot && matches!(path.paint(), Paint::Stroke(stroke)
                        if stroke.width() == 2. && stroke.style() == &Style::Solid(surface)))
            }));
        }
    }
}

#[test]
fn a_single_extreme_gets_one_label_and_one_anchor() {
    for (show, expected) in [(Show::MinOnly, "-4 units"), (Show::MaxOnly, "7 units")] {
        let line = crate::line([1., -4., 7., -4., 7.])
            .color(MARKS[0])
            .data_labels((Position::Auto + show).format(|y| format!("{y} units")));
        let drawn = record(&crate::data(line).animate(false));
        label(&drawn, expected, |_| true);
        assert_eq!(drawn.data_label_bounds().len(), 1);
        assert_eq!(marks(&drawn).len(), 1);
    }
}

#[test]
fn line_markers_follow_visible_labels_unless_overridden() {
    use crate::line::marker::{self, Shape};

    let draw = |line| {
        record(
            &crate::data(line)
                .x_axis_bounds(0., 2.)
                .y_axis_bounds(0., 2.)
                .animate(false),
        )
    };
    let plain = crate::line([0., 1., 2.]).color(MARKS[0]);
    assert!(marks(&draw(plain.clone())).is_empty());
    let sparse = crate::line([1., 4., 0., 3.])
        .color(MARKS[0])
        .data_labels((Position::Auto + Show::LastAndMinMax).format(|v| format!("{v} units")));
    let drawn = record(&crate::data(sparse).animate(false));
    for expected in ["4 units", "0 units", "3 units"] {
        label(&drawn, expected, |_| true);
    }
    assert_eq!(marks(&drawn).len(), 3);

    let named = plain.data_labels((Position::Right + Show::LastOnly).format(|_| "Series A".into()));
    let shown = draw(named.clone());
    label(&shown, "Series A", |_| true);
    let plot = shown.plot_bounds()[0];
    let dots = marks(&shown);
    assert_eq!(dots.len(), 1);
    let (color, dot) = dots[0];
    assert_eq!(color, MARKS[0]);
    assert!(dot.center().distance(Point::new(plot.x + plot.width, plot.y)) < 0.01);
    for theme in [Theme::Light, Theme::Dark] {
        let data = crate::data(named.clone()).animate(false);
        let chart = crate::chart::<(), Theme, Recorder>(&data).style(crate::chart::transparent);
        let shown = Recording::new(chart.boxed(), &theme, SIZES[0]);
        let (_, dot) = marks(&shown)[0];
        let surface = crate::design::Design::background_color(&theme);
        assert!((dot.width - 2. - Marker::default().size).abs() < 0.01);
        assert!(shown.primitives().iter().any(|primitive| {
            matches!(primitive, Primitive::Path(path)
                if path.bounds() == dot && matches!(path.paint(), Paint::Stroke(stroke)
                    if stroke.width() == 2. && stroke.style() == &Style::Solid(surface)))
        }));
    }
    assert!(marks(&draw(named.clone().markers(None))).is_empty());
    let first = Marker::new()
        .shape(Shape::Square)
        .show(marker::Show::FirstOnly)
        .size(10.);
    let squares = marks(&draw(named.markers(first)));
    assert_eq!(squares.len(), 1);
    assert_eq!(squares[0].1.width, 10.);
    assert!(squares[0].1.center_x() < plot.center_x());

    let clustered = crate::line([(0., 1.), (0.001, 1.), (1., 1.), (2., 2.), (3., 1.)])
        .color(MARKS[0])
        .data_labels((Position::Above + Show::Any).format(|y| if y == 2. { String::new() } else { "One".into() }));
    let shown = draw(clustered);
    let dots = marks(&shown);
    assert_eq!(dots.len(), 1, "skip overlapping, blank and clipped anchors");
    assert!(dots[0].1.center().distance(shown.plot_bounds()[0].center()) < 0.01);
}

#[test]
fn side_labels_clear_the_outer_edge_of_the_marker() {
    use crate::line::marker;

    let ring = Marker::new().size(8.).stroke(MARKS[1]).stroke_width(2.);
    let middle = ring.clone().show(marker::Show::MaxOnly);
    for (side, show) in [(Position::Left, Show::FirstOnly), (Position::Right, Show::LastOnly)] {
        for (marker, distance) in [(None, 6.), (Some(middle.clone()), 6.), (Some(ring.clone()), 9.)] {
            let line = crate::line([2., 4., 3.])
                .markers(marker)
                .data_labels((side + show).format(|_| "Reading".into()));
            let recording = record(&crate::data(line).animate(false));
            let plot = recording.plot_bounds()[0];
            let text = recording.data_label_bounds()[0];
            let (_, clip) = label(&recording, "Reading", |_| true);
            assert!(text.is_within(&clip.expand(0.01)));
            let offset = if side == Position::Left {
                plot.x - (text.x + text.width)
            } else {
                text.x - (plot.x + plot.width)
            };
            assert!((offset - distance).abs() < 0.01, "{side:?}: {offset} px from the point");
        }
    }
}

#[test]
fn label_markers_replace_only_visible_selected_samples() {
    use crate::line::marker;

    let line = crate::line([4., 6., 3., 8.])
        .data_labels((Position::Above + Show::Any).format(|y| if y == 4. { String::new() } else { format!("{y} kg") }))
        .markers(Marker::new().size(6.).color(MARKS[0]));
    let accent = Marker::new()
        .size(18.)
        .stroke(MARKS[2])
        .stroke_width(4.)
        .color(MARKS[1]);
    let draw = |series| record(&crate::data(series).animate(false));
    let recording = draw(
        line.clone()
            .label_markers(accent.clone().show(marker::Show::FirstAndLast)),
    );
    let dots = marks(&recording);
    assert_eq!(dots.len(), 4);
    assert!(dots[..3].iter().all(|(color, _)| *color == MARKS[0]));
    let (color, dot) = dots[3];
    assert_eq!(color, MARKS[1]);
    label(&recording, "8 kg", |_| true);
    let bounds = recording.data_label_bounds()[2];
    assert!(bounds.y + bounds.height <= dot.y - 2.);
    assert!((dot.center_x() - recording.plot_bounds()[0].x - recording.plot_bounds()[0].width).abs() < 0.01);

    let single = line.clone().markers(None).label_markers(accent.clone());
    let clipped = record(&crate::data(single).x_axis_bounds(0., 2.).animate(false));
    assert_eq!(marks(&clipped).len(), 2);
    assert_eq!(
        marks(&draw(line.clone().label_markers(accent).label_markers(None))),
        marks(&draw(line))
    );
}

#[test]
fn sparse_xy_labels_the_selected_point_below_its_marker() {
    let dots: Vec<_> = (0..=40)
        .map(|i| (i as f64, if i == 10 { 30000. } else { f64::NAN }))
        .collect();
    let fill = MARKS[0].scale_alpha(0.1);
    let label_style = (Position::Below + Show::Any)
        .format(|y| {
            assert_eq!(y, 30000.);
            "$30,000".to_owned()
        })
        .size(13.)
        .weight(font::Weight::Semibold)
        .fill(fill);
    let selected = crate::xy(dots)
        .color(MARKS[0])
        .markers(Marker::new().size(12.))
        .data_labels(label_style);
    let data = crate::Data::from(vec![crate::line([(0., 20000.), (40., 60000.)]).into(), selected.into()])
        .y_axis_bounds(0., 70000.)
        .animate(false);
    for size in SIZES {
        let recording = record_at(&data, size);
        let labels = plate(&recording, fill);
        let markers = marks(&recording);
        assert_eq!(markers.len(), 1);
        let (_, marker) = markers[0];
        assert!(labels.y > marker.y + marker.height);
        assert!(
            (labels.x..=labels.x + labels.width).contains(&marker.center_x()),
            "{labels:?} below {marker:?}"
        );
        label(&recording, "$30,000", |_| true);
    }
}

fn labelled(values: [i32; 13], color: Color) -> crate::Line {
    let label = (Position::Right + Show::LastOnly)
        .format(|value| {
            let count = value as i32;
            if count.abs() < 1000 {
                count.to_string()
            } else {
                format!("{},{:03}", count / 1000, count.abs() % 1000)
            }
        })
        .size(12.)
        .weight(font::Weight::Semibold)
        .fill(color.scale_alpha(0.1));
    crate::line(values).color(color).width(3.).data_labels(label)
}

/// Inspect the text in its actual renderer clip, including the source
/// cluster of every glyph. Equal readings must remain distinguishable.
fn label<'a>(recording: &'a Recording, expected: &str, matches: impl Fn(&Run) -> bool) -> (&'a Run, Rectangle) {
    let mut clip = None;
    let mut found = None;
    for primitive in recording.primitives() {
        match primitive {
            Primitive::Clip(Clip::Push(bounds)) => clip = Some(*bounds),
            Primitive::Clip(Clip::Pop) => clip = None,
            Primitive::Text(run) if run.text() == expected && matches(run) => {
                let text: String = run.glyphs().iter().map(|glyph| run.cluster(glyph)).collect();
                assert_eq!(text, expected);
                let bounds = clip.expect("each text run has a clip");
                assert!(run.glyphs().iter().all(|glyph| bounds.contains(glyph.origin())));
                assert!(found.replace((run, bounds)).is_none(), "duplicate label {expected}");
            }
            _ => {}
        }
    }
    found.unwrap_or_else(|| panic!("missing label {expected}"))
}

fn endpoint(recording: &Recording, color: Color, value: &str) -> Rectangle {
    use crate::Design;

    let fill = color.scale_alpha(0.1);
    let bounds = plate(recording, fill);
    let (run, clip) = label(recording, value, |run| {
        run.glyphs()
            .iter()
            .any(|glyph| bounds.expand(0.5).contains(glyph.origin()))
    });
    let surface = Theme::Light.background_color().mix(color, fill.a);
    let ink = surface.mix(run.color(), run.color().a);
    assert!(
        ink.relative_contrast(surface) >= 4.5,
        "{value} must be readable on its plate"
    );
    if color.relative_contrast(surface) >= 4.5 {
        assert_eq!(run.color(), color, "readable series ink stays unchanged");
    }
    let line = stroke_bounds(recording, color);
    assert!(bounds.x > line.x + line.width, "{value} must stay right of {line:?}");
    assert!(bounds.is_within(&clip.expand(0.01)), "{value} clipped at {clip:?}");
    assert!(
        run.glyphs()
            .iter()
            .all(|glyph| bounds.expand(0.5).contains(glyph.origin()))
    );
    bounds
}

#[test]
fn the_reference_stays_out_of_the_last_value_at_the_inventory_floor() {
    let air = labelled(AIR, MARKS[0]).with_name("Air offer");
    let data = crate::Data::from(vec![
        air.clone().into(),
        labelled(COMBINED, MARKS[2]).with_name("Combined (no air)").into(),
        crate::line(NO_BACKLOG).width(1.5).with_name("No backlog").into(),
        crate::line(LATE)
            .width(1.5)
            .style(crate::LineStyle::Dashed)
            .with_name("Late only")
            .into(),
        crate::line(BASELINE)
            .width(1.5)
            .style(crate::LineStyle::Dashed)
            .with_name("Baseline")
            .into(),
        crate::rule(2500.).color(MARKS[3]).label("Floor 2,500").into(),
    ])
    .animate(false)
    .legend(crate::legend::Config::below());
    let mut without_dot = data.clone();
    without_dot.primary.marks[0] = air.markers(None).into();
    for size in SIZES {
        let plain = record_at(&without_dot, size);
        let floor = stroke_bounds(&plain, MARKS[3]);
        let line = stroke_bounds(&plain, MARKS[0]);
        assert!(
            (floor.x - line.x).abs() < 0.01 && (floor.width - line.width).abs() < 0.01,
            "without a marker the rule spans the data at {size:?}: {floor:?} vs {line:?}"
        );
        let recording = record_at(&data, size);
        let air = endpoint(&recording, MARKS[0], "2,580");
        let combined = endpoint(&recording, MARKS[2], "-12,730");
        let floor = stroke_bounds(&recording, MARKS[3]);
        let line = stroke_bounds(&recording, MARKS[0]);
        let (caption, _) = label(&recording, "Floor 2,500", |run| run.color() == MARKS[3]);
        assert!(air.y + air.height <= combined.y);
        assert!(
            air.y < floor.y && floor.y < air.y + air.height,
            "the endpoint is near the floor"
        );
        // The automatic endpoint dot adds a 1 px outer halo and a 1 px gap.
        let (_, dot) = marks(&recording)
            .into_iter()
            .find(|(ink, _)| *ink == MARKS[0])
            .expect("air marker");
        assert!((floor.x - line.x).abs() < 0.01);
        assert!(
            (floor.x + floor.width - (dot.x - 2.)).abs() < 0.01,
            "{floor:?} vs {dot:?}"
        );
        assert!(
            caption.glyphs().iter().all(|glyph| glyph.origin().x < air.x),
            "the caption stays on the data side of the inset"
        );
    }
}

#[test]
fn close_and_equal_last_values_keep_separate_labels_on_the_requested_side() {
    for (other, text) in [(NO_BACKLOG, "80"), (LATE, "300")] {
        for size in SIZES {
            for ceiling in [12000., 20000.] {
                let data = crate::Data::from(vec![
                    labelled(BASELINE, MARKS[0]).into(),
                    labelled(other, MARKS[2]).into(),
                ])
                .y_axis_bounds(-15000., ceiling);
                let recording = record_at(&data, size);
                let first = endpoint(&recording, MARKS[0], "300");
                let second = endpoint(&recording, MARKS[2], text);
                assert!(
                    !first.intersects(&second),
                    "colliding readings at {size:?}: {first:?} and {second:?}"
                );
            }
        }
    }
}

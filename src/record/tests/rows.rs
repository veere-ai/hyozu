use crate::axis::tick;
use crate::core::{Rectangle, font};
use crate::line::marker::Marker;
use crate::record::{Primitive, Recorder};
use crate::{Data, axis, text};

use super::{MARKS, Recording, Run, Size, marks, record_at, runs};

fn chart() -> Data {
    let series =
        crate::line([(0., 3.), (2.25, 8.), (6.5, 6.), (10., 5.)]).markers(Marker::new().size(10.).color(MARKS[1]));
    crate::data(series)
        .animate(false)
        .x_axis(|axis| {
            axis.with_kind(axis::Kind::Scalar)
                .with_bounds(0., 10.)
                .with_ticks(axis::Ticks {
                    frequency: tick::Frequency::Interval(5.),
                    ..axis::Ticks::default()
                })
                .labels(|v: f64| format!("Day {v}"))
                .title("Elapsed days")
        })
        .y_axis_bounds(0., 10.)
}

fn readings() -> Vec<axis::Row> {
    vec![
        axis::Row::new(vec![
            (10., "$5.00".into()),
            (2.25, "$8.00".into()),
            (0., "$3.00".into()),
            (6.5, "$6.00".into()),
        ])
        .heading("Actual revenue")
        .with_text(text::Style::new().size(18.).weight(font::Weight::Bold))
        .with_color(MARKS[2]),
        axis::Row::new(vec![
            (0., "300".into()),
            (2.25, String::new()),
            (6.5, "600".into()),
            (10., "500".into()),
        ])
        .heading("Units"),
    ]
}

fn run<'a>(recording: &'a Recording, value: &str) -> &'a Run {
    runs(recording)
        .into_iter()
        .find(|run| run.text() == value)
        .unwrap_or_else(|| panic!("missing {value}"))
}

/// Every reading ends with two zeros. Their measured separation gives
/// the last glyph's advance directly from the recorded baseline.
fn span(run: &Run) -> (f32, f32) {
    assert!(run.text().ends_with("00"));
    let glyphs = run.glyphs();
    let last = glyphs[glyphs.len() - 1].origin().x;
    let advance = last - glyphs[glyphs.len() - 2].origin().x;
    (glyphs[0].origin().x, last + advance)
}

#[test]
fn exact_readings_center_on_the_painted_markers_between_ticks_and_title() {
    for order in [axis::Order::Forward, axis::Order::Reverse] {
        let data = chart().x_axis(|axis| axis.with_order(order).data_rows(readings()));
        for size in [Size::new(1080., 275.), Size::new(480., 480.)] {
            let recording = record_at(&data, size);
            assert!(!recording.data_rows_overflow());
            assert_eq!(recording.unrecorded().count(), 0);
            let dots = marks(&recording);
            assert_eq!(dots.len(), 4);
            let amounts = ["$3.00", "$8.00", "$6.00", "$5.00"];
            let counts = [Some("300"), None, Some("600"), Some("500")];
            let heading = run(&recording, "Actual revenue");
            let units = run(&recording, "Units");
            let first = heading.glyphs()[0].origin();
            let second = units.glyphs()[0].origin();
            assert!(first.x >= 0. && first.x < second.x);
            assert!(run(&recording, "Day 5").glyphs()[0].origin().y < first.y);
            assert!(first.y < second.y && second.y < run(&recording, "Elapsed days").glyphs()[0].origin().y);
            for ((_, dot), (amount, count)) in dots.iter().zip(amounts.into_iter().zip(counts)) {
                let money = run(&recording, amount);
                assert_eq!(money.color(), MARKS[2]);
                assert_eq!(money.size(), 18.);
                assert_eq!(money.face().weight(), 700);
                assert_eq!(money.glyphs()[0].origin().y, first.y);
                for reading in [Some(money), count.map(|v| run(&recording, v))].into_iter().flatten() {
                    let (left, right) = span(reading);
                    assert!(left > heading.glyphs().last().unwrap().origin().x && right <= size.width);
                    assert!(
                        ((left + right) / 2. - dot.center().x).abs() < 1.,
                        "{reading:?} at {dot:?}"
                    );
                }
            }
            assert_eq!(run(&recording, "600").glyphs()[0].origin().y, second.y);
            let axis = recording
                .numeric_axes()
                .iter()
                .find(|a| a.orientation() == axis::Orientation::Bottom)
                .unwrap();
            assert!(axis.labels().iter().map(|(x, _)| *x).eq([0., 5., 10.]));
        }
    }
}

fn withheld(rows: Vec<axis::Row>, size: Size) {
    let plain = record_at(&chart(), size);
    let recording = record_at(&chart().x_axis(|axis| axis.data_rows(rows)), size);
    assert!(!plain.data_rows_overflow());
    assert!(recording.data_rows_overflow());
    assert_eq!(recording.plot_bounds(), plain.plot_bounds());
    assert_eq!(marks(&recording), marks(&plain));
    assert_eq!(marks(&recording).len(), 4);
    assert!(
        runs(&recording)
            .iter()
            .map(|run| run.text())
            .eq(runs(&plain).iter().map(|run| run.text()))
    );
}

#[test]
fn narrow_short_or_crowded_charts_recover_the_full_plot_and_report_the_whole_group() {
    withheld(readings(), Size::new(140., 275.));
    withheld(readings(), Size::new(1080., 80.));
    let dense = (0..1000).map(|i| (i as f64 / 100., format!("{i}.00"))).collect();
    withheld(vec![axis::Row::new(dense)], Size::new(1080., 275.));
    let mut rows = readings();
    rows[1] = axis::Row::new(vec![(6.5, "600".into()), (6.51, "610".into())]);
    withheld(rows, Size::new(1080., 275.));
    let mut rows = readings();
    rows[1] = axis::Row::new(vec![(0., String::new()), (-0., "500".into())]);
    withheld(rows, Size::new(1080., 275.));
}

#[test]
fn a_shortened_plot_must_still_fit_the_authored_vertical_ticks() {
    let data = chart().y_axis(|axis| {
        axis.with_label_size(13.).with_ticks(axis::Ticks {
            frequency: tick::Frequency::Interval(1.),
            ..axis::Ticks::default()
        })
    });
    let size = Size::new(1080., 275.);
    let reference = record_at(&data, size);
    let with_rows = data.x_axis(|axis| axis.data_rows(readings()));
    let short = record_at(&with_rows, size);
    assert!(short.data_rows_overflow());
    assert_eq!(short.plot_bounds(), reference.plot_bounds());
    let tall = record_at(&with_rows, Size::new(1080., 400.));
    assert!(!tall.data_rows_overflow());
    for recording in [&reference, &short, &tall] {
        let vertical = recording
            .numeric_axes()
            .iter()
            .find(|a| a.orientation() == axis::Orientation::Left)
            .unwrap();
        assert_eq!(vertical.labels().len(), 11);
    }
}

#[test]
fn headings_and_overflow_are_independent_of_tick_visibility() {
    let size = Size::new(480., 260.);
    let shown = chart().x_axis(|axis| axis.none().data_rows(readings()));
    let recording = record_at(&shown, size);
    assert!(!recording.data_rows_overflow());
    assert_eq!(run(&recording, "$6.00").size(), 18.);
    let mut rows = readings();
    rows[1] = axis::Row::new(vec![(0., "300".into())]).heading("Unabridged heading ".repeat(12));
    let missing = record_at(&shown.x_axis(|axis| axis.data_rows(rows)), size);
    assert!(missing.data_rows_overflow());
    assert!(!runs(&missing).iter().any(|run| run.text() == "$6.00"));
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    rows: Vec<String>,
    plot: Rectangle,
    overflow: bool,
    points: usize,
}

/// Keep one live widget tree through the legend clicks. The row color
/// distinguishes the readings from ordinary tick labels and legend text.
fn toggle(data: &Data, entries: &[usize]) -> Vec<Snapshot> {
    use crate::chart::legend;
    use crate::core::widget::Tree;
    use crate::core::{Event, Layout, Point, Shell, Theme, Widget, layout, mouse, renderer, shell, window};

    type Paragraph = <Recorder as crate::core::text::Renderer>::Paragraph;
    let size = Size::new(720., 300.);
    let viewport = Rectangle::with_size(size);
    let limits = layout::Limits::new(Size::ZERO, size);
    let mut chart = crate::chart::<(), Theme, Recorder>(data);
    let mut tree = Tree::new(&chart);
    chart.diff(&mut tree);
    let mut frames = Vec::new();
    let clicks = std::iter::once(None).chain(entries.iter().copied().map(Some));
    for click in clicks {
        let mut renderer = Recorder::new(viewport);
        if let Some(index) = click {
            let layout = Layout::new(tree.size);
            let (scene, content) = layout.iter(&tree.children).next().unwrap();
            let (key, state) = scene.iter(&content.children).nth(1).unwrap();
            let rect = state.state.downcast_ref::<legend::State<Paragraph>>().entry_rects[index].unwrap();
            let position = rect.center() + (key.bounds().position() - Point::ORIGIN);
            let mut bus = shell::Bus::new();
            let mut shell = Shell::new(&window::Headless, shell::Waker::noop(), &mut bus);
            chart.update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                layout,
                mouse::Cursor::Available(position),
                &renderer,
                &mut shell,
                &viewport,
            );
            assert!(shell.is_event_captured());
        }
        chart.layout(&mut tree, &renderer, &limits);
        chart.draw(
            &tree,
            &mut renderer,
            &Theme::Light,
            &renderer::Style::default(),
            Layout::new(tree.size),
            mouse::Cursor::Unavailable,
            &viewport,
        );
        let (primitives, _, plots) = renderer.finish();
        let rows = primitives
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Text(run) if run.color() == MARKS[2] => Some(run.text().to_owned()),
                _ => None,
            })
            .collect();
        frames.push(Snapshot {
            rows,
            plot: plots.bounds[0],
            overflow: plots.data_rows_overflow,
            points: plots.hits.len(),
        });
    }
    frames
}

fn comparison(middle: &str) -> Data {
    let active = crate::line([(0., 3.), (2., 4.), (6., 8.), (10., 5.)]).with_name("Active");
    let other = crate::line([(-0., 7.), (2., f64::NAN), (6., 11.), (10., 7.)]).with_name("Other");
    let row = axis::Row::new(vec![
        (0., "Start".into()),
        (2., middle.into()),
        (6., "Peak".into()),
        (10., "End".into()),
    ])
    .heading("Visit")
    .with_color(MARKS[2]);
    Data::from(vec![active.into(), other.into(), crate::rule(5.).into()])
        .x_axis(|axis| {
            axis.with_kind(axis::Kind::Scalar)
                .with_bounds(0., 10.)
                .data_rows(vec![row])
        })
        .y_axis_bounds(0., 10.)
        .legend(crate::legend::Config::below().interactive(true))
        .animate(false)
}

#[test]
fn legend_keeps_shared_readings_skips_gaps_and_reclaims_space_when_all_lines_hide() {
    let frames = toggle(&comparison("Middle"), &[0, 1, 0, 1]);
    assert_eq!(frames[0].rows, ["Visit", "Start", "Middle", "Peak", "End"]);
    assert_eq!(frames[1].points, 2);
    assert_eq!(frames[1].rows, ["Visit", "Start", "End"]);
    let plain = comparison("Middle").x_axis(|axis| axis.data_rows(Vec::new()));
    assert_eq!(frames[2], toggle(&plain, &[0, 1])[2]);
    assert!(frames[2].plot.height > frames[1].plot.height);
    assert_eq!(frames[3].rows, frames[0].rows);
    assert_eq!(frames[4], frames[0]);
    assert!(frames.iter().all(|frame| !frame.overflow));
}

#[test]
fn hidden_observations_take_no_width_and_indexed_rows_stay_independent() {
    let frames = toggle(&comparison(&"W".repeat(200)), &[0, 0]);
    assert!(frames[0].overflow);
    assert!(!frames[1].overflow);
    assert_eq!(frames[1].rows, ["Visit", "Start", "End"]);
    assert_eq!(frames[2], frames[0]);

    let indexed = comparison("Middle").x_axis(|axis| axis.with_kind(axis::Kind::Index));
    let frames = toggle(&indexed, &[0, 1]);
    assert_eq!(frames[0].rows, ["Visit", "Start", "Middle", "Peak", "End"]);
    assert_eq!(frames[1].rows, frames[0].rows);
    assert_eq!(frames[2].rows, frames[0].rows);
}

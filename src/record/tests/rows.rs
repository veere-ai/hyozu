use crate::axis::tick;
use crate::core::font;
use crate::line::marker::Marker;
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

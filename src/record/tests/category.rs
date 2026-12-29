use super::{MARKS, Point, Recording, Size, marks, record_at, runs};
use crate::axis::label::Overflow;

const NAMES: [&str; 4] = ["EMEA pending renewals", "EMEA other business", "East", "West"];

fn bars() -> crate::Data {
    let series = crate::bar([3., 5., 2., 4.]).with_name("Budget").with_color(MARKS[0]);
    crate::data(crate::bars([series]).horizontal()).y_axis_labels(NAMES)
}

fn line(recording: &Recording, text: &str) -> Point {
    runs(recording)
        .into_iter()
        .find(|run| run.text().trim() == text)
        .unwrap_or_else(|| {
            panic!(
                "missing {text}: {:?}",
                runs(recording).iter().map(|run| run.text()).collect::<Vec<_>>()
            )
        })
        .glyphs()[0]
        .origin()
}

#[test]
fn wrapped_categories_return_space_to_the_bars_and_record_aligned_lines() {
    let size = Size::new(380., 280.);
    let plain = record_at(&bars(), size);
    let data = bars().y_axis(|axis| axis.label_overflow(Overflow::Wrap));
    let wrapped = record_at(&data, size);

    assert!(runs(&plain).iter().any(|run| run.text() == NAMES[0]));
    assert!(marks(&wrapped)[0].1.width > marks(&plain)[0].1.width);
    let first = line(&wrapped, "EMEA pending");
    let last = line(&wrapped, "renewals");
    assert!(first.x < last.x && first.y < last.y);
    assert!(line(&wrapped, "business").y < first.y);
    assert_eq!(wrapped.unrecorded().count(), 0);
}

#[test]
fn shorter_rows_restore_the_full_single_line_gutter_after_legend_layout() {
    // After padding and the horizontal axis, each row has about 35 px.
    // A legend takes another 18 px, leaving less than two lines per row.
    let size = Size::new(380., 190.);
    let wrap = bars().y_axis(|axis| axis.label_overflow(Overflow::Wrap));
    let tall = record_at(&wrap, size);
    let short = record_at(&wrap.legend(crate::legend::Config::above()), size);
    assert!(line(&tall, "EMEA pending").y < line(&tall, "renewals").y);
    assert!(line(&short, NAMES[0]).x >= 0.);
    assert!(marks(&short)[0].1.x > marks(&tall)[0].1.x);
}

#[test]
fn right_categories_wrap_flush_to_the_plot() {
    let data = crate::data(crate::bars([1., 2., 3., 4.]).horizontal())
        .secondary([crate::bars([3., 5., 2., 4.]).horizontal().into()])
        .right_axis(|axis| axis.labels(NAMES).label_overflow(Overflow::Wrap));
    let recording = record_at(&data, Size::new(380., 280.));
    assert_eq!(line(&recording, "EMEA pending").x, line(&recording, "renewals").x);
}

#[test]
fn strip_subtitles_follow_categories_when_the_axes_swap() {
    let samples = crate::xy([(0., 3.), (1., 2.), (1., 5.)])
        .strip(["West", "East"])
        .strip_subtitles([None, Some("2 sites".into())]);
    for series in [samples.clone(), samples.horizontal()] {
        let horizontal = series.is_horizontal_strip();
        let recording = record_at(&crate::data(series), Size::new(480., 320.));
        let [strip] = recording.strips() else {
            panic!("one strip series")
        };
        let plot = recording.plot_bounds()[strip.plot()];
        let span = if horizontal { plot.height } else { plot.width };
        assert!((strip.band() * 2. - span).abs() < 0.01);
        let dots = strip.dots();
        assert!(dots.iter().map(|(category, _)| *category).eq([0, 1, 1]));
        assert!(dots.iter().all(|(_, bounds)| bounds.width > 0. && bounds.height > 0.));
        let text = runs(&recording);
        let primary = text.iter().find(|run| run.text() == "East").expect("category");
        let detail = text.iter().find(|run| run.text() == "2 sites").expect("subtitle");
        assert!(detail.size() < primary.size());
        assert_ne!(detail.color(), primary.color());
        let east = line(&recording, "East");
        let sub = line(&recording, "2 sites");
        assert!(east.y < sub.y && sub.y < east.y + 24.);
        let west = line(&recording, "West");
        if horizontal {
            assert!(west.y < east.y && sub.x < east.x);
        } else {
            assert!(west.x < sub.x && sub.x < east.x);
        }
    }
}

#[test]
fn spread_strip_summaries_fit_past_crowded_ticks() {
    let samples = [(0., 12.), (1., 12.5)].into_iter().flat_map(|(category, median)| {
        [-1., 0., 1.]
            .into_iter()
            .flat_map(move |delta| [(category, median + delta); 7])
    });
    let series = crate::xy(samples.collect::<Vec<_>>())
        .strip(["Top", "Middle"])
        .strip_spread(true)
        .strip_summaries([Some((12., "12.0 g".into())), Some((12.5, "12.5 g".into()))]);
    for mark in [series.clone(), series.horizontal()] {
        let horizontal = mark.is_horizontal_strip();
        let data = crate::data(mark).animate(false);
        let (data, size) = if horizontal {
            (data.x_axis_bounds(0., 22.), Size::new(300., 300.))
        } else {
            (data.y_axis_bounds(0., 22.), Size::new(420., 280.))
        };
        let recording = record_at(&data, size);
        let strip = &recording.strips()[0];
        let plot = recording.plot_bounds()[strip.plot()];
        for value in ["12.0 g", "12.5 g"] {
            let anchor = line(&recording, value);
            assert!(plot.contains(anchor));
        }
        assert_eq!(recording.data_label_bounds().len(), 2);
        for label in recording.data_label_bounds() {
            assert!(strip.dots().iter().all(|(_, dot)| !label.intersects(dot)));
        }
    }
}

#[test]
fn crowded_categories_shed_only_the_secondary_lines() {
    use crate::core::font::Weight;

    let chart = bars().y_axis(|axis| {
        axis.with_label_weight(Weight::Bold)
            .label_subtitles([Some("1 site".into()), None, Some("2 sites".into())])
    });
    let large = record_at(&chart, Size::new(460., 320.));
    assert!(line(&large, "East").y < line(&large, "2 sites").y);
    let [axis] = large.category_axes() else {
        panic!("one category guide")
    };
    assert_eq!(axis.orientation(), crate::Orientation::Left);
    assert_eq!(axis.labels(), NAMES);
    assert_eq!(axis.primary().0, Weight::Bold);
    assert_eq!(axis.subtitle().expect("visible subtitle").0, Weight::Normal);
    let small = record_at(&chart, Size::new(460., 140.));
    let plain = record_at(
        &bars().y_axis(|axis| axis.with_label_weight(Weight::Bold)),
        Size::new(460., 140.),
    );
    assert!(small.category_axes()[0].subtitle().is_none());
    assert!(runs(&small).iter().all(|run| !run.text().contains("site")));
    assert_eq!(marks(&small), marks(&plain));
    assert_eq!(line(&small, "East"), line(&plain, "East"));
    assert!(
        record_at(&chart.y_axis(|axis| axis.show_labels(false)), large.size())
            .category_axes()
            .is_empty()
    );
}

#[test]
fn numeric_ticks_ignore_word_wrapping() {
    let data = super::bars([3., 5., 2., 4.]).y_axis_labels(|value| format!("Projected total {value}"));
    let size = Size::new(380., 280.);
    let plain = record_at(&data, size);
    let wrapped = record_at(&data.y_axis(|axis| axis.label_overflow(Overflow::Wrap)), size);
    assert_eq!(marks(&plain), marks(&wrapped));
}

#[test]
fn distributions_label_groups_in_entry_order_on_either_axis() {
    let values = [120., 180., 220., 230.];
    let boxes = crate::boxplot([
        crate::entry_from_data(&values).with_name("Sunflower"),
        crate::entry_from_data(&values),
        crate::entry_from_data(&values).with_name("Casein"),
    ]);
    let violins = crate::violin([
        crate::violin_from_data(&values).with_name("Sunflower"),
        crate::violin_from_data(&values),
        crate::violin_from_data(&values).with_name("Casein"),
    ]);
    let size = Size::new(480., 320.);
    for mark in [crate::Mark::from(boxes.clone()), violins.clone().into()] {
        let data = crate::data(vec![mark]);
        let vertical = record_at(&data, size);
        assert!(line(&vertical, "Sunflower").x < line(&vertical, "1").x);
        assert!(line(&vertical, "1").x < line(&vertical, "Casein").x);
        let explicit = record_at(&data.x_axis_labels(["A", "B", "C"]), size);
        assert!(line(&explicit, "A").x < line(&explicit, "C").x);
        assert!(runs(&explicit).iter().all(|run| run.text() != "Sunflower"));
    }
    for mark in [crate::Mark::from(boxes.horizontal()), violins.horizontal().into()] {
        let horizontal = record_at(&crate::data(mark), size);
        assert_ne!(line(&horizontal, "Sunflower").y, line(&horizontal, "Casein").y);
    }
}

#[test]
fn strip_median_at_the_scale_edge_survives_a_stack_of_zeroes() {
    let values = [
        0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 1., 1., 1., 1., 1.3, 3., 3.8, 6.7,
    ];
    let data = crate::data(
        crate::xy(values.map(|v| (1., v)))
            .strip(["Lower", "Middle", "Upper"])
            .strip_summaries([None, Some((0., "0.0".into())), None])
            .horizontal(),
    )
    .x_axis_bounds(0., 35.);
    let view = record_at(&data, Size::new(640., 332.));
    let strip = &view.strips()[0];
    let plot = view.plot_bounds()[strip.plot()];
    assert!(plot.contains(line(&view, "0.0")));
    let [caption] = view.data_label_bounds() else {
        panic!("expected a single median caption");
    };
    assert!(strip.dots().iter().all(|(_, dot)| !caption.intersects(dot)));
}

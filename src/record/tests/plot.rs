use super::{MARKS, Size, marks, record, record_at, runs};
use crate::legend::Config;

#[test]
fn numeric_axes_keep_the_drawn_values_and_exclude_category_or_hidden_labels() {
    use crate::Orientation;

    let data = crate::data(crate::bars([2., 8., 12.5]).horizontal())
        .y_axis_labels(["Low", "Medium", "High"])
        .x_axis_bounds(0., 12.5)
        .x_axis(|axis| axis.labels(|x: f64| format!("{x:.2} kg")));
    let recording = record(&data);
    let [axis] = recording.numeric_axes() else {
        panic!("one numeric guide")
    };
    assert_eq!(axis.orientation(), Orientation::Bottom);
    assert_eq!(axis.labels()[1], (2.5, "2.50 kg".to_owned()));
    for (_, label) in axis.labels() {
        assert!(runs(&recording).iter().any(|run| run.text() == label));
    }
    assert!(
        record(&data.x_axis(|axis| axis.show_labels(false)))
            .numeric_axes()
            .is_empty()
    );
}

#[test]
fn aligned_horizontal_ticks_keep_the_outer_label_inside_the_chart() {
    use crate::axis::{Labels, TextAlign};

    let size = Size::new(340., 200.);
    for (align, reversed, expected) in [
        (TextAlign::Left, false, "10.00 Hz"),
        (TextAlign::Right, false, "0.00 Hz"),
        (TextAlign::Left, true, "0.00 Hz"),
        (TextAlign::Right, true, "10.00 Hz"),
    ] {
        let labels = Labels::new().with_format(|x| format!("{x:.2} Hz")).with_align(align);
        let data = crate::data(crate::bars([3., 7.]).horizontal())
            .y_axis(|axis| axis.show_labels(false).show_ticks(false))
            .x_axis_bounds(0., 10.)
            .x_axis(|axis| {
                let axis = axis.labels(labels);
                if reversed { axis.reverse() } else { axis }
            });
        let recording = record_at(&data, size);
        let text = runs(&recording);
        let edge = text.iter().find(|run| run.text() == expected).expect("outer tick");
        for glyph in edge.glyphs() {
            let x = glyph.origin().x;
            assert!((0.0..size.width).contains(&x), "{expected} glyph outside at {x}");
        }
    }
}

#[test]
fn signed_bars_and_legend_use_the_resized_data_rectangle() {
    let mut change = crate::bar([40., 20., 10., 5., -5., -10.]).with_name("Change");
    for i in 0..6 {
        change.set_point_color(i, if i < 4 { MARKS[1] } else { MARKS[0] });
    }
    let data = crate::data(crate::bars([change]).horizontal())
        .x_axis_bounds(-10., 40.)
        .y_axis(|axis| axis.reverse())
        .legend(Config::below());
    for size in [Size::new(360., 220.), Size::new(610., 328.)] {
        let recording = record_at(&data, size);
        let &[plot] = recording.plot_bounds() else {
            panic!("single plot")
        };
        let hits = recording.plot_hits();
        assert_eq!(hits.len(), 6);
        assert_eq!(recording.data_label_bounds().len(), 6);
        assert!(runs(&recording).iter().any(|run| run.text() == "Change"));
        let painted = marks(&recording);
        assert_eq!(painted.len(), hits.len());
        for (i, (hit, (_, drawn))) in hits.iter().zip(painted).enumerate() {
            assert_eq!((hit.plot(), hit.mark(), hit.series(), hit.index()), (0, 0, 0, i));
            assert!(drawn.is_within(&hit.bounds().expand(0.01)));
            assert!(hit.bounds().is_within(&drawn.expand(0.01)));
        }
        let high = hits[0].bounds();
        let low = hits[5].bounds();
        assert!(high.y < low.y);
        assert!((low.x - plot.x).abs() < 0.01);
        assert!((high.width + low.width - plot.width).abs() < 0.01);
        assert!((low.width - plot.width / 5.).abs() < 0.01);
    }
}

#[test]
fn signed_stacks_grow_apart_from_zero_in_both_directions() {
    // Changes in costs and operating profit add to zero for one hotel and -20k for the other.
    for horizontal in [false, true] {
        let mut costs = crate::bar([5000., -10000.]);
        let mut profits = crate::bar([-5000., -10000.]);
        for i in 0..2 {
            costs.set_point_color(i, MARKS[i]);
            profits.set_point_color(i, MARKS[i + 2]);
        }
        let bars = crate::bars([costs, profits]).stacked();
        let data = crate::data(if horizontal { bars.horizontal() } else { bars });
        let bounds = data.primary_bounds();
        let recording = record(&data);
        let [cost, loss, profit, more_loss] = recording.plot_hits() else {
            panic!("both components must remain visible for both hotels")
        };
        let painted = marks(&recording);
        assert_eq!(painted.len(), 4);
        for ((_, rect), hit) in painted.iter().zip(recording.plot_hits()) {
            assert!(rect.is_within(&hit.bounds().expand(0.01)));
            assert!(hit.bounds().is_within(&rect.expand(0.01)));
        }
        let span = |hit: &crate::record::Hit| {
            let r = hit.bounds();
            if horizontal {
                (r.x, r.x + r.width)
            } else {
                (-r.y - r.height, -r.y)
            }
        };
        let (zero, high) = span(cost);
        let unit = high - zero;
        for (hit, lo, hi) in [(profit, -1., 0.), (loss, -2., 0.), (more_loss, -4., -2.)] {
            let (start, end) = span(hit);
            assert!((start - (zero + lo * unit)).abs() < 0.01);
            assert!((end - (zero + hi * unit)).abs() < 0.01);
        }
        let range = if horizontal {
            (bounds.x_min, bounds.x_max)
        } else {
            (bounds.y_min, bounds.y_max)
        };
        assert_eq!(range, (-20000., 5000.));
    }
}

#[test]
fn broken_axis_keeps_both_visible_parts_of_a_bar_and_skips_gaps() {
    let data = crate::data(crate::bars([crate::bar([100.]), crate::bar([f64::NAN])]))
        .y_axis(|axis| axis.with_bounds(0., 100.).broken(20., 80.));
    let recording = record(&data);
    assert_eq!(recording.plot_bounds().len(), 1);
    let [top, bottom] = recording.plot_hits() else {
        panic!("two visible parts")
    };
    assert_eq!((top.series(), bottom.series()), (0, 0));
    assert!(top.bounds().y + top.bounds().height < bottom.bounds().y);
}

#[test]
fn line_gaps_keep_their_indices_and_flat_series_survive_a_fixed_ceiling() {
    let data = crate::data(vec![
        crate::line([-2., f64::NAN, -2.]).into(),
        crate::line([0.; 3]).into(),
    ])
    .y_axis_bounds(None, 0.);
    let recording = record(&data);
    let targets: Vec<_> = recording
        .plot_hits()
        .iter()
        .map(|hit| (hit.mark(), hit.index()))
        .collect();
    assert_eq!(targets, [(0, 0), (0, 2), (1, 0), (1, 1), (1, 2)]);
    let plot = recording.plot_bounds()[0];
    assert_eq!(recording.plot_hits()[3].bounds().y, plot.y);
}

#[test]
fn stacked_area_hits_follow_the_drawn_upper_edge() {
    let data =
        crate::data(crate::areas([crate::area([3.; 3]), crate::area([2.; 3])]).stacked()).y_axis_bounds(0., None);
    let recording = record(&data);
    let plot = recording.plot_bounds()[0];
    let targets = recording.plot_hits();
    assert_eq!(targets.len(), 6);
    let from_zero = |index: usize| plot.y + plot.height - targets[index].bounds().center_y();
    assert_eq!((targets[4].mark(), targets[4].series(), targets[4].index()), (0, 1, 1));
    assert!((from_zero(1) / from_zero(4) - 3. / 5.).abs() < 0.001);
}

#[test]
fn stacked_labels_fit_their_segment_or_keep_an_explicit_anchor() {
    use crate::bar::Label;
    use crate::bar::label::Position;

    let dark = crate::core::Color::from_rgb8(63, 47, 150);
    for horizontal in [false, true] {
        let draw = |first: Label| {
            let bars = crate::bars([
                crate::bar([15., 1.]).with_labels(first.with_format(|v| format!("count {v}"))),
                crate::bar([31., 0.])
                    .with_color(dark)
                    .with_labels(Label::new().fit_inside()),
            ])
            .stacked();
            record(&crate::data(if horizontal { bars.horizontal() } else { bars }))
        };
        let fitted = draw(Label::new().fit_inside());
        let labels = fitted.data_label_bounds();
        assert_eq!(labels.len(), 2);
        for (series, label) in labels.iter().enumerate() {
            let hit = fitted
                .plot_hits()
                .iter()
                .find(|h| h.series() == series && h.index() == 0)
                .unwrap();
            assert!(label.is_within(&hit.bounds()));
        }
        assert!(!runs(&fitted).iter().any(|run| run.text() == "count 1"));
        let explicit = draw(Label::new().fit_inside().with_position(Position::Above));
        let text = runs(&explicit);
        assert!(text.iter().any(|run| run.text() == "count 1"));
        let over = text.iter().find(|run| run.text() == "count 15").unwrap();
        assert!(over.color().relative_contrast(dark) >= 4.5);
    }
}

#[test]
fn signed_point_ink_uses_the_label_surface_and_keeps_fixed_overrides() {
    use crate::bar::Label;
    use crate::bar::label::Position;
    use crate::core::color;

    let green = color!(0x067344);
    let red = color!(0xa61b33);
    let labels = Label::new()
        .with_position(Position::Center)
        .with_format(|v| format!("change {v}"));
    let mut series = crate::bar([4., -5., 6., -7.]).with_labels(labels).with_color(green);
    series.set_point_label_color(0, Some(crate::Color::readable(green)));
    series.set_point_label_color(1, Some(crate::Color::readable(red)));
    series.set_point_label_fill(1, Some(red.into()));
    series.set_point_color(2, green.scale_alpha(0.1));
    series.set_point_label_color(2, Some(crate::Color::readable(green)));
    series.set_point_label_color(3, Some(green.into()));
    let recording = record(&crate::data(crate::bars([series]).horizontal()));
    let text = runs(&recording);
    let ink = |name| text.iter().find(|run| run.text() == name).unwrap().color();
    let gain = ink("change 4");
    let loss = ink("change -5");
    assert!(gain.relative_contrast(green) >= 4.5 && gain.g > gain.r && gain.g > gain.b);
    assert!(loss.relative_contrast(red) >= 4.5 && loss.r > loss.g && loss.r > loss.b);
    assert_eq!(ink("change 6"), green);
    assert_eq!(ink("change -7"), green);
}

#[test]
fn projected_map_centers_follow_marker_geometry_and_exclude_clipped_points() {
    use crate::geo::{GeoBounds, GeoData, MapScope, ProjectionKind};

    use crate::core::Rectangle;

    let dots = crate::bubble_map([
        crate::map_point(0., 178., 1.),
        crate::map_point(4., -178., 7.),
        crate::map_point(2., 0., 3.),
    ])
    .color(MARKS[0])
    .opacity(1.);
    let scope = MapScope::Custom(GeoBounds::new(150., -20., 210., 20.));
    let data = crate::data(dots).geo(GeoData::new(Vec::new()), scope, ProjectionKind::Mercator);
    for size in [Size::new(360., 220.), Size::new(610., 328.)] {
        let recording = record_at(&data, size);
        let points = recording.map_points();
        assert_eq!(points.len(), 2);
        // Paths retain their out-of-frame geometry under clipping.
        let drawn: Vec<_> = marks(&recording)
            .into_iter()
            .filter(|(_, bounds)| Rectangle::with_size(size).contains(bounds.center()))
            .collect();
        assert_eq!(drawn.len(), 2);
        for (&(center, diameter), (_, bounds)) in points.iter().zip(drawn) {
            assert!(center.distance(bounds.center()) < 0.01);
            assert!((diameter - bounds.width).abs() < 0.01);
        }
    }
}

#[test]
fn signed_columns_measure_formatted_values_and_keep_their_rows() {
    use crate::bar::Label;
    use crate::bar::label::Column;

    let values = Label::from(Column).with_format(|v| format!("{v:+.1} kg"));
    let formatted = values.format_value(108.);
    assert_eq!(formatted, "+108.0 kg");
    let first = crate::bar([-21., 108.]).with_labels(values.clone());
    let second = crate::bar([8., -7.]).with_labels(values);
    let data = crate::data(crate::bars([first, second]).horizontal())
        .x_axis_bounds(-21., 108.)
        .y_axis_labels(["North", "South"]);
    for size in [Size::new(263., 160.), Size::new(523., 244.)] {
        let view = record_at(&data, size);
        let labels = view.data_label_bounds();
        assert!(!view.column_clipped());
        assert_eq!(labels.len(), 4);
        assert!(runs(&view).iter().any(|run| run.text() == formatted));
        let plot = view.plot_bounds()[0];
        let right = labels[0].x + labels[0].width;
        assert!(right <= size.width);
        for (label, hit) in labels.iter().zip(view.plot_hits()) {
            assert!(label.x > plot.x + plot.width);
            assert!((label.x + label.width - right).abs() < 1.);
            assert!((label.center_y() - hit.bounds().center_y()).abs() < 1.);
        }
    }
    for size in [Size::new(108., 160.), Size::new(360., 84.)] {
        let small = record_at(&data, size);
        assert!(
            small.column_clipped(),
            "{size:?} {:?} {:?}",
            small.plot_bounds(),
            small.data_label_bounds()
        );
        assert!(small.data_label_bounds().is_empty());
        assert!(small.plot_bounds()[0].width > 0.);
    }
}

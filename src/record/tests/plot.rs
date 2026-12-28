use super::{MARKS, Size, marks, record, record_at, runs};
use crate::legend::Config;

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

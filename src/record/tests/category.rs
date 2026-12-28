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

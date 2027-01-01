use super::*;
use crate::axis::Order;
use crate::bar::Label;
use crate::bar::label::Position;
use crate::line::label::Show;

#[test]
fn extrema_follow_signed_segments_and_original_slots_on_reversed_axes() {
    for horizontal in [false, true] {
        for (show, expected) in [
            (Show::MaxOnly, &[1][..]),
            (Show::LastAndMinMax, &[1, 2]),
            (Show::MinMaxLast, &[3, 4]),
            (Show::MinMaxAll, &[1, 2, 3, 4]),
        ] {
            // The highest stack is at 0. The high segment at 1 repeats at 3.
            let base =
                crate::bar([70, 2, -2, 25, -2, 4]).with_labels(Label::new().fit_inside().with_show(Show::FirstOnly));
            let label = Label::new()
                .fit_inside()
                .with_show(show)
                .without_slots([5])
                .with_format(|v| format!("S{v}"));
            let mut parts = crate::bar([8, 18, -26, 18, -26, 0]).with_labels(label);
            parts.set_point_label_color(3, Some(MARKS[1].into()));
            let stack = crate::bars([base, parts]).stacked();
            let data = crate::data(if horizontal { stack.horizontal() } else { stack })
                .x_axis(|axis| axis.reverse())
                .y_axis(|axis| axis.reverse());
            let drawn = record_at(&data, Size::new(820., 520.));
            let labels = drawn.data_label_bounds();
            assert_eq!(labels.len(), expected.len() + 1);
            let hit = |series, index| {
                drawn
                    .plot_hits()
                    .iter()
                    .find(|h| h.series() == series && h.index() == index)
                    .unwrap()
                    .bounds()
            };
            assert!(labels[0].is_within(&hit(0, 0)));
            let text: Vec<_> = runs(&drawn)
                .into_iter()
                .filter(|run| run.text().starts_with('S'))
                .collect();
            assert_eq!(text.len(), expected.len());
            let selected = expected.iter().zip(&labels[1..]).zip(text);
            for ((&index, bounds), run) in selected {
                assert!(bounds.is_within(&hit(1, index)), "{show:?} at {index}");
                assert_eq!(run.text(), if matches!(index, 1 | 3) { "S18" } else { "S-26" });
                if index == 3 {
                    assert_eq!(run.color(), MARKS[1]);
                }
            }
        }
    }
}

#[test]
fn missing_stack_endpoints_stay_empty_but_a_real_zero_can_win() {
    let draw = |label| {
        let bars = crate::bars([0, 3, 0, 2, 0]).stacked().data_labels(label);
        record(&crate::data(bars).y_axis_bounds(0., 5.))
    };
    let all = Label::new().with_format(|v| format!("{v} kg"));
    let reference = draw(all.clone());
    assert_eq!(reference.data_label_bounds().len(), 5);
    let subset = all.without_slots([0, 4]);
    let endpoints = draw(subset.clone().with_show(Show::FirstAndLast));
    assert!(endpoints.data_label_bounds().is_empty());
    let low = draw(subset.with_show(Show::MinOnly));
    assert_eq!(low.data_label_bounds(), &reference.data_label_bounds()[2..3]);
    assert!(runs(&low).iter().any(|run| run.text() == "0 kg"));
}

#[test]
fn a_sparse_column_measures_only_selected_rows_and_preserves_the_pick() {
    let column = Label::from(Position::Column)
        .with_show(Show::LastOnly)
        .with_format(|v| {
            assert_eq!(v, 7., "a skipped slot must never reach the formatter");
            format!("{v} kg")
        });
    let mut other = crate::bar([2, 4, 6, 8]);
    other.label = None;
    let series = crate::bar([7, 15, 4, 7]).with_labels(column);
    let bars = crate::bars([other, series]).horizontal().series_order(Order::Reverse);
    let data = crate::data(bars).y_axis(|axis| axis.reverse()).animate(false);
    let size = Size::new(280., 115.);
    let drawn = record_at(&data, size);
    assert!(!drawn.column_clipped());
    let &[value] = drawn.data_label_bounds() else {
        panic!("one value fits even when all eight rows would overlap")
    };
    assert_eq!(drawn.plot_hits().len(), 8);
    let last = drawn.plot_hits()[7].bounds();
    assert!((value.center_y() - last.center_y()).abs() < 1.);
    assert!(value.x > last.x + last.width);
    pick(&data, size, value, 1, 3);
}

fn pick(data: &crate::Data, size: Size, value: Rectangle, series: usize, index: usize) {
    use crate::core::{Event, Shell, shell, window};
    use crate::{Action, Target};

    let viewport = Rectangle::with_size(size);
    let renderer = Recorder::new(viewport);
    let mut chart = crate::chart::<Action, Theme, Recorder>(data)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_action(|a| a);
    let mut tree = Tree::new(&chart);
    chart.diff(&mut tree);
    chart.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    let layout = Layout::new(tree.size);
    let mut bus = shell::Bus::new();
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        let mut shell = Shell::new(&window::Headless, shell::Waker::noop(), &mut bus);
        chart.update(
            &mut tree,
            &Event::Mouse(event),
            layout,
            mouse::Cursor::Available(value.center()),
            &renderer,
            &mut shell,
            &viewport,
        );
    }
    let expected = Action::Clicked(Target::EntryLabel { mark: 0, series, index });
    assert!(bus.drain().any(|(action, _)| action == expected));
}

#[test]
fn omitted_bar_labels_leave_no_gaps_in_a_crossing_rule() {
    let draw = |show| {
        let bars = crate::bars([80, 50, 90])
            .horizontal()
            .data_labels(Label::new().with_show(show));
        let rule = crate::rule(53.).vertical().color(MARKS[1]);
        record(&crate::data(vec![bars.into(), rule.into()]).x_axis_bounds(0., 100.))
    };
    let segments = |show| reference(&draw(show), MARKS[1]).0.segments().len();
    assert_eq!(segments(Show::MinOnly), 4);
    assert_eq!(segments(Show::MaxOnly), 2);
}

#[test]
fn reused_slots_release_old_text_insets_and_hit_targets() {
    use crate::chart::plot_area::bars;
    use crate::core::text;

    type Paragraph = <Recorder as text::Renderer>::Paragraph;
    fn measure(tree: &mut Tree, bars: crate::bar::Bars) -> &bars::State<Paragraph> {
        let size = Size::new(460., 240.);
        let renderer = Recorder::new(Rectangle::with_size(size));
        let data = crate::data(bars.horizontal()).x_axis_bounds(0., 100.).animate(false);
        let mut chart = crate::chart::<(), Theme, Recorder>(&data);
        chart.diff(tree);
        chart.layout(tree, &renderer, &layout::Limits::new(Size::ZERO, size));
        tree.children[0].children[6].children[0].state.downcast_ref()
    }

    let bars = crate::bars([100, 55, 50]);
    let data = crate::data(bars.clone());
    let mut tree = Tree::new(&crate::chart::<(), Theme, Recorder>(&data));
    let all = measure(&mut tree, bars.clone());
    let inset = all.plot_bounds.width;
    assert!(all.label_rects[0].iter().all(Option::is_some));
    let last = measure(
        &mut tree,
        bars.clone().data_labels(Label::new().with_show(Show::LastOnly)),
    );
    assert!(matches!(last.label_rects[0].as_slice(), [None, None, Some(_)]));
    assert_eq!(last.labels[0][0].content(), "");
    let full = last.plot_bounds.width;
    assert!(inset < full);
    let blank = measure(
        &mut tree,
        bars.clone().data_labels(Label::new().with_format(|_| String::new())),
    );
    assert!(blank.label_rects[0].iter().all(Option::is_none));
    assert_eq!(blank.labels[0][2].content(), "");
    let none = measure(&mut tree, bars.clone().data_labels(None));
    assert_eq!(none.plot_bounds.width, full);
    assert!(none.labels[0].is_empty());
    assert!(none.label_rects[0].iter().all(Option::is_none));
    let at = |text| {
        bars.clone()
            .data_labels(Label::from(Position::Column).with_slot_text(vec![text]))
    };
    let first = measure(&mut tree, at(Some("Wider reading".into())));
    let narrow = first.plot_bounds.width;
    let changed = measure(&mut tree, at(Some("New".into())));
    assert_eq!(changed.labels[0][0].content(), "New");
    assert!(narrow < changed.plot_bounds.width);
    let cleared = measure(&mut tree, at(None));
    assert_eq!(cleared.plot_bounds.width, full);
    assert!(cleared.label_rects[0].iter().all(Option::is_none));
    assert!(cleared.labels[0].iter().all(|p| p.content().is_empty()));
    measure(&mut tree, bars);
    let empty = measure(&mut tree, crate::bars(Vec::<f64>::new()));
    assert!(empty.series_rects.is_empty());
    assert!(empty.label_rects.is_empty());
}

#[test]
fn separate_readings_distinguish_equal_amounts_without_changing_geometry() {
    let labels = |last: &str| {
        Label::new()
            .with_format(|_| panic!("the amount is not a label"))
            .with_slot_text(vec![Some("31%".into()), Some(last.into()), Some("Loss".into()), None])
            .with_show(Show::MinMaxAll)
    };
    assert_eq!(labels("42%"), labels("42%"));
    assert_ne!(labels("42%"), labels("43%"));
    for horizontal in [false, true] {
        let data = |label| {
            let mut base = crate::bar([7, 12, -9, -11]);
            base.label = None;
            let mut reading = crate::bar([18, 18, -14, -14]);
            reading.label = label;
            let stack = crate::bars([base, reading]).stacked();
            crate::data(if horizontal { stack.horizontal() } else { stack })
                .x_axis(|axis| axis.reverse())
                .y_axis(|axis| axis.reverse())
                .animate(false)
        };
        let size = Size::new(720., 480.);
        let bare = record_at(&data(None), size);
        let chart = data(Some(labels("42%")));
        let drawn = record_at(&chart, size);
        assert!(!drawn.bar_readings_overflow());
        assert_eq!(drawn.plot_bounds(), bare.plot_bounds());
        assert_eq!(drawn.plot_hits().len(), 8);
        for (before, after) in bare.plot_hits().iter().zip(drawn.plot_hits()) {
            assert_eq!(before.bounds(), after.bounds());
        }
        let readings = ["31%", "42%", "Loss"];
        let actual = runs(&drawn)
            .into_iter()
            .map(|run| run.text())
            .filter(|s| readings.contains(s));
        assert_eq!(actual.collect::<Vec<_>>(), readings);
        assert_eq!(drawn.data_label_bounds().len(), 3);
        for (index, bounds) in drawn.data_label_bounds().iter().enumerate() {
            assert!(bounds.is_within(&drawn.plot_hits()[4 + index].bounds()));
        }
        pick(&chart, size, drawn.data_label_bounds()[1], 1, 1);
    }
}

#[test]
fn missing_readings_never_reselect_an_extreme_or_fall_back_to_amounts() {
    let draw = |show, text| {
        let label = Label::new().with_slot_text(text).with_show(show);
        record(&crate::data(crate::bars([9, 9, 3, 4]).stacked().data_labels(label)))
    };
    let text = vec![None, Some("Second".into()), Some(String::new())];
    let first = draw(Show::MaxOnly, text.clone());
    assert!(first.data_label_bounds().is_empty());
    assert!(!first.bar_readings_overflow());
    let all = draw(Show::Any, text);
    assert_eq!(all.data_label_bounds().len(), 1);
    assert!(runs(&all).iter().any(|run| run.text() == "Second"));
    assert!(!all.bar_readings_overflow());
}

#[test]
fn missing_stack_space_distinguishes_explicit_text_from_automatic_counts() {
    for horizontal in [false, true] {
        let draw = |label| {
            let mut rest = crate::bar([99, 50]);
            rest.label = None;
            let bars = crate::bars([crate::bar([1, 50]).with_labels(label), rest]).stacked();
            record(&crate::data(if horizontal { bars.horizontal() } else { bars }))
        };
        let auto = draw(Label::new().fit_inside());
        assert_eq!(auto.data_label_bounds().len(), 1);
        assert!(!auto.bar_readings_overflow());
        for position in [Position::Center, Position::Base, Position::End] {
            let labels = Label::from(position).with_format(|value| format!("{value}%"));
            let explicit = draw(labels.clone());
            assert!(explicit.bar_readings_overflow());
            assert_eq!(explicit.data_label_bounds().len(), 2);
            let bound = labels.with_slot_text(vec![Some("0.1%".into()), Some("53%".into())]);
            let one = draw(bound.clone());
            assert!(one.bar_readings_overflow());
            assert_eq!(one.data_label_bounds().len(), 1);
            assert!(one.data_label_bounds()[0].is_within(&one.plot_hits()[1].bounds()));
            assert!(runs(&one).iter().any(|run| run.text() == "53%"));
            assert!(!draw(bound.with_show(Show::MaxOnly)).bar_readings_overflow());
        }
    }
}

use super::{MARKS, Recorder, Recording, Size, Theme, marks, plate, stroke_bounds};
use crate::palette::Seed;
use crate::widget::Widget as _;
use crate::{Color, Design, Pair, core};

#[derive(Clone)]
struct Roles;

impl Design for Roles {
    fn background_color(&self) -> core::Color {
        Theme::Light.background_color()
    }
    fn text_color(&self) -> Color {
        Theme::Light.text_color()
    }
    fn text_pair(&self) -> Pair {
        Theme::Light.text_pair()
    }
    fn data_colors(&self) -> Vec<Color> {
        Vec::new()
    }
    fn seed(&self) -> Seed {
        Design::seed(&Theme::Light)
    }
    fn semantic_seed(&self, palette: Seed) -> Seed {
        Seed {
            success: MARKS[1],
            danger: MARKS[0],
            ..palette
        }
    }
    fn divider_color(&self) -> Color {
        Theme::Light.divider_color()
    }
    fn axis_color(&self) -> Color {
        Theme::Light.axis_color()
    }
    fn tick_label_color(&self) -> Color {
        MARKS[3].into()
    }
    fn tick_label_text(&self) -> crate::text::Style {
        crate::text::Style::new().size(18.).weight(core::font::Weight::Bold)
    }
    fn grid_style(&self) -> crate::LineStyle {
        crate::LineStyle::Custom { segments: vec![3., 3.] }
    }
    fn minor_grid_style(&self) -> crate::LineStyle {
        crate::LineStyle::Dotted
    }
    fn summary_color(&self) -> Color {
        MARKS[2].into()
    }
    fn font(&self) -> core::Font {
        core::Font::default()
    }
    fn font_size(&self) -> f32 {
        12.
    }
}

fn draw(data: &crate::Data) -> Recording {
    let chart = crate::chart::<(), Theme, Recorder>(data).design(&Roles).boxed();
    Recording::new(chart, &Theme::Light, Size::new(480., 320.))
}

#[test]
fn tick_label_defaults_leave_titles_subtitles_and_rules_alone() {
    use crate::core::font::Weight;

    let data = super::bars([3., 5., 2., 4.]).x_axis(|axis| {
        axis.title("Month")
            .show_line(true)
            .show_ticks(true)
            .label_subtitles([Some("Winter".into())])
    });
    let run = |image: &Recording, name: &str| {
        let runs = super::runs(image);
        let label = runs.iter().find(|entry| entry.text() == name).expect(name);
        (label.size(), label.color())
    };
    let plain = super::record(&data);
    let styled = draw(&data);
    assert_eq!(run(&styled, "Jan"), (18., MARKS[3]));
    assert_eq!(styled.category_axes()[0].primary().0, Weight::Bold);
    assert_eq!(run(&styled, "Month"), run(&plain, "Month"));
    assert_eq!(run(&styled, "Winter"), run(&plain, "Winter"));
    assert!(marks(&styled)[0].1.height < marks(&plain)[0].1.height);
    let rule = Roles
        .axis_color()
        .resolve(Roles.background_color(), Roles.text_pair(), &Roles.seed(), None);
    assert!(stroke_bounds(&styled, rule).width > 100.);

    let explicit = draw(&data.x_axis(|axis| {
        axis.with_label_size(13.)
            .with_label_weight(Weight::Normal)
            .with_label_color(MARKS[2])
    }));
    assert_eq!(run(&explicit, "Jan"), (13., MARKS[2]));
    assert_eq!(explicit.category_axes()[0].primary().0, Weight::Normal);
}

#[test]
fn signed_bars_only_round_the_origin_on_an_exposed_track() {
    use crate::record::{Paint, Primitive, Segment};
    use crate::widget::renderer::geometry::Style;

    for horizontal in [false, true] {
        for (spine, track) in [(false, false), (true, false), (false, true), (true, true)] {
            let bars = crate::bars!(
                crate::bar([4.]).with_color(MARKS[0]),
                crate::bar([-3.]).with_color(MARKS[1])
            );
            let data = crate::data(if horizontal { bars.horizontal() } else { bars })
                .x_axis(|a| a.show_line(spine))
                .y_axis(|a| a.show_line(spine))
                .animate(false);
            let chart = crate::chart::<(), Theme, Recorder>(&data)
                .style(move |d| crate::chart::Style {
                    corners: 4.0.into(),
                    track: track.then_some(MARKS[2]),
                    ..crate::chart::default(d)
                })
                .boxed();
            let image = Recording::new(chart, &Theme::Light, Size::new(480., 320.));
            for (color, positive) in [(MARKS[0], true), (MARKS[1], false)] {
                let path = image
                    .primitives()
                    .iter()
                    .find_map(|primitive| {
                        let Primitive::Path(path) = primitive else { return None };
                        let Paint::Fill(fill) = path.paint() else { return None };
                        (fill.style() == &Style::Solid(color)).then_some(path)
                    })
                    .expect("bar fill");
                let center = path.bounds().center();
                let mut tip = false;
                let mut origin = false;
                for segment in path.segments() {
                    if let Segment::Quadratic { to, .. } | Segment::Cubic { to, .. } = segment {
                        let up_or_right = if horizontal { to.x > center.x } else { to.y < center.y };
                        tip |= up_or_right == positive;
                        origin |= up_or_right != positive;
                    }
                }
                assert!(tip, "missing rounded tip");
                assert_eq!(origin, track && !spine, "unexpected rounding at the origin");
            }
        }
    }
}

#[test]
fn outside_bar_labels_use_the_named_roles_instead_of_the_series_order() {
    use crate::bar::Label;
    use crate::bar::label::Position;

    let label = Label::new()
        .with_position(Position::Above)
        .with_format(|v| format!("change {v}"));
    let mut series = crate::bar([4., -5.]).with_labels(label);
    series.set_point_label_color(0, Some(Color::ReadableSuccess));
    series.set_point_label_color(1, Some(Color::ReadableDanger));
    let recording = draw(&crate::data(crate::bars([series]).horizontal()).x_axis_bounds(-10., 10.));
    let runs = super::runs(&recording);
    for (name, preferred) in [("change 4", MARKS[1]), ("change -5", MARKS[0])] {
        let ink = runs.iter().find(|run| run.text() == name).unwrap().color();
        let surface = Roles.background_color();
        let expected = Color::readable(preferred).resolve(surface, Roles.text_pair(), &Roles.seed(), None);
        assert_eq!(ink, expected);
        assert!(ink.relative_contrast(surface) >= 4.5);
    }
}

#[test]
fn strip_grid_and_summary_strokes_respect_theme_and_axis_overrides() {
    use super::{Paint, Primitive, Style};
    use crate::LineStyle;

    let points = crate::xy([(0., 1.), (1., 4.)])
        .strip(["East", "West"])
        .strip_summaries([Some((2., "Mean".into()))])
        .horizontal();
    for custom in [false, true] {
        let series = if custom {
            points.clone().strip_summary_color(MARKS[3])
        } else {
            points.clone()
        };
        let data = crate::data(series).x_axis(|axis| {
            let axis = axis
                .show_grid(true)
                .show_minor_grid(true)
                .with_grid_color(MARKS[0])
                .with_minor_grid(MARKS[1]);
            if custom {
                axis.with_grid_style(LineStyle::Solid)
                    .with_minor_grid_style(LineStyle::Dashed)
            } else {
                axis
            }
        });
        let image = draw(&data);
        let strokes = |color| {
            image.primitives().iter().filter_map(move |primitive| {
                let Primitive::Path(path) = primitive else { return None };
                let Paint::Stroke(stroke) = path.paint() else {
                    return None;
                };
                (stroke.style() == &Style::Solid(color)).then_some((path, stroke))
            })
        };
        let grid = strokes(MARKS[0]).collect::<Vec<_>>();
        let minor = strokes(MARKS[1]).next().expect("minor grid").1;
        let tick = strokes(if custom { MARKS[3] } else { MARKS[2] })
            .next()
            .expect("summary")
            .1;
        assert!(tick.dash().is_empty() && tick.width() > minor.width());
        if custom {
            assert!(grid[0].1.dash().is_empty());
            assert_eq!(minor.dash(), &[8., 4.]);
        } else {
            assert!(grid.len() > 1);
            assert!(
                grid.iter()
                    .all(|(path, stroke)| stroke.dash() == [3., 3.] && path.segments().len() == 2)
            );
            assert_eq!(minor.dash(), &[1., 3.]);
        }
    }
}

#[test]
fn point_and_distribution_roles_match_the_display_and_legend() {
    use crate::line::marker::Marker;

    let chart = |mark: crate::Mark| crate::data(mark).legend(crate::legend::Config::above());
    let samples = [1., 2., 3., 4.];
    let distributions = |fill: Color| {
        let boxes = crate::boxplot([crate::entry_from_data(&samples).with_name("A").with_color(fill)]);
        let violin = crate::violin([crate::violin_from_data(&samples).with_name("A").with_color(fill)]);
        [
            chart(boxes.clone().into()),
            chart(boxes.horizontal().into()),
            chart(violin.into()),
        ]
    };
    for (named, fixed) in distributions(Color::Success)
        .into_iter()
        .zip(distributions(MARKS[1].into()))
    {
        assert!(stroke_bounds(&draw(&named), MARKS[1]).width > 1.);
        assert_eq!(
            named.legend_key(&Roles).expect("distribution"),
            fixed.legend_key(&Roles).expect("literal")
        );
    }

    let points = |fill: Color, stroke: Color| {
        let series = crate::xy([(0., 2.), (1., 3.)]).with_name("A");
        let marker = Marker::new().stroke(stroke);
        let strip = series.clone().strip(["A", "B"]).markers(marker.clone().color(fill));
        [chart(series.color(fill).markers(marker).into()), chart(strip.into())]
    };
    for (named, fixed) in points(Color::Danger, Color::Success)
        .into_iter()
        .zip(points(MARKS[0].into(), MARKS[1].into()))
    {
        let rendered = draw(&named);
        assert!(marks(&rendered).iter().filter(|(color, _)| *color == MARKS[0]).count() >= 2);
        assert!(stroke_bounds(&rendered, MARKS[1]).width > 1.);
        assert_eq!(
            named.legend_key(&Roles).expect("points"),
            fixed.legend_key(&Roles).expect("literal")
        );
    }
}

#[test]
fn surface_marker_fills_and_outlines_follow_the_plot_and_legend() {
    use super::{Paint, Primitive, Style};
    use crate::line::marker::Marker;

    let series = |surface: Color| {
        let ring = Marker::new().color(surface).stroke(MARKS[0]);
        let dot = Marker::new().color(MARKS[1]).stroke(surface);
        let line = crate::line([3., 6.]).with_name("Line").markers(ring);
        let points = crate::xy([(0., 2.), (1., 3.)]).with_name("Points").markers(dot);
        [crate::data(line), crate::data(points)].map(|data| data.legend(crate::legend::Config::above()).animate(false))
    };
    for theme in [Theme::Light, Theme::Dark] {
        let paper = theme.background_color();
        for (index, (live, fixed)) in series(Color::Surface).iter().zip(series(paper.into())).enumerate() {
            assert_eq!(
                live.legend_key(&theme).expect("marker"),
                fixed.legend_key(&theme).expect("literal")
            );
            let chart = crate::chart::<(), Theme, Recorder>(live).design(&theme).boxed();
            let image = Recording::new(chart, &Theme::Light, Size::new(480., 320.));
            let plot = image.plot_bounds()[0];
            let marks = image.primitives().iter().filter(|primitive| {
                let Primitive::Path(path) = primitive else { return false };
                let ink = match (index, path.paint()) {
                    (0, Paint::Fill(fill)) => fill.style(),
                    (1, Paint::Stroke(stroke)) => stroke.style(),
                    _ => return false,
                };
                plot.expand(0.01).contains(path.bounds().center()) && ink == &Style::Solid(paper)
            });
            assert_eq!(marks.count(), 2, "series {index} on {paper:?}");
        }
    }
}

#[test]
fn marker_opacity_distinguishes_related_but_not_interchangeable_keys() {
    let key = |points: crate::Xy, color: Color| {
        crate::data(points.with_name("Shallow").color(color))
            .legend(crate::legend::Config::below())
            .legend_key(&Roles)
            .expect("named points")
    };
    let map = crate::bubble_map([crate::map_point(-17., 179., 5.)]).opacity(0.82);
    let scatter = crate::xy([(179., 42.)]);
    let bubbles = key(map, Color::Danger);
    let points = key(scatter.clone(), Color::Danger);
    assert_ne!(bubbles, points);
    assert!(bubbles.differs_only_in_marker_opacity(&points));
    assert!(!bubbles.differs_only_in_marker_opacity(&bubbles));
    assert!(!bubbles.differs_only_in_marker_opacity(&key(scatter.clone(), Color::Success)));
    assert!(!bubbles.differs_only_in_marker_opacity(&key(scatter.opacity(0.), Color::Danger)));
}

#[test]
fn waterfall_and_series_roles_match_the_display_and_legend() {
    use crate::waterfall::{EntryKind, entry};

    let waterfall = crate::data(crate::waterfall([
        entry(10., EntryKind::Total).color(MARKS[2]),
        entry(3., EntryKind::Increase),
        entry(-2., EntryKind::Decrease).color(Color::Danger),
        entry(11., EntryKind::Total).color(MARKS[3]),
    ]));
    let colors: Vec<_> = marks(&draw(&waterfall)).into_iter().map(|(color, _)| color).collect();
    assert_eq!(colors, [MARKS[2], MARKS[1], MARKS[0], MARKS[3]]);

    let bars = |fill: Color| {
        crate::data(crate::bars([crate::bar([3., 4.]).with_color(fill).with_name("Gain")]))
            .legend(crate::legend::Config::above())
    };
    let series = bars(Color::Success);
    let rendered = draw(&series);
    assert_eq!(marks(&rendered)[0].0, MARKS[1]);
    assert!(plate(&rendered, MARKS[1]).width > 0.);
    let key = series.legend_key(&Roles).expect("named bar");
    assert_eq!(Some(key), bars(MARKS[1].into()).legend_key(&Roles));

    let line = |fill: Color| {
        crate::data(crate::line([3., 4.]).color(fill).with_name("Gain")).legend(crate::legend::Config::above())
    };
    let area = |fill: Color| {
        crate::data(crate::areas(
            crate::area([3., 4.]).stroke(2.).color(fill).with_name("Loss"),
        ))
        .legend(crate::legend::Config::above())
    };
    for (named, fixed, expected) in [
        (line(Color::Success), line(MARKS[1].into()), MARKS[1]),
        (area(Color::Danger), area(MARKS[0].into()), MARKS[0]),
    ] {
        assert!(stroke_bounds(&draw(&named), expected).width > 100.);
        assert_eq!(named.legend_key(&Roles), fixed.legend_key(&Roles));
    }
}

#[test]
fn line_intervals_split_at_the_crossing_and_keep_gaps_and_observations() {
    use super::record;
    use crate::{data, line, lines};

    let plan = line([(0., 2.), (5., 2.)]).with_id("budget").with_name("Plan");
    let actual = line([3., -1., f64::NAN, 2., 3., 4.]).with_name("Actual");
    let filled = actual.clone().fill_to("budget", MARKS[1], MARKS[0]);
    let hits = |drawing: &Recording| {
        drawing
            .plot_hits()
            .iter()
            .map(|hit| (hit.mark(), hit.index(), hit.bounds()))
            .collect::<Vec<_>>()
    };
    for reverse in [false, true] {
        let render = |series| {
            let mut chart = data(lines![plan.clone(), series])
                .x_axis_bounds(0., 5.)
                .y_axis_bounds(-2., 5.);
            if reverse {
                chart = chart.x_axis(|a| a.reverse()).y_axis(|a| a.reverse());
            }
            record(&chart)
        };
        let drawing = render(filled.clone());
        assert_eq!(hits(&drawing), hits(&render(actual.clone())));
        let mut painted = marks(&drawing);
        if reverse {
            painted.reverse();
        }
        let [(up, first), (down, second), (again, last)] = painted.as_slice() else {
            panic!("two spans split at the crossing and a continuous span after the gap: {painted:?}");
        };
        assert_eq!([*up, *down, *again], [MARKS[1], MARKS[0], MARKS[1]]);
        // Against a flat two, three to minus one crosses a quarter of the way.
        let unit = drawing.plot_bounds()[0].width / 5.;
        assert!((first.width - 0.25 * unit).abs() < 0.01);
        assert!((second.width - 0.75 * unit).abs() < 0.01);
        assert!((last.width - 2. * unit).abs() < 0.01);
        assert!((last.center_x() - second.center_x()).abs() > 3. * unit);
    }
    let duplicate = plan.clone();
    assert!(marks(&record(&data(lines![plan, duplicate, filled]))).is_empty());
}

#[test]
fn zero_fills_split_the_rendered_stroke_and_fade_on_the_selected_side() {
    use super::{Paint, Primitive, Style, record};
    use crate::widget::renderer::geometry::Gradient;
    use crate::{data, line};

    let above = Some(MARKS[1].into());
    let below = Some(MARKS[0].into());
    let source = line([3., -1., f64::NAN, 0., 0., -2.]);
    let signed = source.clone().fill_to_zero(above, below, false);
    assert!(signed.fill_to_value().is_none());
    assert_eq!(signed.fill_to_zero_value(), Some((above, below, false)));
    for reverse in [false, true] {
        let render = |series| {
            let mut chart = data(series).x_axis_bounds(0., 5.).y_axis_bounds(-2., 4.);
            if reverse {
                chart = chart.x_axis(|axis| axis.reverse()).y_axis(|axis| axis.reverse());
            }
            record(&chart)
        };
        let drawing = render(signed.clone());
        let mut painted = marks(&drawing);
        if reverse {
            painted.reverse();
        }
        let [(up, first), (down, second), (again, last)] = painted.as_slice() else {
            panic!("expected two sides of one crossing, a gap, a zero span and a final decline");
        };
        assert_eq!([*up, *down, *again], [MARKS[1], MARKS[0], MARKS[0]]);
        let unit = drawing.plot_bounds()[0].width / 5.;
        assert!((first.width - 0.75 * unit).abs() < 0.01);
        assert!((second.width - 0.25 * unit).abs() < 0.01);
        assert!((last.width - unit).abs() < 0.01);
        let faded = render(source.clone().fill_to_zero(None, below, true));
        let fills = faded
            .primitives()
            .iter()
            .filter_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                let Paint::Fill(fill) = path.paint() else { return None };
                let Style::Gradient(Gradient::Linear(linear)) = fill.style() else {
                    return None;
                };
                Some(linear)
            })
            .collect::<Vec<_>>();
        assert_eq!(fills.len(), 2);
        assert_eq!(fills[0], fills[1]);
        let fade = fills[0];
        assert_eq!(fade.start.y < fade.end.y, !reverse);
        assert!(((fade.end.y - fade.start.y).abs() - last.height).abs() < 0.01);
        let [clear, ink] = fade.stops.as_slice() else {
            panic!("two stops")
        };
        assert_eq!(clear.color.a, 0.);
        assert_eq!(ink.color, MARKS[0]);
    }
    let positive = data(line([1., 2.]).fill_to_zero(above, None, false));
    assert!(marks(&record(&positive.y_log())).is_empty());
}

#[test]
fn a_fade_uses_the_stroke_and_plot_bottom_across_zero_and_gaps() {
    use super::{Paint, Primitive, Style, record};
    use crate::widget::renderer::geometry::Gradient;
    use crate::{data, line};

    let mut source = line([3., -1., f64::NAN, -1., -2.]).color(MARKS[0]);
    source.set_fade_to_bottom(0.3);
    assert_eq!(source.fade_to_bottom(), Some(0.3));
    assert!(source.fill_to_zero_value().is_none());
    for reverse in [false, true] {
        let chart = data(source.clone()).x_axis_bounds(0., 4.).y_axis_bounds(-3., 4.);
        let chart = if reverse {
            chart.y_axis(|axis| axis.reverse())
        } else {
            chart
        };
        let drawing = record(&chart);
        let fills = drawing
            .primitives()
            .iter()
            .filter_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                let Paint::Fill(fill) = path.paint() else { return None };
                let Style::Gradient(Gradient::Linear(gradient)) = fill.style() else {
                    return None;
                };
                Some(gradient)
            })
            .collect::<Vec<_>>();
        let [left, right] = fills.as_slice() else {
            panic!("one continuous fill on each side of the gap")
        };
        assert_eq!(left, right);
        assert!((left.start.y - left.end.y - drawing.plot_bounds()[0].height).abs() < 0.01);
        assert_eq!(left.stops.as_slice()[0].color.a, 0.);
        assert_eq!(left.stops.as_slice()[1].color, MARKS[0].scale_alpha(0.3));
    }
}

#[test]
fn solid_bottom_uses_the_stroke_opacity_across_separate_runs() {
    use super::{Paint, Primitive, Style, record};
    let mut line = crate::line([15., 18., f64::NAN, 17., 16.]).color(MARKS[0]);
    line.set_fade_to_bottom(0.3);
    line.set_fill_to_bottom(0.2);
    assert_eq!(line.fill_to_bottom(), Some(0.2));
    assert!(line.fade_to_bottom().is_none());
    for reverse in [false, true] {
        let chart = crate::data(line.clone()).x_axis_bounds(0., 4.).y_axis_bounds(14., 20.);
        let chart = if reverse {
            chart.y_axis(|axis| axis.reverse())
        } else {
            chart
        };
        let drawing = record(&chart);
        let fills: Vec<_> = drawing
            .primitives()
            .iter()
            .filter_map(|primitive| {
                let Primitive::Path(path) = primitive else { return None };
                let Paint::Fill(fill) = path.paint() else { return None };
                (fill.style() == &Style::Solid(MARKS[0].scale_alpha(0.2))).then(|| path.bounds())
            })
            .collect();
        assert_eq!(fills.len(), 2);
        let plot = drawing.plot_bounds()[0];
        assert!(fills[0].x + fills[0].width < fills[1].x);
        for fill in fills {
            assert!((fill.y + fill.height - plot.y - plot.height).abs() < 0.01);
        }
    }
    line.set_fill_to_bottom(2.);
    assert_eq!(line.fill_to_bottom(), Some(1.));
    line.set_fill_to_bottom(f32::NAN);
    assert!(line.fill_to_bottom().is_none());
}

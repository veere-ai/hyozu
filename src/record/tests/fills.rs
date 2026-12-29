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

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

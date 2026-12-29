use std::collections::HashSet;

use iced::futures::executor;

use crate::chart::{self, plot_area, point};
use crate::core::renderer::{Headless, Settings};
use crate::core::widget::Tree;
use crate::core::{Color, Size, Theme, Vector, Widget, layout};
use crate::line::marker::{Marker, Shape};
use crate::mark::xy::Overlap;
use crate::record::{Paint, Primitive, Recorder, Recording};
use crate::widget::renderer::geometry::Style;
use crate::widget::{Renderer, Widget as _};
use crate::{Data, Design, Target, xy};

const SIZE: Size = Size::new(540., 320.);
const COLORS: [Color; 2] = [Color::from_rgb(1., 0., 0.), Color::from_rgb(0., 0., 1.)];

fn cereals(mode: Overlap) -> Data {
    Data::from(vec![
        xy([(110., 13.), (110., f64::NAN), (110., 13.)])
            .with_name("General Mills")
            .color(COLORS[0])
            .split_overlap(mode)
            .into(),
        xy([(110., 13.)])
            .with_name("Kelloggs")
            .color(COLORS[1])
            .split_overlap(mode)
            .into(),
    ])
    .x_axis_bounds(0., 220.)
    .y_axis_bounds(0., 26.)
    .animate(false)
}

#[test]
fn original_rows_remain_addressable_and_hidden_series_leave_no_hole() {
    let renderer = executor::block_on(Renderer::new(Settings::default(), Some("software"))).expect("renderer");
    let limits = layout::Limits::new(Size::ZERO, SIZE);
    for mode in [Overlap::Equal, Overlap::Proportional] {
        let data = cereals(mode);
        let mut chart = chart::chart::<(), Theme, Renderer>(&data);
        let mut tree = Tree::new(&chart);
        chart.diff(&mut tree);
        chart.layout(&mut tree, &renderer, &limits);
        let scene = &tree.children[0];
        let plot = &scene.children[6];
        let state = plot.state.downcast_ref::<plot_area::State>();
        let layer = |i: usize| plot.children[i].state.downcast_ref::<plot_area::xy::State>();
        let center = layer(0).pixel_points[0];
        assert_eq!(center, layer(1).pixel_points[0]);
        assert_eq!(layer(0).overlap_counts(1), None);
        assert_eq!(layer(0).overlap_counts(2), Some((2, 3)));
        assert_eq!(layer(1).overlap_counts(0), Some((1, 3)));
        let points = match mode {
            Overlap::Equal => [(2., 2.), (-2., 2.), (0., -3.)],
            Overlap::Proportional => [(3., 0.), (0., 3.), (-3., 0.)],
        };
        let hidden = HashSet::new();
        for ((x, y), (mark, index)) in points.into_iter().zip([(0, 0), (0, 2), (1, 0)]) {
            let cursor = center + Vector::new(x, y);
            let hit = point::pick(cursor, plot, chart.scene.plot_area(), &hidden).expect("sector");
            assert_eq!(hit.target(), Target::Entry { mark, series: 0, index });
        }
        let rows = chart::cartesian_rows(
            &Theme::Light,
            &chart.scene,
            scene,
            state.domain.as_ref().expect("domain"),
            state.content_rect,
            &[(0, 0, 2)],
            &hidden,
        );
        assert_eq!(
            rows[0].format(&crate::Tooltip::default()),
            "General Mills: 13 · 2 of 3 at this point"
        );
        assert_eq!(
            rows[0].format(&crate::Tooltip::default().format(|_| "custom".into())),
            "custom"
        );
        tree.state
            .downcast_mut::<chart::State>()
            .hidden_series
            .insert("Kelloggs".into());
        chart.layout(&mut tree, &renderer, &limits);
        let plot = &tree.children[0].children[6];
        let state = plot.children[0].state.downcast_ref::<plot_area::xy::State>();
        assert_eq!(state.overlap_counts(0), Some((2, 2)));
        assert!(state.shares[0].expect("remaining category").path(center, 5.).is_some());
        assert!(state.shares[2].expect("same category").path(center, 5.).is_none());
        assert!(
            plot.children[1]
                .state
                .downcast_ref::<plot_area::xy::State>()
                .shares
                .is_empty()
        );
    }
}

#[test]
fn exact_values_on_compatible_axes_only() {
    let renderer = executor::block_on(Renderer::new(Settings::default(), Some("software"))).expect("renderer");
    let plain = xy([(0., 1.)]);
    let enabled = plain.clone().split_overlap(Overlap::Equal);
    let marks = [
        enabled.clone().into(),
        xy([(-0., 1.), (0., 1. + f64::EPSILON)])
            .split_overlap(Overlap::Equal)
            .into(),
        plain.into(),
        enabled.clone().on_geo().into(),
        enabled.clone().strip(["A"]).into(),
        enabled.clone().markers(Shape::Square).into(),
        enabled.clone().markers(Marker::new().size(10.)).into(),
        enabled.clone().size_by(crate::encoding::size_by(|_, d| d.y)).into(),
        enabled.clone().split_overlap(Overlap::Proportional).into(),
    ];
    let secondary = [enabled.into()];
    let plot = plot_area::PlotArea::<(), Renderer>::new(&marks).with_secondary(&secondary);
    let mut tree = plot.state();
    plot.shape_labels(&mut tree, &renderer, None);
    let layer = |i: usize| tree.children[i].state.downcast_ref::<plot_area::xy::State>();
    assert_eq!(layer(0).overlap_counts(0), Some((1, 2)));
    assert_eq!(layer(1).resolved_sizes, [9., 7.]);
    assert_eq!(layer(1).overlap_counts(1), None);
    for index in 2..tree.children.len() {
        assert_eq!(layer(index).overlap_counts(0), None, "layer {index}");
    }
}

#[test]
fn one_painted_sector_per_mark_with_surface_separators() {
    for theme in [Theme::Light, Theme::Dark] {
        for mode in [Overlap::Equal, Overlap::Proportional] {
            let data = cereals(mode);
            let chart = chart::chart::<(), Theme, Recorder>(&data).boxed();
            let image = Recording::new(chart, &theme, SIZE);
            let mut fills = Vec::new();
            for primitive in image.primitives() {
                let Primitive::Path(path) = primitive else { continue };
                let Paint::Fill(fill) = path.paint() else { continue };
                let Style::Solid(color) = fill.style() else { continue };
                if COLORS.contains(color) {
                    assert!(image.primitives().iter().any(|p| matches!(p, Primitive::Path(line)
                        if line.segments() == path.segments() && matches!(line.paint(), Paint::Stroke(s)
                        if s.width() == 1. && s.style() == &Style::Solid(theme.background_color())))));
                    fills.push((*color, path.bounds()));
                }
            }
            assert_eq!(fills.len(), 2);
            let [(a, first), (b, last)] = [fills[0], fills[1]];
            assert_eq!([a, b], COLORS);
            match mode {
                Overlap::Equal => {
                    assert!((first.width - 11.).abs() < 0.02);
                    assert!((first.height - last.height).abs() < 0.02);
                    assert!(first.y > last.y);
                }
                Overlap::Proportional => {
                    assert!((first.height - 7. * 2.04_f32.sqrt()).abs() < 0.02);
                    assert!(first.width > last.width && first.x > last.x);
                }
            }
        }
    }
}

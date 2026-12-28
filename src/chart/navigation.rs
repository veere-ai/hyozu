//! Keyboard targets collected from the geometry prepared during chart layout.

use crate::chart::plot_area::{self, area, bars, line, xy};
use crate::core::keyboard::key::Named;
use crate::core::widget::Tree;
use crate::core::{Point, text};
use crate::data::Datum;
use crate::mark::xy::CoordKind;
use crate::widget::renderer::geometry;

pub(super) fn targets<Message, Renderer>(
    plot: &plot_area::PlotArea<'_, Message, Renderer>,
    tree: &Tree,
    hidden: &std::collections::HashSet<String>,
) -> Vec<Point>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    let mut points = Vec::new();
    let mut discrete = Vec::new();
    let mut append = |data: &[Datum], pixels: &[Point]| {
        points.extend(data.iter().zip(pixels).filter_map(|(datum, pixel)| {
            (datum.x.is_finite() && datum.y.is_finite() && pixel.x.is_finite() && pixel.y.is_finite())
                .then_some((datum.x, *pixel))
        }));
    };
    for (series, child) in plot.series.iter().zip(&tree.children) {
        match series {
            plot_area::Series::Line(mark) if !mark.data.name().is_some_and(|name| hidden.contains(name)) => {
                let state = child.state.downcast_ref::<line::State<Renderer::Paragraph>>();
                append(&mark.data.points, &state.pixel_points);
            }
            plot_area::Series::Area(mark) => {
                let state = child.state.downcast_ref::<area::State<Renderer::Paragraph>>();
                for (series, pixels) in mark.data.series.iter().zip(&state.series_points) {
                    append(&series.points, pixels);
                }
            }
            plot_area::Series::Xy(mark) if mark.data.coord_kind != CoordKind::Geo => {
                let state = child.state.downcast_ref::<xy::State>();
                if mark.data.strip_categories().is_some() {
                    if !mark.data.name().is_some_and(|name| hidden.contains(name)) {
                        let bounds = tree.state.downcast_ref::<plot_area::State>().content_rect.expand(0.01);
                        discrete.extend(state.pixel_points.iter().copied().filter(|p| bounds.contains(*p)));
                    }
                } else {
                    append(&mark.data.points, &state.pixel_points);
                }
            }
            plot_area::Series::Waterfall(_) => {
                let state = child
                    .state
                    .downcast_ref::<plot_area::waterfall::State<Renderer::Paragraph>>();
                let visible = tree.state.downcast_ref::<plot_area::State>().content_rect;
                discrete.extend(state.rects.iter().filter_map(|rect| {
                    if !rect.width.is_finite() || !rect.height.is_finite() {
                        return None;
                    }
                    rect.intersection(&visible).map(|step| step.center())
                }));
            }
            plot_area::Series::Bars(mark) => {
                let state = child.state.downcast_ref::<bars::State<Renderer::Paragraph>>();
                for (series, rects) in mark.data.series.iter().zip(&state.series_rects) {
                    let pixels: Vec<_> = rects.iter().map(|rect| rect.center()).collect();
                    append(&series.points, &pixels);
                }
            }
            plot_area::Series::Pie(_) => {
                let st = child.state.downcast_ref::<plot_area::pie::State<Renderer::Paragraph>>();
                let r = st.inner_radius.midpoint(st.outer_radius);
                discrete.extend(st.slice_angles.iter().filter(|(a, b)| a != b).map(|(a, b)| {
                    let angle = a.midpoint(*b);
                    Point::new(st.center.0 + r * angle.cos(), st.center.1 + r * angle.sin())
                }));
            }
            plot_area::Series::Diagram(mark) if !mark.data.cartesian && !mark.data.smooth_faces => {
                let st = child
                    .state
                    .downcast_ref::<plot_area::diagram::State<Renderer::Paragraph>>();
                discrete.extend(st.category_targets(mark.data.entries().len()));
            }
            _ => {}
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| a.0 == b.0);
    points.into_iter().map(|(_, pixel)| pixel).chain(discrete).collect()
}

pub(super) fn step(key: Named, current: Option<usize>, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    match key {
        Named::Home => Some(0),
        Named::End => Some(last),
        Named::ArrowRight | Named::ArrowDown => Some(current.map_or(0, |index| index.saturating_add(1).min(last))),
        Named::ArrowLeft | Named::ArrowUp => Some(current.unwrap_or(0).saturating_sub(1).min(last)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Named, step};

    #[test]
    fn navigation_stays_within_available_targets() {
        assert_eq!(step(Named::ArrowRight, None, 3), Some(0));
        assert_eq!(step(Named::ArrowRight, Some(0), 3), Some(1));
        assert_eq!(step(Named::ArrowRight, Some(2), 3), Some(2));
        assert_eq!(step(Named::ArrowLeft, Some(0), 3), Some(0));
        assert_eq!(step(Named::Home, Some(2), 3), Some(0));
        assert_eq!(step(Named::End, Some(0), 3), Some(2));
        assert_eq!(step(Named::End, None, 0), None);
        assert_eq!(step(Named::Escape, Some(1), 3), None);
    }
}

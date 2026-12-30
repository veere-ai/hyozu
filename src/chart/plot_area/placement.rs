//! Resolve measured labels once every competing mark has projected its ink.

use super::obstacles::Field;
use super::{PlotArea, Series, State, annotation, area, bars, line, waterfall};
use crate::core::widget::Tree;
use crate::core::{Point, Rectangle, text};
use crate::line::label::Position;
use crate::widget::renderer::geometry;
use std::collections::HashSet;

enum Pass {
    Fixed,
    Captions,
    Automatic,
}

impl<'a, Message, Renderer> PlotArea<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(crate) fn place_labels(
        &self,
        tree: &mut Tree,
        obstacles: &[Rectangle],
        hidden: &HashSet<String>,
        zoomed: bool,
    ) {
        let labelled_xy = self.series.iter().any(|series| {
            matches!(series, Series::Xy(xy)
            if xy.has_labels() && !xy.data.name().is_some_and(|name| hidden.contains(name)))
        });
        let geography = self
            .series
            .iter()
            .any(|series| matches!(series, Series::Choropleth(c) if c.data.places.is_some() || c.data.scale_bar));
        let rules = self.series.iter().any(|series| matches!(series, Series::Rule(_)));
        let guides = self.series.iter().any(|series| {
            matches!(series, Series::Annotation(a) if matches!(a.data.subject, crate::annotation::Subject::Guide(_)))
        });
        let curves = self.series.iter().any(|series| match series {
            Series::Line(line) => !line.data.name().is_some_and(|name| hidden.contains(name)),
            Series::Area(area) => area.data.series.iter().any(|line| line.stroke.is_some()),
            _ => false,
        });
        let captions = rules
            && self
                .series
                .iter()
                .any(|series| matches!(series, Series::Rule(rule) if rule.data.label.is_some()));
        let needs_labels = geography
            || labelled_xy
            || captions
            || self.series.iter().any(|series| match series {
                Series::Line(line) => {
                    line.data.label.is_some() && !line.data.name().is_some_and(|name| hidden.contains(name))
                }
                Series::Bars(bars) if rules || curves => bars.data.series.iter().any(|series| series.label.is_some()),
                Series::Area(area) if rules => area.data.series.iter().any(|series| series.label.is_some()),
                Series::Waterfall(waterfall) if rules => {
                    waterfall.data.label.is_some() || waterfall.data.entries.iter().any(|entry| entry.text.is_some())
                }
                _ => false,
            });
        if !needs_labels {
            if (rules || guides) && curves {
                self.interrupt(tree, hidden, &[]);
            }
            return;
        }

        let data = tree.state.downcast_ref::<State>().content_rect;
        let bounds = Rectangle::with_size(tree.size);
        let gaps = self.gaps(tree);
        let clips = super::unbroken(if zoomed { data } else { bounds }, gaps.x, gaps.y);
        let mut field = Field::new(data, bounds, clips, obstacles);
        if rules {
            field.labels = Some(Vec::new());
        }
        for (series, child) in self.series.iter().zip(&tree.children) {
            match series {
                Series::Line(line) if !line.data.name().is_some_and(|name| hidden.contains(name)) => {
                    line.reserve(child.state.downcast_ref(), &mut field);
                }
                Series::Xy(xy)
                    if (labelled_xy || geography) && !xy.data.name().is_some_and(|name| hidden.contains(name)) =>
                {
                    xy.reserve(child, &mut field);
                }
                Series::Rule(rule) => {
                    rule.reserve(child.state.downcast_ref(), &mut field);
                }
                Series::Annotation(_) => {
                    let state = child.state.downcast_ref::<annotation::State<Renderer::Paragraph>>();
                    if let Some(placement) = state.placement {
                        reserve_annotation(&mut field, placement);
                    }
                }
                Series::Area(area) => {
                    let state = child.state.downcast_ref::<area::State<Renderer::Paragraph>>();
                    for (series, paths) in area.data.series.iter().zip(&state.series_strokes) {
                        if let Some(width) = series.stroke {
                            field.path(paths, width);
                        }
                    }
                    for (series, pixels) in area.data.series.iter().zip(&state.series_points) {
                        if let Some(marker) = &series.marker {
                            line::reserve_markers(&mut field, pixels, &series.points, marker);
                        }
                    }
                    for &rect in state.series_label_rects.iter().flatten() {
                        field.label(rect);
                    }
                }
                Series::Bars(bars) => {
                    let state = child.state.downcast_ref::<bars::State<Renderer::Paragraph>>();
                    for (i, (rects, labels)) in state.series_rects.iter().zip(&state.label_rects).enumerate() {
                        if bars
                            .data
                            .series(i)
                            .and_then(|s| s.name())
                            .is_some_and(|name| hidden.contains(name))
                        {
                            continue;
                        }
                        if captions {
                            for &rect in rects {
                                field.bar(rect);
                            }
                        }
                        for &rect in labels.iter().flatten() {
                            field.label(rect);
                        }
                    }
                }
                Series::Waterfall(_) => {
                    let state = child.state.downcast_ref::<waterfall::State<Renderer::Paragraph>>();
                    if captions {
                        for &rect in &state.rects {
                            field.bar(rect);
                        }
                    }
                    for &rect in state.label_rects.iter().flatten() {
                        field.label(rect);
                    }
                }
                _ => {}
            }
        }

        // Stable source order within a priority. Even a later series' path
        // already participates when the first label chooses its position.
        for pass in [Pass::Fixed, Pass::Captions, Pass::Automatic] {
            for (series, child) in self.series.iter().zip(&mut tree.children) {
                match (series, &pass) {
                    (Series::Bars(_), Pass::Fixed) if curves => {
                        let state = child.state.downcast_mut::<bars::State<Renderer::Paragraph>>();
                        for (i, labels) in state.label_rects.iter().enumerate() {
                            for (j, label) in labels.iter().enumerate() {
                                if label.is_some_and(|rect| field.over_stroke(rect)) {
                                    state.crossed.insert((i, j));
                                }
                            }
                        }
                    }
                    (Series::Rule(rule), Pass::Captions) => {
                        rule.place(child.state.downcast_mut(), &mut field);
                    }
                    (Series::Xy(xy), Pass::Captions) if !xy.data.name().is_some_and(|name| hidden.contains(name)) => {
                        xy.place_summaries(child, &mut field);
                    }
                    (Series::Xy(xy), Pass::Fixed | Pass::Automatic) => {
                        let Some(label) = xy.data.data_label() else {
                            continue;
                        };
                        if (label.position == Position::Auto) == matches!(pass, Pass::Automatic)
                            && !xy.data.name().is_some_and(|name| hidden.contains(name))
                        {
                            xy.place(child, &mut field);
                        }
                    }
                    (Series::Line(line), Pass::Fixed | Pass::Automatic) => {
                        let Some(label) = &line.data.label else {
                            continue;
                        };
                        if (label.position == Position::Auto) == matches!(pass, Pass::Automatic)
                            && !line.data.name().is_some_and(|name| hidden.contains(name))
                        {
                            line.place(child.state.downcast_mut(), &mut field);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Context names have the lowest priority. Respect even later
        // series' marks and authored labels before placing them.
        if geography {
            for (series, child) in self.series.iter().zip(&mut tree.children) {
                if let Series::Choropleth(c) = series {
                    c.place(child.state.downcast_mut(), &mut field);
                }
            }
        }
        if rules || guides {
            self.interrupt(tree, hidden, field.labels.as_deref().unwrap_or_default());
        }
    }

    fn interrupt(&self, tree: &mut Tree, hidden: &HashSet<String>, labels: &[Rectangle]) {
        let mut markers = Vec::new();
        for (series, child) in self.series.iter().zip(&tree.children) {
            if let Series::Line(line) = series
                && !line.data.name().is_some_and(|name| hidden.contains(name))
            {
                markers.extend(line.footprints(child.state.downcast_ref()));
            }
        }
        for (series, child) in self.series.iter().zip(&mut tree.children) {
            match series {
                Series::Rule(rule) => rule.interrupt(child.state.downcast_mut(), labels, &markers),
                Series::Annotation(a) => a.interrupt(child.state.downcast_mut(), &markers),
                _ => {}
            }
        }
    }
}

fn reserve_annotation(field: &mut Field, placement: annotation::Placement) {
    use annotation::Route;
    field.reserve(placement.note);
    match placement.route {
        Some(Route::Line { from, to }) => field.stroke(from, to, 1.),
        Some(Route::Elbow { from, corner, to }) => {
            field.stroke(from, corner, 1.);
            field.stroke(corner, to, 1.);
        }
        Some(Route::Curve { from, control, to }) => {
            // Subdivide the projected Bézier until the chord error is
            // under half a pixel. Include that error in the protected ink.
            let curvature = (from.x - 2. * control.x + to.x).hypot(from.y - 2. * control.y + to.y);
            let steps = (curvature / 2.).sqrt().ceil().clamp(1., 256.) as usize;
            let mut previous = from;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let axis = |a, b, c| (1. - t) * (1. - t) * a + 2. * (1. - t) * t * b + t * t * c;
                let point = Point::new(axis(from.x, control.x, to.x), axis(from.y, control.y, to.y));
                field.stroke(previous, point, 2.);
                previous = point;
            }
        }
        None => {}
    }
}

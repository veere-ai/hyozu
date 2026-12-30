use super::{Scene, design, geometry, hover, plot_area, text};
use crate::core::widget::Tree;
use crate::mark::rule::RuleOrientation;

impl<Message, Renderer> Scene<'_, Message, Renderer>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    /// A threshold is context for every category. Use the actual painted rule,
    /// including its plane, so clipped lines and category events do not leak in.
    pub(in crate::chart) fn append_references(
        &self,
        rows: &mut Vec<hover::Label>,
        tree: &Tree,
        design: &dyn design::Design,
    ) {
        let start = rows.len();
        let horizontal = self.plot_area.horizontal_values();
        let states = &tree.children[6].children;
        for (index, (series, state)) in self.plot_area.series.iter().zip(states).enumerate() {
            let plot_area::Series::Rule(mark) = series else {
                continue;
            };
            let Some((rule, color)) = mark.visible(state, design) else {
                continue;
            };
            if horizontal != (rule.orientation == RuleOrientation::Vertical) {
                continue;
            }
            let Some(caption) = rule
                .label
                .as_deref()
                .filter(|label| !label.trim().is_empty())
                .or(rule.legend_label.as_deref())
            else {
                continue;
            };
            let value = if let Some(amount) = &rule.formatted {
                amount.clone()
            } else if caption == rule.value.to_string() {
                caption.to_owned()
            } else {
                self.axis_value(horizontal, index, rule.value)
                    .or_else(|| self.mark_value_format(index).map(|format| format(&rule.value)))
                    .unwrap_or_else(|| rule.value.to_string())
            };
            let name = (caption != value).then_some(caption);
            if rows[start..]
                .iter()
                .any(|row| row.name.as_deref() == name && row.value == value)
            {
                continue;
            }
            rows.push(hover::Label {
                name: name.map(str::to_owned),
                value,
                color,
                reference: true,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Scene;
    use crate::core::{Size, Theme, layout};

    #[test]
    fn thresholds_follow_visible_value_axes_and_keep_the_authored_reading_once() {
        let floor = crate::rule(2.5).legend_label("Floor").formatted_value("£2.50");
        let data = crate::data(vec![
            crate::line([0., 8.]).with_name("Current").into(),
            floor.clone().into(),
            crate::rule(0.).label("Zero").into(),
            crate::rule(2.).label("2").into(),
            crate::rule(20.).label("Clipped").into(),
            crate::rule(1.).vertical().label("Event").into(),
            crate::rule(3.).width(0.).label("Invisible").into(),
            crate::rule(4.).into(),
        ])
        .secondary(vec![
            crate::line([0., 6.]).with_name("Other").into(),
            floor.into(),
            crate::rule(0.125).label("Rate").into(),
        ])
        .y_axis(|axis| axis.labels(|v: f64| format!("£{v:.1}")))
        .y_axis_bounds(-1., 10.)
        .right_axis(|axis| axis.labels(|v: f64| format!("{:.1}%", v * 100.)));
        let keys = super::super::legend_entries_for(&data);
        assert_eq!(keys.entries[1].name, "Floor £2.50");
        let mut scene = Scene::<(), ()>::new(&data);
        let mut tree = scene.state();
        scene.layout(
            &mut tree,
            &(),
            &layout::Limits::new(Size::ZERO, Size::new(460., 300.)),
            None,
            &Default::default(),
        );
        let mut rows = Vec::new();
        scene.append_references(&mut rows, &tree, &Theme::Light);
        assert!(rows.iter().all(|row| row.reference));
        let text: Vec<_> = rows
            .iter()
            .map(|row| (row.name.as_deref(), row.value.as_str()))
            .collect();
        assert_eq!(text, [
            (Some("Floor"), "£2.50"),
            (Some("Zero"), "£0.0"),
            (None, "2"),
            (Some("Rate"), "12.5%")
        ]);
    }
}

//! An independent view of a chart's configured series legend.

use crate::Design;
use crate::core::widget::{self, Tree, tree};
use crate::core::{Layout, Length, Rectangle, Size, Vector, Widget, layout, mouse, renderer, text};
use crate::widget::renderer::geometry;

use super::Chart;

struct Panel<T>(T);

impl<T> widget::Meta for Panel<T> {}

impl<'a, Message, D, Theme, Renderer> Chart<'a, Message, D, Theme, Renderer>
where
    D: Design + Clone,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Hides the series legend in this view without modifying the data or scale legends.
    pub fn without_legend(mut self) -> Self {
        self.scene.remove_legend();
        self
    }

    /// Shows just the configured series legend in the chart's frame.
    ///
    /// Apply sizing, design and padding before this call. The standalone
    /// legend is passive and draws an empty frame if no legend is configured.
    pub fn legend_only(self) -> impl Widget<Message, Theme, Renderer>
    where
        Theme: Design,
    {
        Panel(self)
    }
}

impl<Message, D, Theme, Renderer> Widget<Message, Theme, Renderer> for Panel<Chart<'_, Message, D, Theme, Renderer>>
where
    D: Design + Clone,
    Theme: Design,
    Renderer: text::Renderer + geometry::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Panel<Renderer::Paragraph>>()
    }

    fn size(&self) -> Size<Length> {
        self.0.size()
    }

    fn diff(&mut self, tree: &mut Tree) {
        match self.0.scene.legend() {
            Some(legend) if tree.children.is_empty() => tree.children.push(legend.state()),
            Some(legend) => legend.diff(&mut tree.children[0]),
            None => tree.children.clear(),
        }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) {
        let chart = &self.0;
        let Some(legend) = chart.scene.legend() else {
            tree.size = layout::atomic(limits, chart.width, chart.height);
            return;
        };
        let design = chart.design.as_deref().map(|d| d as &dyn Design);
        layout::positioned(
            tree,
            limits,
            chart.width,
            chart.height,
            chart.padding,
            |child, limits| {
                legend.layout(child, renderer, limits, design);
                child.size
            },
            |content, available| {
                Vector::new(
                    (available.width - content.width).max(0.) / 2.,
                    (available.height - content.height).max(0.) / 2.,
                )
            },
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let chart = &self.0;
        let design: &dyn Design = match chart.design.as_deref() {
            Some(d) => d,
            None => theme,
        };
        let style = (chart.style)(design);
        super::draw_background(renderer, &style, layout.bounds());
        let Some(legend) = chart.scene.legend() else { return };
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        let Some((layout, child)) = layout.iter(&tree.children).next() else {
            return;
        };
        let palette = chart.scene.resolve_palette(design);
        renderer.with_layer(clip, |renderer| {
            legend.draw_keys(
                child,
                renderer,
                design,
                style.corners,
                layout,
                None,
                &clip,
                &palette,
                &Default::default(),
            );
        });
    }
}

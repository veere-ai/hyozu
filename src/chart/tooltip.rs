//! Lift the built-in reading above host chrome while keeping guides on the plot.
pub(super) mod card;

use super::{Padding, Rectangle, Scene, Size, State, Tree, design, geometry, mouse, overlay, plot_area};

#[derive(Debug, Clone, Copy)]
pub(super) enum Layer {
    Inline,
    Guides,
    Overlay { bottom: f32 },
}

impl Layer {
    pub(super) fn guides(self) -> bool {
        !matches!(self, Self::Overlay { .. })
    }

    pub(super) fn reading(self) -> bool {
        !matches!(self, Self::Guides)
    }

    /// Prefer the chart. Escape along a constrained axis only when the box
    /// cannot fit. A chart scrolled to the top can leave more room below it.
    pub(super) fn bounds(self, chart: Rectangle, window: Rectangle, size: Size) -> Rectangle {
        let Self::Overlay { bottom } = self else {
            return chart;
        };
        let lower = chart.y + chart.height;
        let top = (lower - bottom).clamp(0., window.height);
        let room = if top >= size.height || top >= window.height - lower {
            Rectangle { height: top, ..window }
        } else {
            Rectangle {
                y: lower,
                height: window.height - lower,
                ..window
            }
        };
        let Some(mut preferred) = room.intersection(&chart) else {
            return room;
        };
        if preferred.width < size.width {
            preferred.x = room.x;
            preferred.width = room.width;
        }
        if preferred.height < size.height {
            preferred.y = room.y;
            preferred.height = room.height;
        }
        preferred
    }
}

/// A draw-only overlay. The default iced interaction and update handlers
/// leave all pointer events with the chart and the surrounding controls.
pub(super) struct Portal<'a, 'b, Message, Renderer>
where
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    pub(super) scene: &'b Scene<'a, Message, Renderer>,
    pub(super) design: Option<&'b dyn design::Design>,
    pub(super) tree: &'b Tree,
    pub(super) bounds: Rectangle,
    pub(super) padding: Padding,
    pub(super) window: Size,
    pub(super) bottom: f32,
}

impl<Message, Theme, Renderer> overlay::Overlay<Message, Theme, Renderer> for Portal<'_, '_, Message, Renderer>
where
    Theme: design::Design,
    Renderer: crate::core::text::Renderer + geometry::Renderer,
{
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        _defaults: &crate::core::renderer::Style,
        cursor: mouse::Cursor,
    ) {
        let state = self.tree.state.downcast_ref::<State>();
        let scene_tree = &self.tree.children[0];
        let plot = scene_tree.children[6].state.downcast_ref::<plot_area::State>();
        if let (Some(hover), Some(config), Some(domain)) = (&state.hover, self.scene.tooltip(), &plot.domain) {
            super::draw_tooltip_overlay(
                renderer,
                self.design.unwrap_or(theme),
                self.bounds,
                self.padding,
                self.scene.plot_area_offset(),
                domain,
                plot.content_rect,
                hover,
                config,
                self.scene,
                scene_tree,
                &Rectangle::with_size(self.window),
                cursor,
                Layer::Overlay { bottom: self.bottom },
                Default::default(),
                &state.hidden_series,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::core::renderer::{Headless, Settings};
    use crate::core::widget::Tree;
    use crate::core::{
        Color, Event, Layout, Rectangle, Renderer as _, Shell, Size, Theme, Vector, Widget, layout, mouse, shell, text,
        window,
    };
    use crate::widget::Renderer;
    use iced::futures::executor;

    #[test]
    fn bottom_slice_reading_clears_the_footer_after_scroll() {
        type Paragraph = <Renderer as text::Renderer>::Paragraph;
        let mut renderer = executor::block_on(Renderer::new(Settings::default(), Some("software"))).expect("software");
        let data = crate::data(crate::pie(vec![
            crate::pie::slice(41.),
            crate::pie::slice(39.).name("West"),
            crate::pie::slice(20.),
        ]))
        .animate(false);
        let mut chart = crate::donut::<(), Theme, Renderer>(&data)
            .width(380)
            .height(168)
            .tooltip_overlay(42.);
        let mut tree = Tree::new(&chart);
        chart.diff(&mut tree);
        let window = Size::new(420., 360.);
        let viewport = Rectangle::with_size(window);
        chart.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, window));
        let layout = Layout::new(tree.size).move_to((20., 165.));
        let (scene, scene_tree) = layout.iter(&tree.children).next().expect("scene");
        let (plot, plot_tree) = scene.iter(&scene_tree.children).nth(6).expect("plot");
        let ring = plot_tree.children[0]
            .state
            .downcast_ref::<super::plot_area::pie::State<Paragraph>>();
        let position =
            plot.bounds().position() + Vector::new(ring.center.0 - 10., ring.center.1 + ring.outer_radius * 0.87);
        let mut bus = shell::Bus::new();
        let mut shell = Shell::new(&window::Headless, shell::Waker::noop(), &mut bus);
        chart.update(
            &mut tree,
            &Event::Mouse(mouse::Event::CursorMoved { position }),
            layout,
            mouse::Cursor::Available(position),
            &renderer,
            &mut shell,
            &viewport,
        );
        let translation = Vector::new(0., -120.);
        let height = tree.size.height;
        let overlays = chart.overlay(&mut tree, layout, &renderer, &viewport, translation, window);
        let [overlay] = overlays.as_slice() else {
            panic!("expected one floating reading")
        };
        let tip = overlay.as_overlay();
        let cursor = mouse::Cursor::Available(position + translation);
        assert_eq!(tip.mouse_interaction(cursor, &renderer), mouse::Interaction::None);
        renderer.reset(viewport);
        tip.draw(&mut renderer, &Theme::Light, &Default::default(), cursor);
        let pixels = renderer.screenshot(Size::new(420, 360), 1., Color::BLACK);
        let end = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .rposition(|p| *p != [0, 0, 0, 255])
            .expect("visible reading")
            / 420;
        let edge = (layout.bounds().y + translation.y + height - 42.) as usize;
        assert!((edge - 5..edge).contains(&end), "bottom {end}, footer {edge}");
    }
}

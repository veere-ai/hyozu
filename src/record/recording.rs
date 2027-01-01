use std::time::Duration;

use crate::core::time::Instant;
use crate::core::widget::Tree;
use crate::core::{
    Element, Event, Layout, Point, Rectangle, Shell, Size, Widget, layout, mouse, renderer, shell, window,
};

use super::plot::Plots;
use super::{CategoryAxis, Hit, NumericAxis, Primitive, Recorder, Strip, Unrecorded};

/// What a widget draws at rest, as vector primitives in paint order.
///
/// Coordinates are logical pixels with the origin at the widget's top left
/// corner and y pointing down, as on screen.
#[derive(Debug, Clone)]
pub struct Recording {
    size: Size,
    primitives: Vec<Primitive>,
    labels: Vec<Rectangle>,
    plots: Plots,
}

impl Recording {
    /// Lays out `element` in `size`, lets its animations settle, and
    /// records one draw of it themed by `theme`.
    ///
    /// The element is the same composition the screen draws, built for
    /// the [`Recorder`] instead of iced's renderer.
    pub fn new<'a, Message, Theme>(
        mut element: Element<'a, Message, Theme, Recorder>,
        theme: &Theme,
        size: Size,
    ) -> Self {
        let viewport = Rectangle::with_size(size);
        let mut recorder = Recorder::new(viewport);
        let limits = layout::Limits::new(Size::ZERO, size);
        let mut tree = Tree::new(&element);
        element.diff(&mut tree);
        element.layout(&mut tree, &recorder, &limits);

        // Animated marks start their sweep on the first redraw and finish
        // it by the second, long after.
        let start = Instant::now();
        let laid_out = Layout::new(tree.size);
        for now in [start, start + Duration::from_secs(3600)] {
            let mut bus = shell::Bus::new();
            let mut shell = Shell::new(&window::Headless, shell::Waker::noop(), &mut bus);
            element.update(
                &mut tree,
                &Event::Window(window::Event::RedrawRequested(now)),
                laid_out,
                mouse::Cursor::Unavailable,
                &recorder,
                &mut shell,
                &viewport,
            );
        }
        element.layout(&mut tree, &recorder, &limits);

        element.draw(
            &tree,
            &mut recorder,
            theme,
            &renderer::Style::default(),
            Layout::new(tree.size),
            mouse::Cursor::Unavailable,
            &viewport,
        );

        let (primitives, labels, plots) = recorder.finish();
        Self {
            size,
            primitives,
            labels,
            plots,
        }
    }

    /// The size the widget was laid out in.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Every primitive, in paint order.
    pub fn primitives(&self) -> &[Primitive] {
        &self.primitives
    }

    /// Visible paragraph bounds from the chart's data-label layer after
    /// placement and clipping, in recording coordinates. Each label contributes
    /// one box regardless of font runs. Axes, titles and legends are excluded.
    pub fn data_label_bounds(&self) -> &[Rectangle] {
        &self.labels
    }

    /// A requested column of horizontal bar values did not fit in this viewport.
    pub fn column_clipped(&self) -> bool {
        self.plots.column_clipped
    }

    /// A stack withheld a nonempty slot reading or drew an explicitly
    /// requested inside label outside its own segment. Excludes unselected
    /// observations, blank readings and automatic counts omitted for fit.
    #[must_use]
    pub fn bar_readings_overflow(&self) -> bool {
        self.plots.bar_readings_overflow
    }

    /// A visible text callout exceeded its plot area or covered the anchor
    /// of a requested connector. The measured note includes padding and icons.
    #[must_use]
    pub fn callout_overflow(&self) -> bool {
        self.plots.callout_overflow
    }

    /// At least one bottom axis withheld all its requested rows because
    /// the readings or headings could not be placed without overlap.
    #[must_use]
    pub fn data_rows_overflow(&self) -> bool {
        self.plots.data_rows_overflow
    }

    /// Labeled scalar guides in draw order, one group per axis.
    /// Excludes time, index, category and explicitly named axes.
    pub fn numeric_axes(&self) -> &[NumericAxis] {
        &self.plots.axes
    }

    /// Labeled category and explicitly named guides in draw order.
    pub fn category_axes(&self) -> &[CategoryAxis] {
        &self.plots.categories
    }

    /// Strip series in draw order, with each visible marker's original category index.
    pub fn strips(&self) -> &[Strip] {
        &self.plots.strips
    }

    /// Projected geographic marker centers and diameters in recording pixels,
    /// in paint order. Excludes hidden series and centers outside the map or clip.
    pub fn map_points(&self) -> &[(Point, f32)] {
        &self.plots.map_points
    }

    /// Visible data rectangles in recording coordinates, one per chart panel.
    /// These exclude the axis gutters, legend and space reserved for labels.
    pub fn plot_bounds(&self) -> &[Rectangle] {
        &self.plots.bounds
    }

    /// Bar rectangles and line and area hover targets in recording coordinates.
    /// A bar spanning an axis break contributes one hit per visible piece.
    pub fn plot_hits(&self) -> &[Hit] {
        &self.plots.hits
    }

    /// The regions drawn by means the recording can't hold.
    pub fn unrecorded(&self) -> impl Iterator<Item = &Unrecorded> {
        self.primitives.iter().filter_map(|primitive| match primitive {
            Primitive::Unrecorded(unrecorded) => Some(unrecorded),
            _ => None,
        })
    }
}

impl<'a> IntoIterator for &'a Recording {
    type Item = &'a Primitive;
    type IntoIter = std::slice::Iter<'a, Primitive>;

    fn into_iter(self) -> Self::IntoIter {
        self.primitives.iter()
    }
}

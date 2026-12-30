mod key;

pub use key::Signature;

use std::collections::HashSet;

use crate::core::border::Radius;
use crate::core::layout::Limits;
use crate::core::text::paragraph;
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size, text};
use crate::data::legend::{Anchor, Orientation};
use crate::data::mark::{LegendEntry, LegendSwatch};
use crate::line::LineStyle;
use crate::mark::bar::Direction;
use crate::scale;
use crate::widget::canvas::{Frame, LineCap, LineDash, Path, Stroke};
use crate::widget::renderer::geometry;

/// Gap between swatch and text label.
const SWATCH_TEXT_GAP: f32 = 4.0;
/// Gap between entries.
const ENTRY_GAP: f32 = 16.0;
/// Gap between the name column and the value column when in table mode.
const COLUMN_GAP: f32 = 12.0;
/// Vertical padding above/below the legend.
const PADDING_V: f32 = 4.0;
/// Square swatch size as a proportion of font size.
const SWATCH_SCALE: f32 = 0.85;
/// Line swatch width as a proportion of font size — wider than a square so the
/// stroke actually reads as a line rather than a dash.
const LINE_SWATCH_SCALE: f32 = 2.0;
/// Hatched swatch size as a proportion of font size — larger than a solid
/// square so a few hatch lines fit inside it.
const PATTERN_SWATCH_SCALE: f32 = 1.2;
/// Most a hatch's line spacing may span of its swatch, so at least a few
/// lines show however sparse the series' hatch is.
const PATTERN_SWATCH_SPACING: f32 = 0.4;
/// Default font size for legend text (2px smaller than default 12.0 label size).
const DEFAULT_FONT_SIZE: f32 = 10.0;

/// State for a Legend — stores measured text widths and row assignments.
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Measured name widths for each entry.
    pub widths: Vec<f32>,
    /// Measured value-column widths for each entry. Same length as `widths`;
    /// entries with `value: None` get `0.0`. Only populated meaningfully when
    /// `table_mode` is true.
    pub value_widths: Vec<f32>,
    /// Scratch paragraph for measurement.
    paragraph: paragraph::Plain<P>,
    /// Row assignments: each row contains (entry_index, x_offset_within_row) pairs.
    pub rows: Vec<Vec<(usize, f32)>>,
    /// Row widths (total content width per row, used by draw to align rows).
    pub row_widths: Vec<f32>,
    /// Maximum name-column width across entries when `table_mode` is true.
    /// `0.0` in single-column mode.
    pub name_column_width: f32,
    /// Maximum value-column width across entries when `table_mode` is true.
    /// `0.0` in single-column mode.
    pub value_column_width: f32,
    /// Whether the legend is in two-column table mode. Set in `layout` from
    /// `entries.iter().any(|e| e.value.is_some())`; `draw` reads it without
    /// rescanning entries.
    pub table_mode: bool,
    /// Absolute-pixel bounding rect for each entry (indexed by entry index),
    /// cached on the last `draw()` call. Used for legend click hit-testing.
    pub entry_rects: Vec<Option<Rectangle>>,
    /// Per-entry formatted value strings. Computed in `layout` by walking
    /// the precedence chain (legend override → entry's mark/data scale →
    /// default); read in `draw` to keep that pass O(1) per entry.
    pub formatted_values: Vec<Option<String>>,
}

/// Bar keys are large enough to distinguish a hatch at normal text sizes.
/// Their silhouette stays the same in a standalone or shared legend.
fn bar_side(font_size: f32) -> f32 {
    (font_size * 1.1).clamp(12., 16.)
}

fn key_radius(side: f32, end: f32) -> f32 {
    if end > 0. { side * 0.25 } else { 0. }
}

/// A Legend displays a key for the chart's data series.
pub struct Legend<'a, Message, Renderer>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    entries: Vec<LegendEntry>,
    /// Explicit bar, line and area colors use display roles. A square swatch alone
    /// cannot distinguish a bar from a pie slice or a map marker.
    pub(super) role_colors: Vec<bool>,
    pub(super) bars: Vec<Option<Direction>>,
    /// Source series palette slots. Display-only color keys have no slot.
    pub(super) slots: Vec<Option<usize>>,
    anchor: Anchor,
    orientation: Orientation,
    text: crate::text::Style,
    wrap: bool,
    interactive: bool,
    /// Highest-precedence override for the legend's value column,
    /// borrowed from the active `legend::Config`.
    legend_value_format: Option<scale::Format<f64>>,
    /// Per-entry resolved fallback chain (mark override → data scale).
    /// Same length as `entries`. `None` means walk to the built-in
    /// default.
    entry_value_format: Vec<Option<scale::Format<f64>>>,
    _marker: std::marker::PhantomData<(Message, &'a Renderer)>,
}

impl<'a, Message, Renderer> Legend<'a, Message, Renderer>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new Legend from entries and configuration.
    ///
    /// `entry_value_format` carries each entry's resolved
    /// mark-override-or-data-scale format closure (matching
    /// `entries.len()`). The legend layout walks
    /// `legend_value_format` (highest precedence) → entry slot →
    /// [`scale::default_f64_format`] when formatting the value column.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        entries: Vec<LegendEntry>,
        anchor: Anchor,
        orientation: Orientation,
        text: crate::text::Style,
        wrap: bool,
        interactive: bool,
        legend_value_format: Option<scale::Format<f64>>,
        entry_value_format: Vec<Option<scale::Format<f64>>>,
    ) -> Self {
        debug_assert_eq!(entries.len(), entry_value_format.len());
        Self {
            entries,
            role_colors: Vec::new(),
            bars: Vec::new(),
            slots: Vec::new(),
            anchor,
            orientation,
            text,
            wrap,
            interactive,
            legend_value_format,
            entry_value_format,
            _marker: std::marker::PhantomData,
        }
    }

    fn slot(&self, index: usize) -> Option<usize> {
        self.slots.get(index).copied().unwrap_or(Some(index))
    }

    fn key_width(&self, index: usize, font_size: f32) -> f32 {
        if self.bars.get(index).is_some_and(Option::is_some) {
            bar_side(font_size)
        } else {
            swatch_width(&self.entries[index].swatch, font_size)
        }
    }

    fn row_height(&self, size: f32) -> f32 {
        let line = size + PADDING_V * 2.;
        if self.bars.iter().any(Option::is_some) {
            line.max(bar_side(size) + 2.)
        } else {
            line
        }
    }

    /// Returns the anchor of this legend.
    pub fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// Returns the orientation of this legend.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Returns whether this legend is click-interactive.
    pub fn interactive(&self) -> bool {
        self.interactive
    }

    /// Returns the entries on this legend.
    pub fn entries(&self) -> &[LegendEntry] {
        &self.entries
    }

    /// Returns true if this legend flows horizontally.
    fn is_horizontal(&self) -> bool {
        matches!(self.orientation, Orientation::Horizontal)
    }

    /// Returns the alignment of rows inside the legend box, along the
    /// flow direction. `0.0` = start, `0.5` = center, `1.0` = end.
    ///
    /// Only horizontal legends use this — vertical legends stack one
    /// entry per row, left-aligned inside the column.
    fn alignment(&self) -> f32 {
        if !self.is_horizontal() {
            return 0.0;
        }
        match self.anchor {
            Anchor::TopLeft | Anchor::BottomLeft | Anchor::Left => 0.0,
            Anchor::Top | Anchor::Bottom => 0.5,
            Anchor::TopRight | Anchor::BottomRight | Anchor::Right => 1.0,
        }
    }

    /// Returns the initial tree state for this Legend.
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                widths: Vec::new(),
                value_widths: Vec::new(),
                paragraph: paragraph::Plain::default(),
                rows: Vec::new(),
                row_widths: Vec::new(),
                name_column_width: 0.0,
                value_column_width: 0.0,
                table_mode: false,
                entry_rects: Vec::new(),
                formatted_values: Vec::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Legend state.
    pub(super) fn diff(&self, _tree: &mut Tree) {}

    /// Layout the legend.
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &Limits,
        design: Option<&dyn crate::design::Design>,
    ) {
        if self.entries.is_empty() {
            {
                let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
                state.entry_rects.clear();
                state.value_widths.clear();
                state.formatted_values.clear();
                state.name_column_width = 0.0;
                state.value_column_width = 0.0;
                state.table_mode = false;
            }
            tree.size = Size::ZERO;
            return;
        }

        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();

        // Per-chart legend style wins, then the design's `legend_text()`
        // default, then the renderer/library fallback (10px). On `None` this
        // collapses to `renderer.font()` / `DEFAULT_FONT_SIZE`,
        // matching the historical default and the draw() path.
        let base_font = design
            .map(|d| d.legend_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let base_size = design
            .and_then(|d| d.legend_text().size)
            .map(|p| p.0)
            .unwrap_or(DEFAULT_FONT_SIZE);
        let label_font = self.text.resolved_font(base_font);
        let font_size = self.text.resolved_size(base_size);
        let table_mode = self.entries.iter().any(|e| e.value.is_some());
        state.table_mode = table_mode;

        // Resolve the value column's text via the precedence chain.
        // legend.value_format → entry's resolved (mark-or-data) format →
        // built-in default. Cached on `state.formatted_values` so the
        // measurement pass below and `draw` both read pre-formatted
        // strings without touching the closures again.
        state.formatted_values.clear();
        for (i, entry) in self.entries.iter().enumerate() {
            let formatted = entry.value.map(|raw| {
                if let Some(legend_fmt) = &self.legend_value_format {
                    legend_fmt(&raw)
                } else if let Some(entry_fmt) = self.entry_value_format.get(i).and_then(|f| f.as_ref()) {
                    entry_fmt(&raw)
                } else {
                    scale::default_f64_format(raw)
                }
            });
            state.formatted_values.push(formatted);
        }

        // Measure each entry's name width.
        state.widths.clear();
        for entry in &self.entries {
            let _ = state.paragraph.update(text::Text {
                content: entry.name.as_str(),
                bounds: Size::INFINITE,
                size: font_size.into(),
                line_height: text::LineHeight::default(),
                font: label_font,
                align_x: text::Alignment::Left,
                align_y: crate::core::alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::default(),
                hint_factor: renderer.hint_factor(),
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });
            state.widths.push(state.paragraph.min_width());
        }

        // Measure each entry's value width when in table mode; entries
        // without a value contribute `0.0`. In single-column mode, the
        // vector is cleared and the column-width fields stay at `0.0` so
        // downstream layout/draw paths remain byte-equivalent.
        state.value_widths.clear();
        if table_mode {
            for i in 0..state.formatted_values.len() {
                // Re-fetch each iteration — the iterator binding would
                // hold an immutable borrow across the &mut update below.
                let width = if let Some(content) = state.formatted_values[i].clone() {
                    let _ = state.paragraph.update(text::Text {
                        content: content.as_str(),
                        bounds: Size::INFINITE,
                        size: font_size.into(),
                        line_height: text::LineHeight::default(),
                        font: label_font,
                        align_x: text::Alignment::Left,
                        align_y: crate::core::alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                        ellipsis: text::Ellipsis::default(),
                        hint_factor: renderer.hint_factor(),
                        font_features: Vec::new(),
                        font_variations: Vec::new(),
                        letter_spacing: Default::default(),
                        weight: None,
                    });
                    state.paragraph.min_width()
                } else {
                    0.0
                };
                state.value_widths.push(width);
            }
            state.name_column_width = state.widths.iter().copied().fold(0.0, f32::max);
            state.value_column_width = state.value_widths.iter().copied().fold(0.0, f32::max);
        } else {
            state.name_column_width = 0.0;
            state.value_column_width = 0.0;
        }

        // Compute entry widths (swatch + gap + text). In table mode, every
        // row reserves the same name and value columns so values right-align
        // cleanly; in single-column mode each entry hugs its own name width.
        let entry_widths: Vec<f32> = if table_mode {
            let name_col = state.name_column_width;
            let value_col = state.value_column_width;
            (0..self.entries.len())
                .map(|i| self.key_width(i, font_size) + SWATCH_TEXT_GAP + name_col + COLUMN_GAP + value_col)
                .collect()
        } else {
            state
                .widths
                .iter()
                .enumerate()
                .map(|(i, tw)| self.key_width(i, font_size) + SWATCH_TEXT_GAP + tw)
                .collect()
        };

        let row_height = self.row_height(font_size);

        let (size, box_width) = if self.is_horizontal() {
            // Horizontal wrapping layout
            let available_width = limits.bounds().width;
            state.rows.clear();
            state.row_widths.clear();

            let mut current_row: Vec<(usize, f32)> = Vec::new();
            let mut row_x = 0.0_f32;

            for (i, &ew) in entry_widths.iter().enumerate() {
                let needed = if current_row.is_empty() { ew } else { ENTRY_GAP + ew };

                if self.wrap && !current_row.is_empty() && row_x + needed > available_width {
                    // Wrap: flush current row
                    state.row_widths.push(row_x);
                    state.rows.push(std::mem::take(&mut current_row));
                    row_x = 0.0;
                }

                let x_offset = if current_row.is_empty() { 0.0 } else { row_x + ENTRY_GAP };
                current_row.push((i, x_offset));
                row_x = x_offset + ew;
            }
            // Flush last row
            if !current_row.is_empty() {
                state.row_widths.push(row_x);
                state.rows.push(current_row);
            }

            let num_rows = state.rows.len().max(1);
            let total_height = num_rows as f32 * row_height;

            // A detached key can share a row with a title. Shrink to the
            // widest measured row when the parent requests compression.
            let intrinsic = state.row_widths.iter().copied().fold(0., f32::max);
            let width = limits.resolve_width(crate::core::Length::Fill, intrinsic);
            (Size::new(width, total_height), width)
        } else {
            // Vertical stacked layout
            state.rows.clear();
            state.row_widths.clear();

            for (i, &ew) in entry_widths.iter().enumerate() {
                state.rows.push(vec![(i, 0.0)]);
                state.row_widths.push(ew);
            }

            let max_width = entry_widths.iter().copied().fold(0.0_f32, f32::max);
            let total_height = self.entries.len() as f32 * row_height;

            (Size::new(max_width + ENTRY_GAP, total_height), max_width + ENTRY_GAP)
        };

        // Compute entry bounds relative to the legend's own origin (0, 0).
        // The widget adds the legend's final layout position at hit-test time.
        // In table mode, the rect spans the full row (swatch through end of
        // value column) so a click anywhere on the row hits the entry.
        let alignment = self.alignment();
        let name_col = state.name_column_width;
        let value_col = state.value_column_width;
        let mut entry_rects: Vec<Option<Rectangle>> = vec![None; self.entries.len()];
        for (row_idx, row) in state.rows.iter().enumerate() {
            let row_width = state.row_widths.get(row_idx).copied().unwrap_or(0.0);
            let row_y = row_idx as f32 * row_height + (row_height - font_size) / 2.;
            let row_start_x = if self.is_horizontal() {
                (box_width - row_width).max(0.0) * alignment
            } else {
                0.0
            };
            for &(entry_idx, x_offset) in row {
                if self.slot(entry_idx).is_none() {
                    continue;
                }
                let sw = self.key_width(entry_idx, font_size);
                let width = if table_mode {
                    sw + SWATCH_TEXT_GAP + name_col + COLUMN_GAP + value_col
                } else {
                    let text_width = state.widths.get(entry_idx).copied().unwrap_or(0.0);
                    sw + SWATCH_TEXT_GAP + text_width
                };
                let height = if self.bars.get(entry_idx).is_some_and(Option::is_some) {
                    sw.max(font_size)
                } else {
                    font_size
                };
                entry_rects[entry_idx] = Some(Rectangle {
                    x: row_start_x + x_offset,
                    y: row_y + (font_size - height) / 2.,
                    width,
                    height,
                });
            }
        }
        state.entry_rects = entry_rects;

        tree.size = size;
    }

    /// Draws the legend.
    #[allow(clippy::too_many_arguments)]
    pub fn draw<Theme>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        design: &Theme,
        _style: &crate::core::renderer::Style,
        layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        viewport: &crate::core::Rectangle,
        palette: &crate::palette::Resolved,
        hidden_series: &HashSet<String>,
    ) where
        Theme: crate::design::Design + ?Sized,
        Renderer: crate::core::Renderer,
    {
        self.draw_keys(
            tree,
            renderer,
            design,
            design.corners(),
            layout,
            viewport,
            palette,
            hidden_series,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_keys<Theme>(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        design: &Theme,
        corners: Radius,
        layout: crate::core::Layout,
        viewport: &Rectangle,
        palette: &crate::palette::Resolved,
        hidden_series: &HashSet<String>,
    ) where
        Theme: crate::design::Design + ?Sized,
        Renderer: crate::core::Renderer,
    {
        if self.entries.is_empty() {
            return;
        }

        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let bounds = layout.bounds();
        let background = design.background_color();
        let text_pair = design.text_pair();
        let seed = design.seed();
        let roles = design.semantic_seed(seed);
        let legend_default = design.legend_text();
        let font = self.text.resolved_font(legend_default.resolved_font(design.font()));
        let font_size = self.text.resolved_size(legend_default.resolved_size(DEFAULT_FONT_SIZE));
        let text_color = design.text_color().resolve(background, text_pair, &seed, None);
        let row_height = self.row_height(font_size);
        let alignment = self.alignment();

        for (row_idx, row) in state.rows.iter().enumerate() {
            let row_width = state.row_widths.get(row_idx).copied().unwrap_or(0.0);
            let row_y = bounds.y + row_idx as f32 * row_height + (row_height - font_size) / 2.;

            let row_start_x = if self.is_horizontal() {
                bounds.x + (bounds.width - row_width).max(0.0) * alignment
            } else {
                bounds.x
            };

            for &(entry_idx, x_offset) in row {
                let entry = &self.entries[entry_idx];
                let x = row_start_x + x_offset;

                let slot = self.slot(entry_idx);
                let is_hidden = slot.is_some() && hidden_series.contains(&entry.name);
                let dim = |c: crate::core::Color| {
                    if is_hidden {
                        crate::core::Color { a: c.a * 0.35, ..c }
                    } else {
                        c
                    }
                };

                // Resolve swatch color
                let raw_swatch = if let Some(entry_color) = entry.color {
                    let colors = if self.role_colors.get(entry_idx) == Some(&true) {
                        &roles
                    } else {
                        &seed
                    };
                    entry_color.resolve(background, text_pair, colors, None)
                } else {
                    palette
                        .get(slot.unwrap_or(entry_idx))
                        .resolve(background, text_pair, &seed, None)
                };
                let swatch_color = dim(raw_swatch);

                let sw = self.key_width(entry_idx, font_size);
                let radius = self
                    .bars
                    .get(entry_idx)
                    .copied()
                    .flatten()
                    .map_or(2., |direction| key_radius(sw, direction.end_radius(corners)));

                match &entry.swatch {
                    LegendSwatch::Square => {
                        renderer.fill_quad(
                            crate::core::renderer::Quad {
                                bounds: crate::core::Rectangle {
                                    x,
                                    y: row_y + (font_size - sw) / 2.0,
                                    width: sw,
                                    height: sw,
                                },
                                border: crate::core::Border {
                                    radius: radius.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                            swatch_color,
                        );
                    }
                    LegendSwatch::Pattern(pattern) => {
                        draw_pattern_swatch(
                            renderer,
                            Point::new(x, row_y + (font_size - sw) / 2.0),
                            sw,
                            radius,
                            pattern,
                            raw_swatch,
                            background,
                            text_pair,
                            &seed,
                            &dim,
                        );
                    }
                    LegendSwatch::Marker { marker, opacity } => {
                        let point = key::Marker::resolve(marker, font_size, raw_swatch, background, text_pair, &roles);
                        draw_symbol(
                            renderer,
                            Point::new(x, row_y),
                            Size::new(sw, font_size),
                            None,
                            Some(point.opacity(*opacity)),
                            &dim,
                        );
                    }
                    LegendSwatch::Line { style, marker } => {
                        draw_symbol(
                            renderer,
                            Point::new(x, row_y),
                            Size::new(sw, font_size),
                            Some((style, swatch_color)),
                            marker
                                .as_ref()
                                .map(|m| key::Marker::resolve(m, font_size, raw_swatch, background, text_pair, &roles)),
                            &dim,
                        );
                    }
                }

                // Draw text label
                renderer.fill_text(
                    crate::core::text::Text {
                        content: entry.name.clone(),
                        bounds: Size::new(bounds.width, font_size * 2.0),
                        size: font_size.into(),
                        font,
                        align_x: crate::core::alignment::Horizontal::Left.into(),
                        align_y: crate::core::alignment::Vertical::Center,
                        line_height: crate::core::text::LineHeight::default(),
                        shaping: crate::core::text::Shaping::Basic,
                        wrapping: crate::core::text::Wrapping::None,
                        ellipsis: crate::core::text::Ellipsis::default(),
                        hint_factor: renderer.hint_factor(),
                        font_features: Vec::new(),
                        font_variations: Vec::new(),
                        letter_spacing: Default::default(),
                        weight: None,
                    },
                    crate::core::Point::new(x + sw + SWATCH_TEXT_GAP, row_y + font_size / 2.),
                    dim(text_color),
                    *viewport,
                );

                // In table mode, draw the value column right-aligned to its
                // column edge. The column geometry is fixed by the
                // pre-measured `name_column_width` / `value_column_width`
                // computed in `layout`; alignment is the renderer's job
                // (no per-entry width walk in `draw`).
                if state.table_mode
                    && let Some(value) = state.formatted_values.get(entry_idx).and_then(|f| f.as_ref())
                {
                    let value_right_x =
                        x + sw + SWATCH_TEXT_GAP + state.name_column_width + COLUMN_GAP + state.value_column_width;
                    renderer.fill_text(
                        crate::core::text::Text {
                            content: value.clone(),
                            bounds: Size::new(state.value_column_width, font_size * 2.0),
                            size: font_size.into(),
                            font,
                            align_x: crate::core::alignment::Horizontal::Right.into(),
                            align_y: crate::core::alignment::Vertical::Center,
                            line_height: crate::core::text::LineHeight::default(),
                            shaping: crate::core::text::Shaping::Basic,
                            wrapping: crate::core::text::Wrapping::None,
                            ellipsis: crate::core::text::Ellipsis::default(),
                            hint_factor: renderer.hint_factor(),
                            font_features: Vec::new(),
                            font_variations: Vec::new(),
                            letter_spacing: Default::default(),
                            weight: None,
                        },
                        crate::core::Point::new(value_right_x, row_y + font_size / 2.),
                        dim(text_color),
                        *viewport,
                    );
                }

                let _ = (entry_idx, x);
            }
        }
    }
}

/// Returns the width of the swatch drawn next to a legend entry, in pixels.
fn swatch_width(swatch: &LegendSwatch, font_size: f32) -> f32 {
    match swatch {
        LegendSwatch::Square => font_size * SWATCH_SCALE,
        LegendSwatch::Marker { .. } => font_size,
        LegendSwatch::Line { .. } => font_size * LINE_SWATCH_SCALE,
        LegendSwatch::Pattern(_) => font_size * PATTERN_SWATCH_SCALE,
    }
}

fn hatch(pattern: &crate::pattern::Pattern, size: f32) -> crate::pattern::Pattern {
    pattern
        .clone()
        .spacing(pattern.spacing_value().min(size * PATTERN_SWATCH_SPACING))
}

/// Draws a square swatch filled with the series' hatch, in the colors the
/// series paints with, outlined in the hatch color so a light background
/// tint still reads as a swatch.
#[allow(clippy::too_many_arguments)]
fn draw_pattern_swatch<Renderer>(
    renderer: &mut Renderer,
    origin: Point,
    size: f32,
    radius: f32,
    pattern: &crate::pattern::Pattern,
    series: crate::core::Color,
    background: crate::core::Color,
    text_pair: crate::color::Pair,
    seed: &crate::palette::Seed,
    dim: &dyn Fn(crate::core::Color) -> crate::core::Color,
) where
    Renderer: geometry::Renderer,
{
    let mut frame = Frame::new(renderer, Size::new(size, size));
    let outline = Path::rounded_rectangle(Point::ORIGIN, Size::new(size, size), radius.into());
    let swatch = hatch(pattern, size);
    let ink = crate::pattern::Ink::resolve(pattern, series, background, text_pair, seed);
    let ink = crate::pattern::Ink {
        foreground: dim(ink.foreground),
        background: dim(ink.background),
    };
    swatch.fill(&mut frame, &outline, ink);
    frame.stroke(&outline, Stroke::default().with_width(1.0).with_color(ink.foreground));
    let geometry = frame.into_geometry();
    renderer.with_translation(origin - Point::ORIGIN, |renderer| {
        renderer.draw_geometry(geometry);
    });
}

fn dashes(style: &LineStyle) -> &[f32] {
    match style {
        LineStyle::Solid => &[],
        LineStyle::Dashed => &[8.0, 4.0],
        LineStyle::Dotted => &[1.0, 3.0],
        LineStyle::Custom { segments } => segments.as_slice(),
    }
}

/// Scatter points and line markers share the same geometry as the plot.
fn draw_symbol<Renderer: geometry::Renderer>(
    renderer: &mut Renderer,
    origin: Point,
    bounds: Size,
    line: Option<(&LineStyle, crate::core::Color)>,
    marker: Option<key::Marker>,
    dim: &dyn Fn(crate::core::Color) -> crate::core::Color,
) {
    let cy = bounds.height / 2.;
    let mut frame = Frame::new(renderer, bounds);
    if let Some((style, color)) = line {
        let path = Path::line(Point::new(0., cy), Point::new(bounds.width, cy));
        let mut stroke = Stroke::default().with_width(1.5).with_color(color);
        stroke.line_dash = LineDash {
            segments: dashes(style),
            offset: 0,
        };
        if matches!(style, LineStyle::Dotted) {
            stroke = stroke.with_line_cap(LineCap::Round);
        }
        frame.stroke(&path, stroke);
    }

    if let Some(marker) = marker {
        let center = Point::new(bounds.width / 2., cy);
        let marker_path = super::plot_area::line::build_marker_path(marker.shape, center, marker.size);
        if let Some(fill) = marker.fill {
            frame.fill(&marker_path, dim(fill));
        }
        if let Some((color, width)) = marker.stroke {
            frame.stroke(&marker_path, Stroke::default().with_width(width).with_color(dim(color)));
        }
    }

    let geometry = frame.into_geometry();
    renderer.with_translation(crate::core::Vector::new(origin.x, origin.y), |renderer| {
        renderer.draw_geometry(geometry);
    });
}

#[test]
fn automatic_bar_keys_keep_visible_corners_at_small_sizes() {
    assert_eq!(bar_side(10.), 12.);
    assert_eq!(bar_side(13.), 13. * 1.1);
    assert_eq!(bar_side(24.), 16.);
    assert_eq!(key_radius(12., 0.), 0.);
    assert_eq!(key_radius(12., 1.), 3.);
    assert_eq!(key_radius(16., 20.), 4.);
    let key = |size, hatch| {
        let series = crate::bar([12., 8.])
            .with_name("Plan")
            .pattern(crate::pattern::Pattern::new(hatch));
        crate::data(crate::bars([series]).with_size(size))
            .legend(crate::legend::Config::above())
            .legend_key(&crate::core::Theme::Light)
            .expect("passive bar key")
    };
    use crate::pattern::Hatch;
    assert_eq!(key(0.4, Hatch::Upward), key(0.9, Hatch::Upward));
    assert_ne!(key(0.4, Hatch::Upward), key(0.4, Hatch::Downward));
}

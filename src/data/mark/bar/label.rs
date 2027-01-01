use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

use crate::color::Color;
use crate::core::font::{Style, Weight};
use crate::core::{Font, Pixels};
use crate::data::Datum;
use crate::line::label::Show;
use crate::text;

pub use Position::{Above, Base, Center, Column, End};

// Re-export common font weight/style variants so label composition
// reads naturally:  `Above + font("Inter") + Bold + Italic`
pub use crate::core::font::Style::Italic;
pub use crate::core::font::Weight::{Black, Bold, Light, Medium, Semibold, Thin};

/// Position of data labels on bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// Above the bar (outside)
    Above,
    /// At the end (top for positive, bottom for negative bars) - inside the bar
    End,
    /// At the center of the bar - inside the bar
    Center,
    /// At the base (bottom for positive, top for negative bars) - inside the bar
    Base,
    /// Right-align labels beyond the plot, one per horizontal grouped bar.
    /// If the column would crowd the plot or rows overlap, the labels are omitted.
    Column,
}

/// Data label configuration for bars.
#[derive(Clone)]
pub struct Label {
    pub(crate) position: Position,
    show: Show,
    missing: BTreeSet<usize>,
    slot_text: Option<Arc<[Option<String>]>>,
    pub(crate) inside_only: bool,
    pub(crate) custom_format: bool,
    pub(crate) format: Arc<dyn Fn(f64) -> String + Send + Sync>,
    pub(crate) color: Option<Color>,
    /// Typography override for the label text.
    pub(crate) text: text::Style,
    pub(crate) fill: Option<Color>,
}

impl PartialEq for Label {
    fn eq(&self, other: &Self) -> bool {
        self.position == other.position
            && self.show == other.show
            && self.missing == other.missing
            && self.slot_text == other.slot_text
            && self.inside_only == other.inside_only
            && self.custom_format == other.custom_format
            && (self.slot_text.is_some() || (self.format)(1.0) == (other.format)(1.0))
            && self.color == other.color
            && self.text == other.text
            && self.fill == other.fill
    }
}

impl std::fmt::Debug for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Label")
            .field("position", &self.position)
            .field("show", &self.show)
            .field("missing", &self.missing)
            .field("slot_text", &self.slot_text)
            .field("inside_only", &self.inside_only)
            .field("custom_format", &self.custom_format)
            .field("color", &self.color)
            .field("text", &self.text)
            .field("fill", &self.fill)
            .finish()
    }
}

/// Default label formatter that displays numbers naturally.
pub fn default(value: f64) -> String {
    if value.fract().abs() < 0.001 {
        format!("{}", value as i64)
    } else {
        format!("{:.1}", value)
    }
}

impl Default for Label {
    fn default() -> Self {
        Self {
            position: Position::Above,
            show: Show::Any,
            missing: BTreeSet::new(),
            slot_text: None,
            inside_only: false,
            custom_format: false,
            format: Arc::new(default),
            color: None,
            text: text::Style::new(),
            fill: None,
        }
    }
}

impl Label {
    /// Create a new label configuration with default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Select labels by source order and signed segment value, before stacking.
    #[must_use]
    pub fn with_show(mut self, show: Show) -> Self {
        self.show = show;
        self
    }

    /// Exclude zero-based source slots filled only to complete a stack.
    /// Missing endpoints stay empty, and genuine zeroes remain eligible.
    #[must_use]
    pub fn without_slots(mut self, slots: impl IntoIterator<Item = usize>) -> Self {
        self.missing.extend(slots);
        self
    }

    /// Substitute text for the selected bars, in original series order.
    /// Selection and geometry still use each bar's signed amount. A blank,
    /// absent or out-of-range entry suppresses only its own label. On stacks,
    /// these readings must fit inside their segment. Above becomes Center.
    #[must_use]
    pub fn with_slot_text(mut self, text: Vec<Option<String>>) -> Self {
        self.slot_text = Some(text.into());
        self.custom_format = true;
        self
    }

    pub(crate) fn has_slot_text(&self) -> bool {
        self.slot_text.is_some()
    }

    /// A stacked reading belongs to its own segment even when its neighbor
    /// has space for an outside label.
    pub(crate) fn contained(&self, layout: super::Layout) -> Option<Position> {
        if !self.has_slot_text() || layout != super::Layout::Stacked {
            return None;
        }
        match self.position {
            Position::Above => Some(Position::Center),
            Position::Column => None,
            position => Some(position),
        }
    }

    /// Retain the source indices used by bar geometry and picking.
    pub(crate) fn slots<'points>(
        &self,
        points: &'points [Datum],
    ) -> impl ExactSizeIterator<Item = Option<&'points Datum>> {
        self.show.slots(points, |index| !self.missing.contains(&index))
    }

    /// Set the position of the label.
    pub fn with_position(mut self, position: Position) -> Self {
        self.position = position;
        self.inside_only = false;
        self
    }

    /// Center the label only when the shaped text and its padding fit inside
    /// the bar segment. In stacked columns, automatic counts share the
    /// widest measured width for their font, size and number of digits.
    /// A later explicit position restores normal placement.
    pub fn fit_inside(mut self) -> Self {
        self.position = Position::Center;
        self.inside_only = true;
        self
    }

    /// Whether the label is omitted instead of promoted outside a short bar.
    pub fn is_inside_only(&self) -> bool {
        self.inside_only
    }

    /// Set a custom format function for the label text.
    pub fn with_format(mut self, f: impl Fn(f64) -> String + Send + Sync + 'static) -> Self {
        self.custom_format = true;
        self.format = Arc::new(f);
        self
    }

    /// Set the label color.
    pub fn with_color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Override the full text style.
    ///
    /// Any field left unset on `style` falls back to
    /// [`crate::Design::data_label_text`].
    pub fn with_text(mut self, style: text::Style) -> Self {
        self.text = style;
        self
    }

    /// Set the label font family (overrides the theme default).
    ///
    /// Accepts anything convertible to a [`Font`] — `"Inter"` works.
    pub fn with_font(mut self, font: impl Into<Font>) -> Self {
        self.text.family = Some(font.into());
        self
    }

    /// Set the label size.
    pub fn with_size(mut self, size: impl Into<Pixels>) -> Self {
        self.text.size = Some(size.into());
        self
    }

    /// Set the label font weight.
    pub fn with_weight(mut self, weight: Weight) -> Self {
        self.text.weight = Some(weight);
        self
    }

    /// Set the label font style.
    pub fn with_style(mut self, style: Style) -> Self {
        self.text.style = Some(style);
        self
    }

    /// Set the label background fill color.
    pub fn with_fill(mut self, fill: impl Into<Color>) -> Self {
        self.fill = Some(fill.into());
        self
    }

    // === Property setters ===

    /// Sets the label color in place.
    pub fn set_color(&mut self, color: Option<Color>) {
        self.color = color;
    }

    /// Sets the label size in place.
    pub fn set_size(&mut self, size: Option<Pixels>) {
        self.text.size = size;
    }

    /// Sets the label font weight in place.
    pub fn set_weight(&mut self, weight: Option<Weight>) {
        self.text.weight = weight;
    }

    /// Sets the label font style in place.
    pub fn set_style(&mut self, style: Option<Style>) {
        self.text.style = style;
    }

    /// Sets the label font family in place.
    pub fn set_font(&mut self, font: Option<Font>) {
        self.text.family = font;
    }

    /// Sets the label background fill color in place.
    pub fn set_fill(&mut self, fill: Option<Color>) {
        self.fill = fill;
    }

    // === Property getters ===

    /// Format the numeric amount independently of any slot text.
    pub fn format_value(&self, value: f64) -> String {
        (self.format)(value)
    }

    /// Text for a selected bar, indexed by its original position.
    /// An empty string suppresses the label.
    #[must_use]
    pub fn format_slot(&self, index: usize, value: f64) -> Cow<'_, str> {
        match &self.slot_text {
            None => Cow::Owned(self.format_value(value)),
            Some(text) => Cow::Borrowed(
                text.get(index)
                    .and_then(Option::as_deref)
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or_default(),
            ),
        }
    }

    /// Returns the label position.
    pub fn position(&self) -> Position {
        self.position
    }

    /// Return the per-series selection applied before formatting.
    #[must_use]
    pub fn show(&self) -> Show {
        self.show
    }

    /// Returns the label color.
    pub fn color(&self) -> Option<&Color> {
        self.color.as_ref()
    }

    /// Returns the label size.
    pub fn size(&self) -> Option<Pixels> {
        self.text.size
    }

    /// Returns the label font weight.
    pub fn weight(&self) -> Option<Weight> {
        self.text.weight
    }

    /// Returns the label font style.
    pub fn style(&self) -> Option<Style> {
        self.text.style
    }

    /// Returns the label background fill color.
    pub fn fill(&self) -> Option<&Color> {
        self.fill.as_ref()
    }

    /// Returns the label text style override.
    pub fn text(&self) -> &text::Style {
        &self.text
    }
}

// === From implementations ===

impl From<Position> for Label {
    fn from(position: Position) -> Self {
        Label {
            position,
            ..Default::default()
        }
    }
}

impl From<Position> for Option<Label> {
    fn from(position: Position) -> Self {
        Some(Label::from(position))
    }
}

// === Position + component ===

impl<F: Fn(f64) -> String + Send + Sync + 'static> std::ops::Add<F> for Position {
    type Output = Label;
    fn add(self, format: F) -> Label {
        Label::from(self).with_format(format)
    }
}

// === Label + component (accumulator) ===

impl std::ops::Add<Position> for Label {
    type Output = Label;
    fn add(self, position: Position) -> Label {
        self.with_position(position)
    }
}

impl<F: Fn(f64) -> String + Send + Sync + 'static> std::ops::Add<F> for Label {
    type Output = Label;
    fn add(self, format: F) -> Label {
        self.with_format(format)
    }
}

// === text::Style composition ===

impl std::ops::Add<crate::text::Style> for Position {
    type Output = Label;
    fn add(self, text: crate::text::Style) -> Label {
        Label::from(self).with_text(text)
    }
}

impl std::ops::Add<crate::text::Style> for Label {
    type Output = Label;
    fn add(self, text: crate::text::Style) -> Label {
        self.with_text(text)
    }
}

impl std::ops::Add<crate::core::Font> for Position {
    type Output = Label;
    fn add(self, font: crate::core::Font) -> Label {
        Label::from(self).with_font(font)
    }
}

impl std::ops::Add<crate::core::Font> for Label {
    type Output = Label;
    fn add(self, font: crate::core::Font) -> Label {
        self.with_font(font)
    }
}

impl std::ops::Add<Weight> for Position {
    type Output = Label;
    fn add(self, weight: Weight) -> Label {
        Label::from(self).with_weight(weight)
    }
}

impl std::ops::Add<Weight> for Label {
    type Output = Label;
    fn add(self, weight: Weight) -> Label {
        self.with_weight(weight)
    }
}

impl std::ops::Add<Style> for Label {
    type Output = Label;
    fn add(self, style: Style) -> Label {
        self.with_style(style)
    }
}

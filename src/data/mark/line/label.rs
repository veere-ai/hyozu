use crate::color::Color;
use crate::core::font::{Style, Weight};
use crate::core::{Font, Pixels};
use crate::data::Datum;
use crate::text;
use std::sync::Arc;

/// Position of data labels on line chart points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    /// Automatically position to avoid overlapping the line
    #[default]
    Auto,
    /// Above the point
    Above,
    /// Below the point
    Below,
    /// To the left of the point
    Left,
    /// To the right of the point
    Right,
}

/// Controls which points show data labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Show {
    /// Show labels on all points
    #[default]
    Any,
    /// Show label only on the first point
    FirstOnly,
    /// Show label only on the last point
    LastOnly,
    /// Show labels on both first and last points
    FirstAndLast,
    /// Label the first finite point with the lowest Y value.
    MinOnly,
    /// Label the first finite point with the highest Y value.
    MaxOnly,
    /// Show labels on first occurrence of min and max Y values
    MinMaxFirst,
    /// Show labels on all occurrences of min and max Y values
    MinMaxAll,
    /// Show labels on last occurrence of min and max Y values
    MinMaxLast,
    /// Select the last point and the first minimum and maximum, once per point.
    LastAndMinMax,
}

impl Show {
    /// Keep one slot per source point. A missing endpoint stays missing,
    /// and only observations participate in ties and extrema.
    pub(crate) fn slots(
        self,
        points: &[Datum],
        include: impl Fn(usize) -> bool,
    ) -> impl ExactSizeIterator<Item = Option<&Datum>> {
        let present = move |index, point: &Datum| point.x.is_finite() && point.y.is_finite() && include(index);
        let mut low = None;
        let mut high = None;
        if matches!(
            self,
            Self::MinOnly
                | Self::MaxOnly
                | Self::MinMaxFirst
                | Self::MinMaxLast
                | Self::MinMaxAll
                | Self::LastAndMinMax
        ) {
            let last = self == Self::MinMaxLast;
            for (index, point) in points.iter().enumerate() {
                if !present(index, point) {
                    continue;
                }
                if low.is_none_or(|i: usize| point.y < points[i].y || (last && point.y == points[i].y)) {
                    low = Some(index);
                }
                if high.is_none_or(|i: usize| point.y > points[i].y || (last && point.y == points[i].y)) {
                    high = Some(index);
                }
            }
        }
        points.iter().enumerate().map(move |(index, point)| {
            if !present(index, point) {
                return None;
            }
            let selected = match self {
                Self::Any => true,
                Self::FirstOnly => index == 0,
                Self::LastOnly => index + 1 == points.len(),
                Self::FirstAndLast => index == 0 || index + 1 == points.len(),
                Self::MinOnly => low == Some(index),
                Self::MaxOnly => high == Some(index),
                Self::LastAndMinMax if index + 1 == points.len() => true,
                Self::MinMaxFirst | Self::MinMaxLast | Self::LastAndMinMax => low == Some(index) || high == Some(index),
                Self::MinMaxAll => {
                    low.is_some_and(|i| points[i].y == point.y) || high.is_some_and(|i| points[i].y == point.y)
                }
            };
            selected.then_some(point)
        })
    }
}

/// Data label configuration for lines, areas and Cartesian scatter points.
#[derive(Clone)]
pub struct Label {
    /// Position of the label relative to the data point
    pub position: Position,
    /// Which points show labels
    pub show: Show,
    pub(crate) format: Arc<dyn Fn(f64) -> String + Send + Sync>,
    /// Label color
    pub color: Option<Color>,
    /// Typography override.
    pub text: text::Style,
    /// Optional background fill color drawn behind the label
    pub fill: Option<Color>,
}

impl std::fmt::Debug for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Label")
            .field("position", &self.position)
            .field("show", &self.show)
            .field("format", &"<function>")
            .field("color", &self.color)
            .field("text", &self.text)
            .field("fill", &self.fill)
            .finish()
    }
}

impl PartialEq for Label {
    fn eq(&self, other: &Self) -> bool {
        // Closure equality is undecidable, so compare a probe value.
        // Mirrors the approach in `bar::label::Label` so the surface is
        // consistent across mark types.
        self.position == other.position
            && self.show == other.show
            && (self.format)(1.0) == (other.format)(1.0)
            && self.color == other.color
            && self.text == other.text
            && self.fill == other.fill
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
            position: Position::default(),
            show: Show::default(),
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

    /// Set the position of the label.
    pub fn position(mut self, position: Position) -> Self {
        self.position = position;
        self
    }

    /// Set which points show labels.
    pub fn show(mut self, show: Show) -> Self {
        self.show = show;
        self
    }

    /// Set a custom format function for the label text.
    pub fn format(mut self, f: impl Fn(f64) -> String + Send + Sync + 'static) -> Self {
        self.format = Arc::new(f);
        self
    }

    /// Set the label color.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Override the full text style for this label.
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
    pub fn font(mut self, font: impl Into<Font>) -> Self {
        self.text.family = Some(font.into());
        self
    }

    /// Set the label size.
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.text.size = Some(size.into());
        self
    }

    /// Set the label font weight (e.g. `Weight::Bold`).
    pub fn weight(mut self, weight: Weight) -> Self {
        self.text.weight = Some(weight);
        self
    }

    /// Set the label font style (e.g. `Style::Italic`).
    pub fn style(mut self, style: Style) -> Self {
        self.text.style = Some(style);
        self
    }

    /// Set a background fill color drawn behind the label text.
    pub fn fill(mut self, fill: impl Into<Color>) -> Self {
        self.fill = Some(fill.into());
        self
    }

    // === Property setters (in-place) ===

    /// Sets the label position in place.
    pub fn set_position(&mut self, position: Position) {
        self.position = position;
    }

    /// Sets the label show mode in place.
    pub fn set_show(&mut self, show: Show) {
        self.show = show;
    }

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

    /// Sets the label background fill in place.
    pub fn set_fill(&mut self, fill: Option<Color>) {
        self.fill = fill;
    }

    // === Property getters ===

    /// Returns the label position.
    pub fn position_value(&self) -> Position {
        self.position
    }

    /// Returns the label show mode.
    pub fn show_value(&self) -> Show {
        self.show
    }

    /// Returns the label color, if any.
    pub fn color_value(&self) -> Option<&Color> {
        self.color.as_ref()
    }

    /// Returns the label size, if any.
    pub fn size_value(&self) -> Option<Pixels> {
        self.text.size
    }

    /// Returns the label font weight, if any.
    pub fn weight_value(&self) -> Option<Weight> {
        self.text.weight
    }

    /// Returns the label font style, if any.
    pub fn style_value(&self) -> Option<Style> {
        self.text.style
    }

    /// Returns the label background fill color, if any.
    pub fn fill_value(&self) -> Option<&Color> {
        self.fill.as_ref()
    }

    /// Returns the label text style override.
    pub fn text_value(&self) -> &text::Style {
        &self.text
    }
}

impl From<Position> for Label {
    fn from(position: Position) -> Self {
        Label {
            position,
            ..Default::default()
        }
    }
}

impl From<Show> for Label {
    fn from(show: Show) -> Self {
        Label {
            show,
            ..Default::default()
        }
    }
}

impl From<Position> for Option<Label> {
    fn from(position: Position) -> Self {
        Some(Label::from(position))
    }
}

impl std::ops::Add<Show> for Position {
    type Output = Label;
    fn add(self, rhs: Show) -> Label {
        Label {
            position: self,
            show: rhs,
            ..Default::default()
        }
    }
}

impl<F: Fn(f64) -> String + Send + Sync + 'static> std::ops::Add<F> for Position {
    type Output = Label;
    fn add(self, format: F) -> Label {
        Label::from(self).format(format)
    }
}

impl std::ops::Add<Position> for Show {
    type Output = Label;
    fn add(self, rhs: Position) -> Label {
        Label {
            position: rhs,
            show: self,
            ..Default::default()
        }
    }
}

impl<F: Fn(f64) -> String + Send + Sync + 'static> std::ops::Add<F> for Show {
    type Output = Label;
    fn add(self, format: F) -> Label {
        Label::from(self).format(format)
    }
}

impl std::ops::Add<Position> for Label {
    type Output = Label;
    fn add(self, position: Position) -> Label {
        self.position(position)
    }
}

impl std::ops::Add<Show> for Label {
    type Output = Label;
    fn add(self, show: Show) -> Label {
        self.show(show)
    }
}

impl<F: Fn(f64) -> String + Send + Sync + 'static> std::ops::Add<F> for Label {
    type Output = Label;
    fn add(self, format: F) -> Label {
        self.format(format)
    }
}

// === text::Style composition ===

impl std::ops::Add<crate::text::Style> for Position {
    type Output = Label;
    fn add(self, text: crate::text::Style) -> Label {
        Label::from(self).with_text(text)
    }
}

impl std::ops::Add<crate::text::Style> for Show {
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
        Label::from(self).font(font)
    }
}

impl std::ops::Add<crate::core::Font> for Show {
    type Output = Label;
    fn add(self, font: crate::core::Font) -> Label {
        Label::from(self).font(font)
    }
}

impl std::ops::Add<crate::core::Font> for Label {
    type Output = Label;
    fn add(self, font: crate::core::Font) -> Label {
        self.font(font)
    }
}

impl std::ops::Add<Weight> for Position {
    type Output = Label;
    fn add(self, weight: Weight) -> Label {
        Label::from(self).weight(weight)
    }
}

impl std::ops::Add<Weight> for Show {
    type Output = Label;
    fn add(self, weight: Weight) -> Label {
        Label::from(self).weight(weight)
    }
}

impl std::ops::Add<Weight> for Label {
    type Output = Label;
    fn add(self, weight: Weight) -> Label {
        self.weight(weight)
    }
}

impl std::ops::Add<Style> for Label {
    type Output = Label;
    fn add(self, style: Style) -> Label {
        self.style(style)
    }
}

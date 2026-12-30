use crate::color::Color;
use crate::line::LineStyle;

/// Orientation of a rule line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleOrientation {
    /// A horizontal line at a Y value
    Horizontal,
    /// A vertical line at an X value
    Vertical,
}

/// A reference line (rule) mark overlaid on a chart.
///
/// Rules draw horizontal or vertical lines at specified data values,
/// useful for thresholds, targets, or annotations.
#[derive(Debug, Clone)]
pub struct Rule {
    pub(crate) value: f64,
    pub(crate) orientation: RuleOrientation,
    pub(crate) color: Option<Color>,
    pub(crate) width: f32,
    pub(crate) style: LineStyle,
    pub(crate) label: Option<String>,
    pub(crate) legend_label: Option<String>,
    pub(crate) formatted: Option<String>,
}

/// Creates a horizontal rule at the given Y value.
///
/// # Examples
///
/// ```
/// use hyozu::{LineStyle, rule};
///
/// let target = rule(1500.0).style(LineStyle::Dashed).label("Target");
/// ```
pub fn rule(value: impl Into<f64>) -> Rule {
    Rule {
        value: value.into(),
        orientation: RuleOrientation::Horizontal,
        color: None,
        width: 1.5,
        style: LineStyle::Solid,
        label: None,
        legend_label: None,
        formatted: None,
    }
}

impl Rule {
    /// Sets the orientation to horizontal (default).
    pub fn horizontal(mut self) -> Self {
        self.orientation = RuleOrientation::Horizontal;
        self
    }

    /// Sets the orientation to vertical.
    pub fn vertical(mut self) -> Self {
        self.orientation = RuleOrientation::Vertical;
        self
    }

    /// Sets the line color.
    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Sets the line width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Sets the dash pattern for this rule. Defaults to [`LineStyle::Solid`].
    pub fn style(mut self, style: LineStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets a text label for this rule.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Include the rule in the chart legend with its own color and dash.
    /// Independent of the inline [label](Self::label). A blank name removes the key.
    pub fn legend_label(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        self.legend_label = (!label.trim().is_empty()).then_some(label);
        self
    }

    /// Display this preformatted amount alongside the inline or legend label.
    /// The tooltip keeps it in its own value column instead of rounding to an axis tick.
    pub fn formatted_value(mut self, value: impl Into<String>) -> Self {
        self.formatted = Some(value.into());
        self
    }

    pub(crate) fn caption<'a>(&self, name: &'a str) -> std::borrow::Cow<'a, str> {
        match self.formatted.as_deref() {
            Some(value) if !value.is_empty() && name != value => format!("{name} {value}").into(),
            _ => name.into(),
        }
    }

    /// Returns the value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// Returns the orientation.
    pub fn orientation(&self) -> RuleOrientation {
        self.orientation
    }

    /// Rules use the axes of the chart they're overlaid on, so they don't define their own.
    pub fn x_axis() -> Option<crate::data::Axis> {
        None
    }

    /// Rules use the axes of the chart they're overlaid on.
    pub fn y_axis() -> Option<crate::data::Axis> {
        None
    }
}

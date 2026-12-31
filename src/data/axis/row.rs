use crate::{Color, text};

use super::Axis;

/// One line of preformatted readings at measured X coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub(crate) values: Vec<(f64, String)>,
    pub(crate) heading: Option<String>,
    pub(crate) text: text::Style,
    pub(crate) color: Option<Color>,
}

impl Row {
    /// Keep one entry per observation, with an empty string for a blank.
    /// X values are in plot units and need not coincide with ticks.
    #[must_use]
    pub fn new(values: Vec<(f64, String)>) -> Self {
        Self {
            values,
            heading: None,
            text: text::Style::default(),
            color: None,
        }
    }

    /// Set the heading in the gutter to the left of the readings.
    #[must_use]
    pub fn heading(mut self, heading: impl Into<String>) -> Self {
        self.heading = Some(heading.into());
        self
    }

    /// Override the design's axis typography for the heading and readings.
    #[must_use]
    pub fn with_text(mut self, style: text::Style) -> Self {
        self.text = style;
        self
    }

    /// Override the design's text color for the entire row.
    #[must_use]
    pub fn with_color(mut self, color: impl Into<Color>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl Axis {
    /// Place readings between the bottom axis tick labels and title.
    /// Pass an empty vector to remove them. If the group cannot fit at
    /// its requested size, the chart restores the plot space and reports
    /// [overflow](crate::record::Recording::data_rows_overflow).
    #[must_use]
    pub fn data_rows(mut self, rows: Vec<Row>) -> Self {
        self.rows = rows;
        self
    }
}

/// Tick mark configuration - instructions for generating ticks from data.
#[derive(Debug, Clone)]
pub struct Ticks {
    /// Tick mark style
    pub style: Style,

    /// Tick frequency
    pub frequency: Frequency,

    /// Tick alignment mode
    pub alignment: Alignment,

    /// Tick mark length in pixels
    pub mark_length: f32,
}

/// Tick alignment mode for "nice" tick placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    /// Find nice round numbers within the range (default behavior)
    #[default]
    Auto,
    /// Align ticks working forward from the start of the range
    SnapToStart,
    /// Align ticks working backward from the end of the range
    SnapToEnd,
}

impl Ticks {
    /// Create default ticks for categorical data (bars).
    pub fn categorical() -> Self {
        Self {
            style: Style::Outset,
            frequency: Frequency::EveryItem,
            alignment: Alignment::Auto,
            mark_length: 6.0,
        }
    }

    /// Create default ticks for continuous data (lines).
    pub fn continuous() -> Self {
        Self {
            style: Style::Outset,
            frequency: Frequency::EveryItem,
            alignment: Alignment::Auto,
            mark_length: 6.0,
        }
    }

    /// Set the alignment mode.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Set the style.
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Resolve a fixed interval once the visible bounds are known. The guide
    /// and gauge both use the same aligned grid, without accumulating error.
    pub(crate) fn interval(&self, min: f64, max: f64) -> Option<(Vec<f64>, usize)> {
        let Frequency::Interval(step) = self.frequency else {
            return None;
        };
        if !step.is_finite() || step <= 0.0 || !min.is_finite() || !max.is_finite() || min >= max {
            return None;
        }
        let anchor = match self.alignment {
            Alignment::Auto => 0.0,
            Alignment::SnapToStart => min,
            Alignment::SnapToEnd => max,
        };
        // Allow the rounding of an endpoint such as 0.3 / 0.1. Reject a
        // dense grid or indistinguishable neighboring indices before allocating.
        let first = ((min - anchor) / step).next_down().ceil();
        let last = ((max - anchor) / step).next_up().floor();
        if first > last || last - first >= 1024.0 || first.abs().max(last.abs()) >= f64::EPSILON.recip() {
            return None;
        }
        let positions: Vec<_> = (first as i64..=last as i64)
            .map(|index| (index as f64).mul_add(step, anchor).clamp(min, max))
            .collect();
        if positions.windows(2).any(|pair| pair[0] >= pair[1]) {
            return None;
        }
        // An authored step can be 0.25 or 2.5, outside the automatic 1/2/5 series.
        let decimals = |n: f64| n.to_string().split_once('.').map_or(0, |(_, digits)| digits.len());
        Some((positions, decimals(step).max(decimals(anchor))))
    }
}

impl Default for Ticks {
    fn default() -> Self {
        Self::continuous()
    }
}

// From implementations for ergonomic API
impl From<Alignment> for Ticks {
    fn from(alignment: Alignment) -> Self {
        Ticks {
            alignment,
            ..Default::default()
        }
    }
}

impl From<Style> for Ticks {
    fn from(style: Style) -> Self {
        Ticks {
            style,
            ..Default::default()
        }
    }
}

// Add operator for combining tick options
impl std::ops::Add<Alignment> for Style {
    type Output = Ticks;
    fn add(self, alignment: Alignment) -> Ticks {
        Ticks {
            style: self,
            alignment,
            ..Default::default()
        }
    }
}

impl std::ops::Add<Style> for Alignment {
    type Output = Ticks;
    fn add(self, style: Style) -> Ticks {
        Ticks {
            alignment: self,
            style,
            ..Default::default()
        }
    }
}

impl std::ops::Add<Alignment> for Ticks {
    type Output = Ticks;
    fn add(self, alignment: Alignment) -> Ticks {
        self.alignment(alignment)
    }
}

impl std::ops::Add<Style> for Ticks {
    type Output = Ticks;
    fn add(self, style: Style) -> Ticks {
        self.style(style)
    }
}

impl From<Vec<f64>> for Ticks {
    fn from(values: Vec<f64>) -> Self {
        Ticks {
            frequency: Frequency::Custom(values),
            ..Default::default()
        }
    }
}

impl<const N: usize> From<[f64; N]> for Ticks {
    fn from(values: [f64; N]) -> Self {
        Ticks {
            frequency: Frequency::Custom(values.to_vec()),
            ..Default::default()
        }
    }
}

/// Style of tick marks on an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Tick marks extend inward from axis
    Inset,
    /// Tick marks extend outward from axis
    Outset,
    /// Tick marks cross the axis line
    Cross,
    /// No tick marks (labels only)
    None,
}

/// Frequency of tick marks.
#[derive(Debug, Clone)]
pub enum Frequency {
    /// Show tick for every data point
    EveryItem,
    /// Show tick every N items
    EveryNthItem(usize),
    /// Show ticks only at the first and last positions
    FirstAndLast,
    /// Scalar ticks spaced in data units. Automatic alignment uses multiples
    /// of the interval. If the interval is invalid or no distinct grid of
    /// 1–1,024 ticks fits, axes use automatic spacing and gauges use both ends.
    Interval(f64),
    /// Custom tick positions (for manual override)
    Custom(Vec<f64>),
}

/// A calculated tick mark with position and label.
#[derive(Debug, Clone)]
pub struct Mark {
    pub position: f64,
    pub label: String,
}

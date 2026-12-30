use crate::chart::scene;
use crate::core::Color;
use crate::data::mark::LegendSwatch;
use crate::line::marker;
use crate::{Data, Design, palette, pattern};

/// Ordered labels and painted swatches of a passive series legend.
/// Plot widths and marker visibility along a series do not affect this key.
#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
    size: f32,
    entries: Vec<(String, Sample)>,
}

impl Signature {
    /// Whether the ordered keys differ only in the opacity of visible marker fills.
    /// Use equality to decide whether a single legend can represent both charts.
    #[must_use]
    pub fn differs_only_in_marker_opacity(&self, other: &Self) -> bool {
        if self.size != other.size || self.entries.len() != other.entries.len() {
            return false;
        }
        let mut changed = false;
        for ((name, sample), (other_name, other_sample)) in self.entries.iter().zip(&other.entries) {
            if name != other_name {
                return false;
            }
            if sample == other_sample {
                continue;
            }
            let (Sample::Marker(a), Sample::Marker(b)) = (sample, other_sample) else {
                return false;
            };
            let (Some(fill), Some(other_fill)) = (a.fill, b.fill) else {
                return false;
            };
            if !(fill.a > 0. && other_fill.a > 0.)
                || a.shape != b.shape
                || a.size != b.size
                || a.stroke != b.stroke
                || (Color {
                    a: other_fill.a,
                    ..fill
                }) != other_fill
            {
                return false;
            }
            changed = true;
        }
        changed
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Sample {
    Square(Color),
    Marker(Marker),
    Line {
        color: Color,
        dash: Vec<f32>,
        round: bool,
        marker: Option<Marker>,
    },
    Pattern(pattern::Pattern),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Marker {
    pub shape: marker::Shape,
    pub size: f32,
    pub fill: Option<Color>,
    pub stroke: Option<(Color, f32)>,
}

impl Marker {
    /// Scatter opacity scales the fill alone, leaving an outline visible
    /// even on a completely hollow marker.
    pub fn opacity(mut self, opacity: f32) -> Self {
        if let Some(fill) = &mut self.fill {
            fill.a *= opacity.clamp(0., 1.);
        }
        self
    }

    pub fn resolve(
        marker: &marker::Marker,
        font_size: f32,
        series: Color,
        background: Color,
        text: crate::Pair,
        seed: &palette::Seed,
    ) -> Self {
        let resolve = |c: crate::Color| c.resolve(background, text, seed, None);
        let fill = marker.color.map_or(series, resolve);
        let cross = marker.shape == marker::Shape::X;
        let stroke = match marker.stroke {
            Some(color) => Some((resolve(color), marker.stroke_width)),
            None if cross => Some((fill, marker.stroke_width.max(2.))),
            None => None,
        };
        Self {
            shape: marker.shape,
            size: marker.size.min(font_size).max(2.),
            fill: (!cross).then_some(fill),
            stroke,
        }
    }
}

impl Data {
    /// Resolves the visible series key for comparison across charts.
    /// Absent, interactive, unnamed and value-bearing legends cannot be shared.
    #[must_use]
    pub fn legend_key(&self, design: &dyn Design) -> Option<Signature> {
        let config = self.legend.as_ref()?;
        if config.interactive {
            return None;
        }
        let scene::Entries {
            entries,
            role_colors,
            bars,
            slots: indices,
            ..
        } = scene::legend_entries_for(self);
        if entries.is_empty()
            || entries
                .iter()
                .any(|entry| entry.name.trim().is_empty() || entry.value.is_some())
        {
            return None;
        }
        let size = config
            .text
            .resolved_size(design.legend_text().resolved_size(super::DEFAULT_FONT_SIZE));
        let (strategy, slots) = scene::palette_for(self);
        let seed = design.seed();
        let roles = design.semantic_seed(seed);
        let background = design.background_color();
        let text = design.text_pair();
        let palette = palette::Resolved::resolve(&strategy, &seed, slots);
        let mut samples = Vec::with_capacity(entries.len());
        for (index, entry) in entries.into_iter().enumerate() {
            let colors = if role_colors[index] { &roles } else { &seed };
            let color = entry
                .color
                .unwrap_or_else(|| palette.get(indices[index].unwrap_or(index)))
                .resolve(background, text, colors, None);
            let sample = match entry.swatch {
                LegendSwatch::Square => Sample::Square(color),
                LegendSwatch::Marker { marker, opacity } => {
                    Sample::Marker(Marker::resolve(&marker, size, color, background, text, &roles).opacity(opacity))
                }
                LegendSwatch::Line { style, marker } => Sample::Line {
                    color,
                    dash: super::dashes(&style).to_vec(),
                    round: matches!(style, crate::LineStyle::Dotted),
                    marker: marker
                        .as_ref()
                        .map(|m| Marker::resolve(m, size, color, background, text, &roles)),
                },
                LegendSwatch::Pattern(pattern) => {
                    let ink = pattern::Ink::resolve(&pattern, color, background, text, &seed);
                    let side = if bars[index].is_some() {
                        super::bar_side(size)
                    } else {
                        size * super::PATTERN_SWATCH_SCALE
                    };
                    let swatch = super::hatch(&pattern, side)
                        .foreground(ink.foreground)
                        .background(ink.background);
                    Sample::Pattern(swatch)
                }
            };
            samples.push((entry.name, sample));
        }
        Some(Signature { size, entries: samples })
    }
}

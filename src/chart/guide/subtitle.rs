//! Secondary lines stay attached to named values through reversal, zoom
//! and tick thinning. They share a tick anchor, never its formatted text.

use crate::axis::{Axis, Orientation};
use crate::core::text::{self, paragraph};
use crate::core::{Font, Pixels, Rectangle, Size, alignment, font};

use super::State;

pub(super) const GAP: f32 = 2.0;

impl<P: text::Paragraph> State<P> {
    pub(super) fn measure_subtitles(&mut self, axis: &Axis, hint_factor: Option<f32>) {
        if axis.subtitles.is_empty() || !axis.has_labels() || !(axis.is_categorical() || axis.labels.values.is_some()) {
            self.subtitles.clear();
            return;
        }
        let size = Pixels((self.label_size.0 * 0.85).max(11.).min(self.label_size.0));
        let font = Font {
            weight: font::Weight::Normal,
            ..self.label_font
        };
        self.subtitles.resize_with(self.label_info.len(), || None);
        for ((position, primary), slot) in self.label_info.iter().zip(&mut self.subtitles) {
            let Some(content) = axis
                .subtitles
                .get(*position as usize)
                .and_then(Option::as_deref)
                .filter(|s| !s.trim().is_empty() && !primary.is_empty() && *position >= 0. && position.fract() == 0.)
            else {
                *slot = None;
                continue;
            };
            let _ = slot.get_or_insert_with(paragraph::Plain::default).update(text::Text {
                content,
                bounds: Size::INFINITE,
                size,
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::None,
                hint_factor,
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });
        }
        if self.subtitles.iter().all(Option::is_none) {
            self.subtitles.clear();
        }
    }

    pub(super) fn subtitle(&self, i: usize) -> Option<&paragraph::Plain<P>> {
        self.subtitles.get(i)?.as_ref()
    }

    pub(super) fn label_bounds(&self, i: usize) -> Size {
        let label = self.labels[i].min_bounds();
        let Some(subtitle) = self.subtitle(i) else {
            return label;
        };
        let sub = subtitle.min_bounds();
        Size::new(label.width.max(sub.width), label.height + GAP + sub.height)
    }

    /// Check the final, inset-adjusted positions. Auxiliary text may
    /// consume the normal category gutter but must not squeeze the plot.
    pub(super) fn subtitles_fit(&self, side: Orientation, max: Size, children: &[Rectangle]) -> bool {
        if self.subtitles.is_empty() {
            return true;
        }
        if children.len() < self.label_info.len() {
            return false;
        }
        let space = self.tick_space + self.label_offset + self.title_band();
        match side {
            Orientation::Left | Orientation::Right => {
                let gutter = self.labels[..children.len()]
                    .iter()
                    .map(|label| label.min_bounds().width)
                    .fold((max.width - space) / 4., f32::max);
                children.iter().all(|rect| rect.width <= gutter)
                    && children
                        .windows(2)
                        .all(|r| (r[1].y - r[0].y).abs() >= (r[0].height + r[1].height) * 0.5 + GAP)
            }
            Orientation::Top | Orientation::Bottom => {
                children
                    .iter()
                    .all(|rect| rect.height + space <= max.height && rect.width <= max.width)
                    && children
                        .windows(2)
                        .all(|r| (r[1].x - r[0].x).abs() >= (r[0].width + r[1].width) * 0.5 + GAP)
            }
        }
    }
}

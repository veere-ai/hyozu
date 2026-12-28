//! Pixel-space obstacles shared by marks during one layout. The plot owns
//! the index only until every visible label has its final rectangle.

use crate::core::{Point, Rectangle, Size};
use crate::geometry::intersect;

/// The half-width of a stroke protects the ink on both sides of its path.
#[derive(Clone, Copy)]
enum Obstacle {
    Box(Rectangle),
    Bar(Rectangle),
    Stroke { from: Point, to: Point, radius: f32 },
}

impl Obstacle {
    fn intersects(self, rect: Rectangle) -> bool {
        match self {
            Self::Box(bounds) => intersect::rects(rect, bounds),
            // Captions prefer clear ground, but may use a backing over a bar.
            Self::Bar(_) => false,
            Self::Stroke { from, to, radius } => intersect::line_rect(from, to, rect.expand(radius)),
        }
    }
}

pub(super) struct Field {
    pub data: Rectangle,
    pub clips: Vec<Rectangle>,
    // Most line segments span very few x coordinates. A candidate checks
    // only the bands it crosses, including ink protruding across band edges.
    bands: Vec<Vec<Obstacle>>,
    band_width: f32,
    /// Only rules need the final label boxes to cut gaps in their strokes.
    pub labels: Option<Vec<Rectangle>>,
}

impl Field {
    pub fn new(data: Rectangle, bounds: Rectangle, clips: Vec<Rectangle>, obstacles: &[Rectangle]) -> Self {
        let count = ((bounds.width / 32.).ceil() as usize).clamp(1, 128);
        let mut field = Self {
            data,
            clips,
            bands: vec![Vec::new(); count],
            band_width: (bounds.width / count as f32).max(1.),
            labels: None,
        };
        for &rect in obstacles {
            field.reserve(rect);
        }
        field
    }

    fn band(&self, x: f32) -> usize {
        ((x / self.band_width) as usize).min(self.bands.len() - 1)
    }

    fn insert(&mut self, left: f32, right: f32, obstacle: Obstacle) {
        let range = self.band(left)..=self.band(right);
        for band in &mut self.bands[range] {
            band.push(obstacle);
        }
    }

    pub fn reserve(&mut self, rect: Rectangle) {
        self.insert(rect.x, rect.x + rect.width, Obstacle::Box(rect));
    }

    pub fn label(&mut self, rect: Rectangle) {
        self.reserve(rect);
        if let Some(labels) = &mut self.labels {
            labels.push(rect);
        }
    }

    pub fn bar(&mut self, rect: Rectangle) {
        if let Some(body) = rect.intersection(&self.data) {
            self.insert(body.x, body.x + body.width, Obstacle::Bar(body));
        }
    }

    pub fn over_bar(&self, rect: Rectangle) -> bool {
        let range = self.band(rect.x)..=self.band(rect.x + rect.width);
        self.bands[range]
            .iter()
            .flatten()
            .any(|obstacle| matches!(obstacle, Obstacle::Bar(body) if intersect::rects(rect, *body)))
    }

    pub fn over_stroke(&self, rect: Rectangle) -> bool {
        let range = self.band(rect.x)..=self.band(rect.x + rect.width);
        self.bands[range]
            .iter()
            .flatten()
            .any(|obstacle| matches!(obstacle, Obstacle::Stroke { .. }) && obstacle.intersects(rect))
    }

    pub fn stroke(&mut self, from: Point, to: Point, width: f32) {
        if width <= 0. || ![from.x, from.y, to.x, to.y, width].into_iter().all(f32::is_finite) {
            return;
        }
        let radius = width / 2.;
        self.insert(from.x.min(to.x) - radius, from.x.max(to.x) + radius, Obstacle::Stroke {
            from,
            to,
            radius,
        });
    }

    pub fn path(&mut self, runs: &[Vec<Point>], width: f32) {
        for pair in runs.iter().flat_map(|run| run.windows(2)) {
            self.stroke(pair[0], pair[1], width);
        }
    }

    /// A point exactly on either scale endpoint is visible. A point
    /// outside the window or inside an axis break cannot own a label.
    pub fn clip(&self, point: Point) -> Option<Rectangle> {
        let anchor = Rectangle::new(point, Size::ZERO);
        if !encloses(self.data, anchor) {
            return None;
        }
        self.clips.iter().copied().find(|clip| encloses(*clip, anchor))
    }

    pub fn available(&self, rect: Rectangle, clip: Rectangle) -> bool {
        if !encloses(clip, rect) {
            return false;
        }
        let range = self.band(rect.x)..=self.band(rect.x + rect.width);
        self.bands[range]
            .iter()
            .flatten()
            .all(|obstacle| !obstacle.intersects(rect))
    }
}

// Insets are solved on unit coordinates, then scaled back to plot pixels.
// Allow round-off at the edge without excluding the last point.
fn encloses(bounds: Rectangle, rect: Rectangle) -> bool {
    let error = bounds.width.max(bounds.height).max(1.) * f32::EPSILON * 2.;
    rect.x >= bounds.x - error
        && rect.y >= bounds.y - error
        && rect.x + rect.width <= bounds.x + bounds.width + error
        && rect.y + rect.height <= bounds.y + bounds.height + error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_ink_counts_even_across_band_edges() {
        let data = Rectangle::with_size(Size::new(128., 96.));
        let mut field = Field::new(data, data, vec![data], &[]);
        field.stroke(Point::new(30., 0.), Point::new(30., 96.), 8.);
        let candidate = |x| Rectangle::new(Point::new(x, 24.), Size::new(12., 12.));
        assert!(!field.available(candidate(33.), data));
        assert!(field.available(candidate(35.), data));
        field.stroke(Point::new(0., 0.), Point::new(96., 96.), 2.);
        assert!(!field.available(candidate(35.), data));
        assert!(field.available(candidate(48.), data));
    }

    #[test]
    fn only_visible_anchors_can_use_their_piece_of_the_plot() {
        let data = Rectangle::new(Point::new(4., 6.), Size::new(112., 82.));
        let bounds = Rectangle::with_size(Size::new(128., 96.));
        let pieces = super::super::unbroken(bounds, Some((48., 56.)), None);
        let field = Field::new(data, bounds, pieces, &[]);
        assert_eq!(field.clip(Point::new(2., 8.)), None);
        assert_eq!(field.clip(Point::new(49., 8.)), None);
        let right = field.clip(Point::new(116., 88.)).expect("endpoint");
        assert!(field.available(Rectangle::new(Point::new(116., 80.), Size::new(12., 12.)), right));
        assert!(!field.available(Rectangle::new(Point::new(55., 80.), Size::new(12., 12.)), right));
    }
}

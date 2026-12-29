use crate::core::Rectangle;
use std::collections::HashMap;

/// The two exposed ends of each visible stack in screen coordinates.
/// Work from layout rectangles so the same rule applies to signed bars,
/// reversed axes, sparse categories and series in different orders.
#[derive(Default)]
pub(super) struct Stack {
    spans: HashMap<u32, (f32, f32)>,
}

impl Stack {
    pub fn include(&mut self, rect: &Rectangle, horizontal: bool) {
        let (key, low, high) = span(rect, horizontal);
        if high > low && low.is_finite() && high.is_finite() {
            let ends = self.spans.entry(key).or_insert((low, high));
            ends.0 = ends.0.min(low);
            ends.1 = ends.1.max(high);
        }
    }

    /// The path builder expects the top or right edge first. Leave a
    /// visible axis flush even when the bar grows in the negative direction.
    pub fn corners(&self, rect: &Rectangle, horizontal: bool, spine: Option<f32>) -> (bool, bool) {
        let (key, low, high) = span(rect, horizontal);
        let Some(&(start, end)) = self.spans.get(&key) else {
            return (false, false);
        };
        let clear = |edge: f32| spine.is_none_or(|zero| (edge - zero).abs() > 0.001);
        let low = low == start && clear(low);
        let high = high == end && clear(high);
        if horizontal { (high, low) } else { (low, high) }
    }
}

fn span(rect: &Rectangle, horizontal: bool) -> (u32, f32, f32) {
    if horizontal {
        (rect.y.to_bits(), rect.x, rect.x + rect.width)
    } else {
        (rect.x.to_bits(), rect.y, rect.y + rect.height)
    }
}

#[cfg(test)]
mod tests {
    use super::Stack;
    use crate::core::Rectangle;

    #[test]
    fn only_exposed_stack_ends_round() {
        let segment = |x, y, height| Rectangle {
            x,
            y,
            width: 8.,
            height,
        };
        let solo = segment(0., 10., 15.);
        let negative = segment(10., 25., 12.);
        let positive = segment(10., 14., 11.);
        let mut stack = Stack::default();
        for rect in [
            solo,
            segment(0., 0., 0.),
            segment(0., f32::NAN, f32::NAN),
            negative,
            positive,
        ] {
            stack.include(&rect, false);
        }
        assert_eq!(stack.corners(&solo, false, None), (true, true));
        assert_eq!(stack.corners(&solo, false, Some(25.)), (true, false));
        assert_eq!(stack.corners(&positive, false, None), (true, false));
        assert_eq!(stack.corners(&negative, false, None), (false, true));
    }
}

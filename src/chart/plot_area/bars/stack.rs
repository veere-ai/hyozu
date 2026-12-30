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

    /// Return the exposed stack edges, top or right first.
    pub fn corners(&self, rect: &Rectangle, horizontal: bool) -> (bool, bool) {
        let (key, low, high) = span(rect, horizontal);
        let Some(&(start, end)) = self.spans.get(&key) else {
            return (false, false);
        };
        let low = low == start;
        let high = high == end;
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
        let cap = segment(10., 9., 5.);
        let mut stack = Stack::default();
        for rect in [
            solo,
            segment(0., 0., 0.),
            segment(0., f32::NAN, f32::NAN),
            negative,
            positive,
            cap,
        ] {
            stack.include(&rect, false);
        }
        assert_eq!(stack.corners(&solo, false), (true, true));
        assert_eq!(stack.corners(&positive, false), (false, false));
        assert_eq!(stack.corners(&cap, false), (true, false));
        assert_eq!(stack.corners(&negative, false), (false, true));
    }
}

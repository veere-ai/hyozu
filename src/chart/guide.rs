use crate::axis::{Alignment, Axis, Bounds, Kind, Orientation, TextAlign};
use crate::core::layout::Limits;
use crate::core::text::{self, paragraph};
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size, Vector};

mod subtitle;
pub mod title;

/// Wrapper for f64 to make it orderable (NaN compares as less than everything)
#[derive(Debug, Clone, Copy)]
struct OrderedFloat(f64);

impl PartialEq for OrderedFloat {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || (self.0.is_nan() && other.0.is_nan())
    }
}

impl Eq for OrderedFloat {}

impl PartialOrd for OrderedFloat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrderedFloat {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.partial_cmp(&other.0).unwrap_or(std::cmp::Ordering::Less)
    }
}

/// Format a tick value with an explicit decimal precision derived from
/// the tick step size. This is the D3-style approach: if the step is 0.2
/// we need 1 decimal place; if 0.05, 2 places; if 5, 0 places.
fn format_with_precision(value: f64, precision: Option<usize>) -> String {
    match precision {
        Some(p) => format!("{:.prec$}", value, prec = p),
        None => {
            // Fallback: guess from the value itself
            if value == 0.0 || (value.round() - value).abs() < 1e-9 {
                format!("{:.0}", value)
            } else {
                // Show enough decimals to be meaningful, but not floating-point garbage
                let s = format!("{:.10}", value);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
    }
}

/// Compute the number of decimal places needed to cleanly display a
/// given tick step. E.g. step=0.2 → 1, step=0.05 → 2, step=5 → 0.
fn precision_for_step(step: f64) -> usize {
    if step <= 0.0 || !step.is_finite() {
        return 1;
    }
    let exponent = step.log10().floor() as i32;
    // A 2.5 step needs one extra digit relative to its decade. This
    // includes 0.25 and 0.025, while 25 still uses whole numbers.
    let extra = i32::from((step / 10_f64.powi(exponent) - 2.5).abs() < 1e-9);
    (extra - exponent).max(0) as usize
}

/// Minimum pixel spacing between adjacent tick labels, in the axis's
/// major direction. Drives the target tick count so short axes get
/// fewer labels and long ones get more.
///
/// Per-label footprints are smaller on vertical axes (labels stack
/// top-to-bottom, single-line height) than horizontal ones (labels sit
/// left-to-right, full content width + breathing room), and time labels
/// are wider than numeric ones.
fn min_label_spacing(kind: Kind, orientation: Orientation) -> f32 {
    let is_vertical = matches!(orientation, Orientation::Left | Orientation::Right);
    match (kind, is_vertical) {
        (Kind::Time, true) => 40.0,
        (Kind::Time, false) => 90.0,
        (_, true) => 36.0,
        (_, false) => 70.0,
    }
}

/// Estimate capacity from the axis's pixel extent. Numeric guides
/// further limit the target to five intervals.
///
/// Returns `6` (the historical default) when the extent is unknown,
/// zero, non-finite, or negative — this is hit during `state`/`diff`,
/// before layout has a size to work with. Otherwise divides the extent
/// by the per-label pixel footprint and clamps the result to `[2, 12]`
/// so sparse ranges don't collapse to a single tick and wide axes don't
/// explode into unreadable gridline forests.
fn target_tick_count(axis_length: Option<f32>, kind: Kind, orientation: Orientation) -> usize {
    const DEFAULT: usize = 6;
    const MIN: usize = 2;
    const MAX: usize = 12;

    let Some(length) = axis_length else {
        return DEFAULT;
    };
    if !length.is_finite() || length <= 0.0 {
        return DEFAULT;
    }

    // Categorical axes don't route through nice_ticks in the main code
    // path (positions come from the data itself), but if a caller ever
    // does use target_tick_count with one, keep the historical default
    // rather than derive a potentially surprising count.
    if matches!(kind, Kind::Categorical) {
        return DEFAULT;
    }

    let spacing = min_label_spacing(kind, orientation);
    let raw = (length / spacing).floor() as i64;
    raw.clamp(MIN as i64, MAX as i64) as usize
}

/// Generate log-axis ticks at integer powers of 10 within `[min, max]`.
///
/// Non-positive lower bounds are nonsensical on a log axis (the
/// transform clamps to `f64::EPSILON ≈ 2.22e-16`); falling back to that
/// for tick generation would emit a tick for every decade down to
/// `10^-15`, most rounding to `"0"` in the label formatter and sitting
/// in pure empty space. Instead, when `min ≤ 0` we use `hi / 10^4` as
/// the effective lower so the axis shows roughly four decades of ticks.
///
/// For any range, we cap the tick count at ~8 by striding decades when
/// the total span exceeds that — wider domains stay readable instead of
/// crowding labels.
///
/// The result always contains at least one entry. When fewer than three
/// powers of 10 fall inside the domain, as in a zoomed window, ticks also
/// step through 3 times each power (two powers inside) or 2 and 5 times
/// (fewer); a domain too narrow for two of those falls back to
/// `[min, max]` so the axis still renders labelled endpoints.
fn log_ticks(min: f64, max: f64) -> Vec<f64> {
    if !(min.is_finite() && max.is_finite()) || min >= max {
        return vec![min];
    }
    let hi = max.max(f64::EPSILON);
    let lo = if min > 0.0 { min } else { hi / 1e4 };
    let lo_exp = lo.log10().ceil() as i32;
    let hi_exp = hi.log10().floor() as i32;
    if hi_exp - lo_exp < 2 {
        // Fewer than three powers of 10 fall inside, as in a zoomed window:
        // step through 1-3 times each power when two do, 1-2-5 times when
        // fewer do, falling back to the endpoints.
        let multiples: &[f64] = if lo_exp < hi_exp { &[1.0, 3.0] } else { &[1.0, 2.0, 5.0] };
        let steps: Vec<f64> = (lo.log10().floor() as i32..=hi.log10().ceil() as i32)
            .flat_map(|k| multiples.iter().map(move |m| m * 10_f64.powi(k)))
            .filter(|v| *v >= lo * (1.0 - 1e-9) && *v <= hi * (1.0 + 1e-9))
            .collect();
        return if steps.len() >= 2 { steps } else { vec![min, max] };
    }
    const MAX_TICKS: usize = 8;
    let count = (hi_exp - lo_exp + 1) as usize;
    let stride = count.div_ceil(MAX_TICKS).max(1);
    (lo_exp..=hi_exp).step_by(stride).map(|k| 10_f64.powi(k)).collect()
}

/// Running extent of the data values an axis must show.
///
/// Tracks the smallest positive value alongside the plain minimum so a log
/// axis can derive its range from the data it can actually place, the way
/// Matplotlib autoscales log axes from `minpos`.
#[derive(Debug, Clone, Copy)]
struct Extent {
    min: f64,
    max: f64,
    min_positive: f64,
}

impl Extent {
    const EMPTY: Self = Self {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        min_positive: f64::INFINITY,
    };

    /// Widens the extent to cover `value`. NaN is ignored.
    fn include(&mut self, value: f64) {
        if value.is_nan() {
            return;
        }
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        if value > 0.0 {
            self.min_positive = self.min_positive.min(value);
        }
    }

    /// The `(min, max)` range, or `(0, 1)` when nothing finite was seen.
    fn range(&self) -> (f64, f64) {
        if self.min.is_infinite() || self.max.is_infinite() {
            (0.0, 1.0)
        } else {
            (self.min, self.max)
        }
    }
}

/// Placement of one rotated tick label relative to its tick.
///
/// The label's unrotated text box has its origin at the top-left. `pivot`
/// is the point of that box pinned to the tick: the text's end for labels
/// that rise toward the tick, its start for labels that fall away from it,
/// both at mid-height. `bounds` is the rotated text box's axis-aligned
/// bounding box with the pivot at the origin, so `-bounds.x` is how far the
/// label reaches before its tick, `bounds.x + bounds.width` how far after,
/// and `bounds.height` how deep it reaches away from the axis.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Footprint {
    pivot: Point,
    bounds: Rectangle,
}

impl Footprint {
    /// Footprint of a `size` label rotated by `angle` on a horizontal axis
    /// of `orientation`.
    fn rotated(size: Size, angle: crate::axis::Angle, orientation: Orientation) -> Self {
        let theta = angle.as_radians();
        let rises = theta >= 0.0;
        // Bottom labels hang below the axis, so a label that rises toward
        // its tick ends there; top labels sit above it, so a rising label
        // starts there.
        let ends_at_tick = match orientation {
            Orientation::Top => !rises,
            Orientation::Bottom | Orientation::Left | Orientation::Right => rises,
        };
        let pivot = Point::new(if ends_at_tick { size.width } else { 0.0 }, size.height / 2.0);
        let (sin, cos) = theta.sin_cos();
        let mut min = Point::new(f32::INFINITY, f32::INFINITY);
        let mut max = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (cx, cy) in [
            (0.0, 0.0),
            (size.width, 0.0),
            (0.0, size.height),
            (size.width, size.height),
        ] {
            let (dx, dy) = (cx - pivot.x, cy - pivot.y);
            // Counterclockwise on screen (y grows downward).
            let x = dx * cos + dy * sin;
            let y = -dx * sin + dy * cos;
            min = Point::new(min.x.min(x), min.y.min(y));
            max = Point::new(max.x.max(x), max.y.max(y));
        }
        Self {
            pivot,
            bounds: Rectangle::new(min, Size::new(max.x - min.x, max.y - min.y)),
        }
    }

    /// Pixels the label reaches before (left of) its tick.
    fn before(&self) -> f32 {
        -self.bounds.x
    }

    /// Pixels the label reaches after (right of) its tick.
    fn after(&self) -> f32 {
        self.bounds.x + self.bounds.width
    }
}

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Time unit for hierarchical time intervals (like D3.js/Chart.js)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimeUnit {
    Second,
    Minute,
    Hour,
    Day,
    Month,
    Year,
}

impl TimeUnit {
    /// Get the format string for labels at this time scale
    fn format_str(self) -> &'static str {
        match self {
            TimeUnit::Second => "%H:%M:%S",
            TimeUnit::Minute | TimeUnit::Hour => "%H:%M",
            TimeUnit::Day => "%b %d",   // "Jun 15"
            TimeUnit::Month => "%b %Y", // "Jun 2024"
            TimeUnit::Year => "%Y",     // "2024"
        }
    }
}

/// A time interval with unit and multiplier (e.g., 15 minutes, 2 hours, 3 months)
#[derive(Debug, Clone, Copy)]
struct TimeInterval {
    unit: TimeUnit,
    count: i64,
}

impl TimeInterval {
    const fn new(unit: TimeUnit, count: i64) -> Self {
        Self { unit, count }
    }

    /// Approximate duration in seconds (for comparison/selection)
    fn approx_seconds(&self) -> f64 {
        let base = match self.unit {
            TimeUnit::Second => 1.0,
            TimeUnit::Minute => 60.0,
            TimeUnit::Hour => 3600.0,
            TimeUnit::Day => 86400.0,
            TimeUnit::Month => 30.0 * 86400.0, // approximate
            TimeUnit::Year => 365.0 * 86400.0, // approximate
        };
        base * self.count as f64
    }

    /// Floor a unix timestamp (seconds) to this interval's boundary using jiff
    fn floor(&self, timestamp_secs: i64) -> i64 {
        let ts = Timestamp::from_second(timestamp_secs).unwrap_or(Timestamp::UNIX_EPOCH);
        let zoned = ts.to_zoned(TimeZone::UTC);

        match self.unit {
            TimeUnit::Second => {
                // Floor to interval multiple of seconds
                let step = self.count;
                timestamp_secs - (timestamp_secs % step)
            }
            TimeUnit::Minute => {
                // Floor to interval multiple of minutes from midnight
                let midnight = zoned.start_of_day().unwrap_or(zoned).timestamp().as_second();
                let secs_since_midnight = timestamp_secs - midnight;
                let step = self.count * 60;
                let aligned = (secs_since_midnight / step) * step;
                midnight + aligned
            }
            TimeUnit::Hour => {
                // Floor to interval multiple of hours from midnight
                let midnight = zoned.start_of_day().unwrap_or(zoned).timestamp().as_second();
                let secs_since_midnight = timestamp_secs - midnight;
                let step = self.count * 3600;
                let aligned = (secs_since_midnight / step) * step;
                midnight + aligned
            }
            TimeUnit::Day => {
                // Floor to start of day, then align to interval
                let midnight = zoned.start_of_day().unwrap_or(zoned);
                let days_since_epoch = midnight.timestamp().as_second() / 86400;
                let aligned_days = (days_since_epoch / self.count) * self.count;
                aligned_days * 86400
            }
            TimeUnit::Month => {
                // Floor to start of month, aligned to interval
                let dt = zoned.datetime();
                let month = dt.month();
                let aligned_month = ((month - 1) / self.count as i8) * self.count as i8 + 1;
                jiff::civil::date(dt.year(), aligned_month, 1)
                    .to_zoned(TimeZone::UTC)
                    .unwrap()
                    .timestamp()
                    .as_second()
            }
            TimeUnit::Year => {
                // Floor to start of year, aligned to interval
                let year = zoned.datetime().year();
                let aligned_year = (year / self.count as i16) * self.count as i16;
                jiff::civil::date(aligned_year, 1, 1)
                    .to_zoned(TimeZone::UTC)
                    .unwrap()
                    .timestamp()
                    .as_second()
            }
        }
    }

    /// Advance a timestamp by this interval using jiff
    fn advance(&self, timestamp_secs: i64) -> i64 {
        let ts = Timestamp::from_second(timestamp_secs).unwrap_or(Timestamp::UNIX_EPOCH);
        let zoned = ts.to_zoned(TimeZone::UTC);

        let span = match self.unit {
            TimeUnit::Second => jiff::Span::new().seconds(self.count),
            TimeUnit::Minute => jiff::Span::new().minutes(self.count),
            TimeUnit::Hour => jiff::Span::new().hours(self.count),
            TimeUnit::Day => jiff::Span::new().days(self.count),
            TimeUnit::Month => jiff::Span::new().months(self.count),
            TimeUnit::Year => jiff::Span::new().years(self.count),
        };

        let advanced = zoned.checked_add(span).unwrap_or(zoned);
        advanced.timestamp().as_second()
    }

    /// Move backward by one interval step
    fn retreat(&self, timestamp_secs: i64) -> i64 {
        let ts = Timestamp::from_second(timestamp_secs).unwrap_or(Timestamp::UNIX_EPOCH);
        let zoned = ts.to_zoned(TimeZone::UTC);

        let span = match self.unit {
            TimeUnit::Second => jiff::Span::new().seconds(self.count),
            TimeUnit::Minute => jiff::Span::new().minutes(self.count),
            TimeUnit::Hour => jiff::Span::new().hours(self.count),
            TimeUnit::Day => jiff::Span::new().days(self.count),
            TimeUnit::Month => jiff::Span::new().months(self.count),
            TimeUnit::Year => jiff::Span::new().years(self.count),
        };

        let retreated = zoned.checked_sub(span).unwrap_or(zoned);
        retreated.timestamp().as_second()
    }

    /// Format a timestamp using the appropriate format for this interval's unit
    fn format(&self, timestamp_secs: i64) -> String {
        let ts = Timestamp::from_second(timestamp_secs).unwrap_or(Timestamp::UNIX_EPOCH);
        let zoned = ts.to_zoned(TimeZone::UTC);
        zoned.strftime(self.unit.format_str()).to_string()
    }
}

/// Standard time intervals following D3.js conventions
const TIME_INTERVALS: &[TimeInterval] = &[
    TimeInterval::new(TimeUnit::Second, 1),
    TimeInterval::new(TimeUnit::Second, 5),
    TimeInterval::new(TimeUnit::Second, 10),
    TimeInterval::new(TimeUnit::Second, 15),
    TimeInterval::new(TimeUnit::Second, 30),
    TimeInterval::new(TimeUnit::Minute, 1),
    TimeInterval::new(TimeUnit::Minute, 2),
    TimeInterval::new(TimeUnit::Minute, 5),
    TimeInterval::new(TimeUnit::Minute, 10),
    TimeInterval::new(TimeUnit::Minute, 15),
    TimeInterval::new(TimeUnit::Minute, 30),
    TimeInterval::new(TimeUnit::Hour, 1),
    TimeInterval::new(TimeUnit::Hour, 2),
    TimeInterval::new(TimeUnit::Hour, 3),
    TimeInterval::new(TimeUnit::Hour, 4),
    TimeInterval::new(TimeUnit::Hour, 6),
    TimeInterval::new(TimeUnit::Hour, 12),
    TimeInterval::new(TimeUnit::Day, 1),
    TimeInterval::new(TimeUnit::Day, 2),
    TimeInterval::new(TimeUnit::Day, 7),  // week
    TimeInterval::new(TimeUnit::Day, 14), // 2 weeks
    TimeInterval::new(TimeUnit::Month, 1),
    TimeInterval::new(TimeUnit::Month, 2),
    TimeInterval::new(TimeUnit::Month, 3), // quarter
    TimeInterval::new(TimeUnit::Month, 6), // half year
    TimeInterval::new(TimeUnit::Year, 1),
    TimeInterval::new(TimeUnit::Year, 2),
    TimeInterval::new(TimeUnit::Year, 5),
    TimeInterval::new(TimeUnit::Year, 10),
    TimeInterval::new(TimeUnit::Year, 20),
    TimeInterval::new(TimeUnit::Year, 50),
    TimeInterval::new(TimeUnit::Year, 100),
];

/// Select the best time interval for a given range and target tick count
fn select_time_interval(range_seconds: f64, target_count: usize) -> TimeInterval {
    let target_step = range_seconds / target_count as f64;

    for interval in TIME_INTERVALS {
        if interval.approx_seconds() >= target_step {
            return *interval;
        }
    }

    // Fall back to centuries for very large ranges
    *TIME_INTERVALS.last().unwrap()
}

/// Generate nice time-aligned tick positions using hierarchical intervals.
/// Returns (tick_timestamps_i64, selected_interval) for proper formatting.
fn nice_time_ticks(min: f64, max: f64, target_count: usize, alignment: Alignment) -> (Vec<i64>, TimeInterval) {
    if min >= max {
        return (vec![min as i64], TIME_INTERVALS[0]);
    }

    let range = max - min;
    let interval = select_time_interval(range, target_count);

    // Use i64 throughout for precision
    let min_i64 = min as i64;
    let max_i64 = max as i64;

    let mut ticks = Vec::new();

    match alignment {
        Alignment::Auto => {
            // Floor min to interval boundary, then iterate
            let mut value = interval.floor(min_i64);

            // Advance until we're >= min
            while value < min_i64 {
                value = interval.advance(value);
            }

            // Collect ticks until we exceed max
            while value <= max_i64 {
                ticks.push(value);
                value = interval.advance(value);
            }
        }
        Alignment::SnapToStart => {
            // Start exactly at min, advance by interval
            let mut value = min_i64;
            while value <= max_i64 {
                ticks.push(value);
                value = interval.advance(value);
            }
        }
        Alignment::SnapToEnd => {
            // Work backward from max
            let mut value = max_i64;
            while value >= min_i64 {
                ticks.push(value);
                value = interval.retreat(value);
            }
            ticks.reverse();
        }
    }

    // Ensure we have at least one tick
    if ticks.is_empty() {
        ticks.push(min_i64);
    }

    (ticks, interval)
}

/// Nice tick positions within `[min, max]`, with the step they're spaced by.
///
/// [`Alignment::Auto`] puts ticks on multiples of the step, so an axis over
/// `[-6, 9]` stepping by 5 reads `-5, 0, 5` rather than `-6, -1, 4`.
/// [`Alignment::SnapToStart`] and [`Alignment::SnapToEnd`] count from the
/// range's start or end instead. Positions multiply out from an integer
/// index (`k * step`) rather than accumulate, so floating-point error
/// doesn't drift along the axis.
fn nice_ticks(min: f64, max: f64, target_count: usize, alignment: Alignment) -> (Vec<f64>, f64) {
    let step = crate::scale::transform::nice_step(max - min, target_count);
    ticks_at_step(min, max, step, alignment)
}

/// Round a numeric guide's step upward so it fits the interval budget.
/// Bounds, legends, and named indices keep their own rounding policies.
fn scalar_ticks(min: f64, max: f64, target_count: usize, alignment: Alignment) -> (Vec<f64>, f64) {
    let raw = (max - min) / target_count as f64;
    let decade = 10_f64.powi(raw.log10().floor() as i32);
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|factor| factor * decade)
        .find(|step| step.next_up() >= raw)
        .unwrap_or(raw);
    let grid = ticks_at_step(min, max, step, alignment);
    if grid.0.len() < 2 {
        // A narrow view straddling zero can otherwise have a lone tick.
        nice_ticks(min, max, target_count, alignment)
    } else {
        grid
    }
}

fn ticks_at_step(min: f64, max: f64, step: f64, alignment: Alignment) -> (Vec<f64>, f64) {
    if min >= max {
        return (vec![min], 0.0);
    }
    // A tick within a thousandth of a step of either end still counts.
    let slack = 0.001;
    let count = ((max - min) / step + slack).floor() as usize + 1;
    let ticks = match alignment {
        Alignment::Auto => {
            let first = (min / step - slack).ceil() as i64;
            let last = (max / step + slack).floor() as i64;
            let ticks: Vec<f64> = (first..=last).map(|k| k as f64 * step).collect();
            if ticks.is_empty() { vec![min] } else { ticks }
        }
        Alignment::SnapToStart => (0..count).map(|i| min + i as f64 * step).collect(),
        Alignment::SnapToEnd => (0..count).rev().map(|i| max - i as f64 * step).collect(),
    };
    (ticks, step)
}

/// The whole-number positions among `ticks`, for axes whose labels name
/// integer indices. Fractional steps are multiples of a whole one's
/// divisors, so the whole positions keep an even spacing.
fn whole_positions(ticks: Vec<f64>) -> Vec<f64> {
    ticks
        .into_iter()
        .filter(|tick| (tick - tick.round()).abs() < 1e-6)
        .map(f64::round)
        .collect()
}

/// State for a Guide - stores paragraphs for text measurement
pub struct State<P>
where
    P: text::Paragraph,
{
    /// Paragraphs for each text label in the guide
    pub labels: Vec<paragraph::Plain<P>>,
    /// Optional second lines for the visible categories.
    pub subtitles: Vec<Option<paragraph::Plain<P>>>,
    /// Cached label info (position, text) - computed once at diff
    pub label_info: Vec<(f64, String)>,
    /// Cached tick positions - computed once at diff
    pub tick_positions: Vec<f64>,
    /// Cached bounds from tick marks - for coordinate system
    pub bounds: Bounds,
    /// The axis's full domain before any zoom window. Equal to
    /// [`State::bounds`] when the chart isn't zoomed.
    pub home: Bounds,
    /// Edge label insets to prevent overhang at axis boundaries.
    /// For horizontal axes: (left, right). For vertical axes: (top, bottom).
    pub label_insets: (f32, f32),
    pub tick_space: f32,
    pub label_offset: f32,
    /// Resolved tick-label font, cached at layout for rotated labels,
    /// which draw through canvas text instead of the shaped paragraphs.
    pub label_font: crate::core::Font,
    /// Resolved tick-label size, cached alongside [`State::label_font`].
    pub label_size: crate::core::Pixels,
    /// The axis title fitted to the axis length, when the axis has one.
    /// Its band sits on the guide's outer edge, beyond the tick labels.
    pub title: Option<title::Fitted>,
}

impl<P> State<P>
where
    P: text::Paragraph,
{
    /// Thickness the title takes from the guide across the axis.
    fn title_band(&self) -> f32 {
        self.title.as_ref().map_or(0.0, title::Fitted::band)
    }
}

/// A Guide wraps an Axis and handles UI layout with proper text measurement.
///
/// Similar to pane_grid::Content, this borrows the data (Axis) and is
/// widget-like but doesn't implement Widget. Keeps UI code separate from data viz.
pub struct Guide<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer,
{
    axis: &'a Axis,
    marks: &'a [crate::Mark],
    /// Transform and direction of the numeric domain. The transform drives
    /// tick generation for scalar axes (categorical and time axes keep
    /// their own tick logic); the direction comes from [`Axis::order`].
    /// Tick and label positions map through it, matching the plot area.
    mapping: crate::scale::Mapping,
    /// Round each automatic bound outward to a nice number. A specified
    /// endpoint still contributes to the span used to choose the step.
    nice: bool,
    /// Visible window over the full domain while the chart is zoomed.
    /// Categorical axes ignore it.
    window: Option<crate::chart::zoom::Window>,
    /// The value along this axis where the perpendicular axis crosses it,
    /// when that axis crosses at a value rather than sitting on its edge.
    /// Its label is dropped when [`Axis::shows_origin_label`] is off.
    origin: Option<f64>,
    /// From the guide edge to the inset plot spine, without moving labels.
    pub(super) tick_shift: Vector,
    _renderer: std::marker::PhantomData<(Message, Renderer)>,
}

impl<'a, Message, Renderer> Guide<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer,
{
    /// Create a new Guide borrowing an Axis and marks. Defaults to
    /// [`crate::scale::Transform::Linear`]; use [`Guide::with_transform`]
    /// to override for log-axis support.
    pub fn new(axis: &'a Axis, marks: &'a [crate::Mark]) -> Self {
        Self {
            axis,
            marks,
            mapping: crate::scale::Mapping::new(crate::scale::Transform::default(), axis.order()).with_gap(
                matches!(axis.orientation(), Orientation::Bottom | Orientation::Left)
                    .then(|| axis.get_break())
                    .flatten(),
            ),
            nice: true,
            window: None,
            origin: None,
            tick_shift: Vector::ZERO,
            _renderer: std::marker::PhantomData,
        }
    }

    /// Sets the numeric-domain transform used for tick generation. For
    /// [`crate::scale::Transform::Log`], ticks land on integer powers of
    /// 10 within the domain.
    pub fn with_transform(mut self, transform: crate::scale::Transform) -> Self {
        self.mapping.transform = transform;
        self
    }

    /// Returns the transform and direction ticks are placed with.
    pub fn mapping(&self) -> crate::scale::Mapping {
        self.mapping
    }

    /// Sets whether the auto-derived axis bounds should round outward to
    /// nice numbers. Mirrors [`crate::scale::Scale::nice`]; `true` is the
    /// historical default. Has no effect when both bounds on the axis
    /// are explicit.
    pub fn with_nice(mut self, nice: bool) -> Self {
        self.nice = nice;
        self
    }

    /// Records where the perpendicular `axis` crosses this one: its
    /// [`crate::axis::Crossing::Value`], or nothing for an edge axis.
    pub(crate) fn crossed_by(mut self, axis: Option<&Axis>) -> Self {
        self.origin = match axis.map(Axis::crossing) {
            Some(crate::axis::Crossing::Value(value)) if value.is_finite() => Some(value),
            _ => None,
        };
        self
    }

    /// Shows `window` of the full domain, or the whole domain when the
    /// window is full or the axis is categorical.
    pub(crate) fn zoom(&mut self, window: crate::chart::zoom::Window) {
        self.window = (!window.is_full() && !self.axis.is_categorical()).then_some(window);
    }

    /// Whether this axis can zoom: continuous axes can, categorical can't.
    pub(crate) fn zoomable(&self) -> bool {
        !self.axis.is_categorical()
    }

    /// Returns a reference to the underlying axis.
    pub fn axis(&self) -> &'a Axis {
        self.axis
    }

    /// Compute the axis bounds (visual range) for this axis.
    ///
    /// Uses `Kind::bounds()` to apply kind-appropriate normalization (padding,
    /// nice numbers, zero-anchoring) based on the axis kind. Log-transformed
    /// axes go through [`Self::log_bounds`] instead, so the nice-step path
    /// doesn't snap the lower bound to zero (which has no place on a log axis).
    fn compute_axis_bounds(&self) -> Bounds {
        let is_x_axis = matches!(self.axis.orientation(), Orientation::Bottom | Orientation::Top);
        let extent = self.find_range(is_x_axis);

        if matches!(self.mapping.transform, crate::scale::Transform::Log) {
            return self.log_bounds(extent);
        }

        let (data_min, data_max) = extent.range();
        self.axis.range_bounds(data_min, data_max, self.nice)
    }

    /// Bounds for a log axis, validated through [`log::Domain`].
    ///
    /// Auto-derived lower bounds come from the smallest *positive* datum, so
    /// a zero or negative sample doesn't stretch the axis across sixteen
    /// empty decades. A nonpositive lower bound can still arrive explicitly
    /// (`axis_bounds(0.0, …)`); that case keeps the upper bound and shows
    /// four decades beneath it, matching the plot area's clamp. An axis
    /// with nothing positive to show falls back to [`log::Domain::unit_decade`].
    /// Auto-derived ends round out to decades when `nice` is on; explicit
    /// bounds are kept as given.
    ///
    /// [`log::Domain`]: crate::scale::transform::log::Domain
    /// [`log::Domain::unit_decade`]: crate::scale::transform::log::Domain::unit_decade
    fn log_bounds(&self, extent: Extent) -> Bounds {
        use crate::scale::transform::log;

        let explicit = self.axis.lower_bound.is_some() && self.axis.upper_bound.is_some();
        let lo = self.axis.lower_bound.unwrap_or(extent.min_positive);
        let hi = self.axis.upper_bound.unwrap_or(extent.max);
        let domain = log::Domain::new(lo, hi)
            .or_else(|error| match error {
                log::Error::NonPositive { .. } => log::Domain::new(hi / 1e4, hi),
                other => Err(other),
            })
            .unwrap_or_else(|_| log::Domain::unit_decade());
        if !self.nice || explicit {
            return Bounds::exact(domain.lo(), domain.hi());
        }
        let auto = domain.nice();
        match (self.axis.lower_bound, self.axis.upper_bound) {
            (Some(_), _) => Bounds::exact(domain.lo(), auto.hi()),
            (_, Some(_)) => {
                // A single power of ten needs its extra decade below the ceiling.
                let floor = if auto.lo() == domain.hi() {
                    domain.hi() / 10.0
                } else {
                    auto.lo()
                };
                Bounds::exact(floor, domain.hi())
            }
            _ => Bounds::exact(auto.lo(), auto.hi()),
        }
    }

    /// Derive tick positions, label positions, and label text from data
    /// Returns (label_info, tick_positions) based on label placement.
    ///
    /// `axis_length` is the pixel extent available along the axis when
    /// known (during `layout`). Used to derive a comfortable target tick
    /// count from the axis footprint. `None` during `state`/`diff`, which
    /// run before layout — we fall back to a fixed default in that case.
    fn ticks_and_labels(&self, bounds: Bounds, axis_length: Option<f32>) -> (Vec<(f64, String)>, Vec<f64>) {
        use crate::axis::label;
        use crate::axis::tick::Frequency;

        let is_categorical = self.axis.is_categorical();

        let (axis_min, axis_max) = (bounds.min(), bounds.max());
        let capacity = target_tick_count(axis_length, self.axis.kind(), self.axis.orientation());
        let scalar = matches!(self.axis.kind(), Kind::Scalar | Kind::ScalarAnchored)
            && self.axis.labels.values.is_none()
            && !matches!(self.axis.ticks.frequency, Frequency::Custom(_));
        let target = if scalar { capacity.min(5) } else { capacity };
        let alignment = self.axis.ticks.alignment;
        // A break spreads the kept values over the whole axis. Ask for
        // ticks as if it were longer, including when retrying a coarser step.
        let adjusted = |count: usize| {
            let kept = 1.0 - self.mapping.gap_share(axis_min, axis_max);
            (count as f64 / kept).round() as usize
        };

        let mut interval_precision = None;
        let (data_positions, nice_step) = if is_categorical {
            // Categorical: collect unique X positions from data
            use std::collections::BTreeSet;
            let mut values: BTreeSet<OrderedFloat> = BTreeSet::new();

            for mark in self.marks {
                match mark {
                    crate::Mark::Area(area) => {
                        for series in &area.series {
                            for point in &series.points {
                                values.insert(OrderedFloat(point.x));
                            }
                        }
                    }
                    crate::Mark::Bars(bars) => {
                        for series in &bars.series {
                            for point in &series.points {
                                values.insert(OrderedFloat(point.x));
                            }
                        }
                    }
                    crate::Mark::Line(line) => {
                        for point in &line.points {
                            values.insert(OrderedFloat(point.x));
                        }
                    }
                    crate::Mark::Waterfall(wf) => {
                        for (i, _) in wf.entries.iter().enumerate() {
                            values.insert(OrderedFloat(i as f64));
                        }
                    }
                    crate::Mark::Xy(xy) => {
                        if let Some(names) = xy.strip_categories() {
                            values.extend((0..names.len()).map(|i| OrderedFloat(i as f64)));
                        } else {
                            for point in &xy.points {
                                values.insert(OrderedFloat(point.x));
                            }
                        }
                    }
                    crate::Mark::Heatmap(hm) => {
                        let is_x = matches!(self.axis.orientation(), Orientation::Bottom | Orientation::Top);
                        let count = if is_x { hm.cols() } else { hm.rows() };
                        for i in 0..count {
                            values.insert(OrderedFloat(i as f64));
                        }
                    }
                    crate::Mark::BoxPlot(bp) => {
                        for (i, _) in bp.entries.iter().enumerate() {
                            values.insert(OrderedFloat(i as f64));
                        }
                    }
                    crate::Mark::Violin(v) => {
                        for (i, _) in v.entries.iter().enumerate() {
                            values.insert(OrderedFloat(i as f64));
                        }
                    }
                    crate::Mark::Rule(_)
                    | crate::Mark::Band(_)
                    | crate::Mark::Tick(_)
                    | crate::Mark::Pie(_)
                    | crate::Mark::Gauge(_)
                    | crate::Mark::Diagram(_)
                    | crate::Mark::Treemap(_)
                    | crate::Mark::Choropleth(_)
                    | crate::Mark::Text(_)
                    | crate::Mark::Annotation(_) => {}
                }
            }

            (values.into_iter().map(|OrderedFloat(v)| v).collect(), None)
        } else {
            // Continuous: generate nice ticks WITHIN the bounds
            // Use time-aligned ticks for time-based axes
            let target = adjusted(target);
            if self.axis.kind() == Kind::Time {
                (
                    {
                        let (ticks, _) = nice_time_ticks(axis_min, axis_max, target, alignment);
                        ticks.into_iter().map(|t| t as f64).collect::<Vec<f64>>()
                    },
                    None,
                )
            } else if matches!(self.axis.kind(), Kind::Scalar | Kind::ScalarAnchored)
                && self.axis.labels.values.is_none()
                && let Some((ticks, precision)) = self.axis.ticks.interval(axis_min, axis_max)
            {
                interval_precision = Some(precision);
                (ticks, None)
            } else if matches!(self.mapping.transform, crate::scale::Transform::Log) {
                // Log axes use decade-boundary ticks. The label format
                // helper uses None precision so the value is rendered
                // as a clean integer (10, 100, 1000…).
                (log_ticks(axis_min, axis_max), None)
            } else if scalar {
                let (ticks, step) = scalar_ticks(axis_min, axis_max, target, alignment);
                (ticks, Some(step))
            } else if self.axis.labels.values.is_some() && self.axis.labels.format.is_none() {
                // Named positions (`x_axis_labels(["Jan", …])` on a
                // continuous axis) label whole indices only: a half step
                // would round onto a neighbor and repeat its name.
                let (ticks, step) = nice_ticks(axis_min, axis_max, target, alignment);
                (whole_positions(ticks), Some(step.max(1.0)))
            } else {
                let (ticks, step) = nice_ticks(axis_min, axis_max, target, alignment);
                (ticks, Some(step))
            }
        };

        let data_positions = self.outside_gap(data_positions, axis_min, axis_max, axis_length);

        // Derive format precision from the tick step (D3-style)
        let step_precision = interval_precision.or_else(|| nice_step.map(precision_for_step));

        // For time axes, get the interval for smart formatting
        let time_interval = if self.axis.kind() == Kind::Time {
            let (_, interval) = nice_time_ticks(axis_min, axis_max, target, alignment);
            Some(interval)
        } else {
            None
        };

        // Apply frequency filter
        let filtered_positions: Vec<f64> = match &self.axis.ticks.frequency {
            Frequency::EveryItem | Frequency::Interval(_) => data_positions,
            Frequency::EveryNthItem(n) => data_positions
                .into_iter()
                .enumerate()
                .filter(|(i, _)| i % n == 0)
                .map(|(_, v)| v)
                .collect(),
            Frequency::FirstAndLast if data_positions.len() >= 2 => {
                vec![data_positions[0], *data_positions.last().unwrap()]
            }
            Frequency::FirstAndLast => data_positions,
            Frequency::Custom(custom) => custom.clone(),
        };

        // Create label formatting function based on Labels configuration.
        // When no custom format is provided, use step-derived precision
        // so that floating-point noise is hidden (e.g. 0.6 not 0.600000001).
        let format_label = |pos: f64| -> String {
            if let Some(ref format_fn) = self.axis.labels.format {
                format_fn(pos)
            } else if let Some(ref labels) = self.axis.labels.values {
                let index = pos.round() as usize;
                if index < labels.len() {
                    labels[index].clone()
                } else {
                    format_with_precision(pos, step_precision)
                }
            } else if let Some(interval) = time_interval {
                interval.format(pos as i64)
            } else {
                format_with_precision(pos, step_precision)
            }
        };

        // Determine tick and label positions based on placement
        let placement = self.axis.labels.placement.unwrap_or(label::Placement::OnTicks);
        let (mut label_info, mut tick_positions) = match placement {
            label::Placement::OnTicks => {
                // Labels and ticks at same positions
                let labels: Vec<(f64, String)> =
                    filtered_positions.iter().map(|&pos| (pos, format_label(pos))).collect();
                let ticks = filtered_positions.clone();
                (labels, ticks)
            }
            label::Placement::BetweenTicks => {
                if is_categorical && !filtered_positions.is_empty() {
                    // For categorical data with BetweenTicks:
                    // - Labels at data positions (centers): [0, 1, 2, 3, 4, 5]
                    // - Ticks at boundaries (between): [-0.5, 0.5, 1.5, 2.5, 3.5, 4.5, 5.5]
                    let labels: Vec<(f64, String)> =
                        filtered_positions.iter().map(|&pos| (pos, format_label(pos))).collect();

                    let min = filtered_positions.iter().fold(f64::INFINITY, |a, &b| a.min(b));
                    let _max = filtered_positions.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));

                    // Generate boundary ticks
                    let mut ticks = Vec::new();
                    ticks.push(min - 0.5);
                    for &pos in &filtered_positions {
                        ticks.push(pos + 0.5);
                    }
                    // Note: first boundary is min-0.5, last is max+0.5 (which is filtered_positions.last() + 0.5)

                    (labels, ticks)
                } else {
                    // For continuous data, fall back to OnTicks
                    let labels: Vec<(f64, String)> =
                        filtered_positions.iter().map(|&pos| (pos, format_label(pos))).collect();
                    let ticks = filtered_positions.clone();
                    (labels, ticks)
                }
            }
        };

        // A formatter can round neighboring ticks to the same label. Retry
        // the whole grid so each label stays on its actual value.
        let repeats = |labels: &[(f64, String)]| {
            labels
                .windows(2)
                .any(|pair| !pair[0].1.is_empty() && pair[0].1 == pair[1].1)
        };
        if matches!(self.axis.kind(), Kind::Scalar | Kind::ScalarAnchored)
            && nice_step.is_some()
            && self.axis.labels.format.is_some()
            && self.axis.labels.values.is_none()
            && matches!(self.axis.ticks.frequency, Frequency::EveryItem | Frequency::Interval(_))
            && repeats(&label_info)
        {
            for count in (2..target).rev() {
                let (ticks, _) = scalar_ticks(axis_min, axis_max, adjusted(count), alignment);
                let ticks = self.outside_gap(ticks, axis_min, axis_max, axis_length);
                if ticks.len() < 2 || ticks == tick_positions {
                    continue;
                }
                let labels: Vec<_> = ticks.iter().map(|&pos| (pos, format_label(pos))).collect();
                if !repeats(&labels) {
                    label_info = labels;
                    tick_positions = ticks;
                    break;
                }
            }
        }

        // The perpendicular axis's line runs through the origin label, and
        // its own origin label sits beside it; the caller may drop ours.
        if let Some(origin) = self.origin.filter(|_| !self.axis.shows_origin_label()) {
            let tolerance = (axis_max - axis_min).abs() * 1e-9;
            label_info.retain(|(position, _)| (position - origin).abs() > tolerance);
        }

        (label_info, tick_positions)
    }

    /// Drops the positions a break leaves out, and those close enough to
    /// its gap that their labels would crowd the ones across it.
    fn outside_gap(&self, positions: Vec<f64>, min: f64, max: f64, axis_length: Option<f32>) -> Vec<f64> {
        let Some((start, end)) = self.mapping.gap_units(min, max) else {
            return positions;
        };
        let margin = match axis_length {
            Some(length) if length > 0.0 => {
                f64::from(min_label_spacing(self.axis.kind(), self.axis.orientation()) / length) / 2.0
            }
            _ => 0.05,
        };
        positions
            .into_iter()
            .filter(|&position| {
                let unit = self.mapping.map_to_unit(position, min, max);
                unit <= start - margin || unit >= end + margin
            })
            .collect()
    }

    /// Find the extent of the values this axis dimension must show.
    fn find_range(&self, is_x_axis: bool) -> Extent {
        use crate::mark::area::Layout as AreaLayout;
        use std::collections::HashMap;

        let mut extent = Extent::EMPTY;

        for mark in self.marks {
            match mark {
                crate::Mark::Area(area) => {
                    if !is_x_axis && area.layout == AreaLayout::Stacked {
                        let mut sums: HashMap<i64, f64> = HashMap::new();
                        for series in &area.series {
                            for point in &series.points {
                                let x_key = (point.x * 1000.0).round() as i64;
                                *sums.entry(x_key).or_insert(0.0) += point.y;
                                extent.include(point.x);
                            }
                        }
                        for sum in sums.values() {
                            extent.include(*sum);
                        }
                    } else {
                        for series in &area.series {
                            for point in &series.points {
                                let val = if is_x_axis { point.x } else { point.y };
                                extent.include(val);
                            }
                        }
                    }
                }
                crate::Mark::Bars(bars) => {
                    let horizontal = bars.direction == crate::mark::bar::Direction::Horizontal;
                    if is_x_axis == horizontal {
                        bars.visit_segments(|_, _, tip| extent.include(if horizontal { tip.x } else { tip.y }));
                    } else {
                        for series in &bars.series {
                            for point in &series.points {
                                extent.include(point.x);
                            }
                        }
                    }
                }
                crate::Mark::Line(line) => {
                    for point in &line.points {
                        let val = if is_x_axis { point.x } else { point.y };
                        extent.include(val);
                    }
                }
                crate::Mark::Waterfall(wf) => {
                    if is_x_axis == wf.is_horizontal() {
                        let (low, high, zoomed) = wf.envelope();
                        extent.include(low);
                        extent.include(high);
                        if !zoomed {
                            extent.include(0.);
                        }
                    } else {
                        for i in 0..wf.entries.len() {
                            extent.include(i as f64);
                        }
                    }
                }
                crate::Mark::Xy(xy) => {
                    for point in xy.extent() {
                        let val = if is_x_axis { point.x } else { point.y };
                        extent.include(val);
                    }
                }
                crate::Mark::Rule(rule) => match rule.orientation {
                    crate::mark::rule::RuleOrientation::Horizontal if !is_x_axis => {
                        extent.include(rule.value);
                    }
                    crate::mark::rule::RuleOrientation::Vertical if is_x_axis => {
                        extent.include(rule.value);
                    }
                    _ => {}
                },
                crate::Mark::Band(band) => match band.orientation {
                    crate::mark::band::BandOrientation::Horizontal if !is_x_axis => {
                        extent.include(band.lower);
                        extent.include(band.upper);
                    }
                    crate::mark::band::BandOrientation::Vertical if is_x_axis => {
                        extent.include(band.lower);
                        extent.include(band.upper);
                    }
                    _ => {}
                },
                crate::Mark::Tick(tick) => {
                    for point in &tick.points {
                        match tick.orientation {
                            crate::mark::tick::Orientation::Vertical => {
                                if is_x_axis {
                                    extent.include(point.y);
                                } else {
                                    extent.include(point.x);
                                }
                            }
                            crate::mark::tick::Orientation::Horizontal => {
                                if is_x_axis {
                                    extent.include(point.x);
                                } else {
                                    extent.include(point.y);
                                }
                            }
                        }
                    }
                }
                crate::Mark::Heatmap(hm) => {
                    if is_x_axis {
                        extent.include(0.0);
                        extent.include((hm.cols() as f64 - 1.0).max(0.0));
                    } else {
                        extent.include(0.0);
                        extent.include((hm.rows() as f64 - 1.0).max(0.0));
                    }
                }
                crate::Mark::BoxPlot(bp) => match bp.direction {
                    crate::mark::boxplot::Direction::Vertical => {
                        if is_x_axis {
                            for (i, _) in bp.entries.iter().enumerate() {
                                extent.include(i as f64);
                            }
                        } else {
                            for value in bp.entries.iter().flat_map(|e| e.extent()) {
                                extent.include(value);
                            }
                        }
                    }
                    crate::mark::boxplot::Direction::Horizontal => {
                        if is_x_axis {
                            for value in bp.entries.iter().flat_map(|e| e.extent()) {
                                extent.include(value);
                            }
                        } else {
                            for (i, _) in bp.entries.iter().enumerate() {
                                extent.include(i as f64);
                            }
                        }
                    }
                },
                crate::Mark::Violin(v) => match v.direction {
                    crate::mark::violin::Direction::Vertical => {
                        if is_x_axis {
                            for (i, _) in v.entries.iter().enumerate() {
                                extent.include(i as f64);
                            }
                        } else {
                            for e in &v.entries {
                                for &(val, _) in &e.density {
                                    extent.include(val);
                                }
                            }
                        }
                    }
                    crate::mark::violin::Direction::Horizontal => {
                        if is_x_axis {
                            for e in &v.entries {
                                for &(val, _) in &e.density {
                                    extent.include(val);
                                }
                            }
                        } else {
                            for (i, _) in v.entries.iter().enumerate() {
                                extent.include(i as f64);
                            }
                        }
                    }
                },
                crate::Mark::Diagram(d) => {
                    if let Some(b) = d.bounds() {
                        let (lo, hi) = if is_x_axis {
                            (b.x_min, b.x_max)
                        } else {
                            (b.y_min, b.y_max)
                        };
                        extent.include(lo);
                        extent.include(hi);
                    }
                }
                crate::Mark::Pie(_)
                | crate::Mark::Gauge(_)
                | crate::Mark::Treemap(_)
                | crate::Mark::Choropleth(_)
                | crate::Mark::Text(_)
                | crate::Mark::Annotation(_) => {}
            }
        }

        // For the value axis of bar/waterfall/area charts, ensure we include zero
        // (Line charts should fit to the data range)
        // For vertical bars: value axis is Y; for horizontal bars: value axis is X
        {
            let has_vertical_bars = self.marks.iter().any(|m| {
                matches!(m, crate::Mark::Area(_))
                    || matches!(m, crate::Mark::Bars(b) if b.direction() == crate::mark::bar::Direction::Vertical)
            });
            let has_horizontal_bars = self
                .marks
                .iter()
                .any(|m| matches!(m, crate::Mark::Bars(b) if b.direction() == crate::mark::bar::Direction::Horizontal));

            let should_include_zero = (!is_x_axis && has_vertical_bars) || (is_x_axis && has_horizontal_bars);
            if should_include_zero {
                extent.include(0.0);
            }
        }

        extent
    }

    /// Returns the initial tree state for this Guide
    pub(super) fn state(&self) -> Tree {
        // Compute bounds first, then ticks within bounds
        let bounds = self.compute_axis_bounds();
        let (label_info, _tick_positions) = self.ticks_and_labels(bounds, None);

        // Create a tree for each label's paragraph
        let children = label_info.iter().map(|_| Tree::empty()).collect();

        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                labels: Vec::new(),
                subtitles: Vec::new(),
                label_info: Vec::new(),
                tick_positions: Vec::new(),
                bounds: Bounds::exact(0.0, 1.0),
                home: Bounds::exact(0.0, 1.0),
                label_insets: (0.0, 0.0),
                tick_space: 0.0,
                label_offset: 0.0,
                label_font: crate::core::Font::DEFAULT,
                label_size: crate::core::Pixels(12.0),
                title: None,
            }),
            children,
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with current Guide state
    pub(super) fn diff(&self, tree: &mut Tree) {
        let bounds = self.compute_axis_bounds();
        let (mut label_info, _) = self.ticks_and_labels(bounds, None);

        tree.diff_children_custom(&mut label_info, |_tree, _tick| {}, |_tick| Tree::empty());
    }

    /// Layout the guide, measuring text labels and positioning ticks.
    ///
    /// `overflow` is the pixel budget available outside each end of the axis
    /// for edge-label overhang (e.g. the sibling axis column). `.0` is the
    /// start (left for horizontal, top for vertical); `.1` is the end.
    ///
    /// `min_inset` is a floor imposed by other chart elements (e.g. series
    /// data labels that extend past bar ends). The final inset is computed
    /// as `max(0, half_label - overflow, min_inset)`.
    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &Limits,
        overflow: (f32, f32),
        min_inset: (f32, f32),
        design: Option<&dyn crate::design::Design>,
    ) {
        // Compute bounds first, then generate ticks within those bounds.
        // The target tick count scales with the axis's pixel extent along
        // its major direction (height for left/right, width for top/bottom).
        let home = self.compute_axis_bounds();
        let bounds = match self.window {
            Some(window) => {
                let [lo, hi] = window.bounds([home.min(), home.max()], self.mapping);
                Bounds::exact(lo, hi)
            }
            None => home,
        };
        let axis_length = match self.axis.orientation() {
            Orientation::Left | Orientation::Right => limits.bounds().height,
            Orientation::Bottom | Orientation::Top => limits.bounds().width,
        };
        let (label_info, tick_positions) = self.ticks_and_labels(bounds, Some(axis_length));

        // Update state with computed values
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        state.label_info = label_info.clone();
        state.tick_positions = tick_positions;
        state.bounds = bounds;
        state.home = home;

        state.title = self.fit_title(renderer, axis_length, overflow, design);
        let band = state.title_band();

        let labels = &state.label_info;
        let (min_value, max_value) = (state.bounds.min(), state.bounds.max());

        if labels.is_empty() || (!self.axis.shows_ticks() && !self.axis.has_labels()) {
            // Hidden axes (e.g. a y-axis muted via `.none()` to show only
            // gridlines) still need to propagate the `min_inset` floor so
            // series-driven insets — bar data labels extending past the
            // plot area top, etc. — reach the plot area. Without this the
            // scene reads `(0, 0)` from `state.label_insets` and lays the
            // plot area flush against the chart edge, clipping the labels.
            //
            // A title still shows on an axis without labels, since it was
            // asked for by name.
            state.label_insets = min_inset;
            tree.size = match self.axis.orientation() {
                _ if band == 0.0 => Size::ZERO,
                Orientation::Left | Orientation::Right => Size::new(band, axis_length),
                Orientation::Bottom | Orientation::Top => Size::new(axis_length, band),
            };
            tree.children.clear();
            return;
        }

        let base = design.map(|d| d.axis_text()).unwrap_or_default();
        let ticks = design.map(|d| d.tick_label_text()).unwrap_or_default();
        let base_font = base.resolved_font(renderer.font());
        let base_size = base.resolved_size(12.);
        let labels = self.axis.labels.text.or(self.axis.text());
        // An explicit size on the axis keeps the existing chrome-free offset
        // as well as the glyph size when the design changes its tick labels.
        let tick_size = if self.axis.text().size.is_some() {
            base_size
        } else {
            ticks.resolved_size(base_size)
        };
        let tick_length = 5.0;
        let has_chrome = self.axis.shows_ticks() || self.axis.shows_line();
        let tick_space = if self.axis.shows_ticks() { tick_length } else { 0.0 };
        let label_offset = if has_chrome {
            8.0
        } else {
            self.axis.labels.text.resolved_size(tick_size) * 0.5
        };
        state.tick_space = tick_space;
        state.label_offset = label_offset;
        let max_size = limits.bounds();

        state.label_font = labels.resolved_font(ticks.resolved_font(base_font));
        state.label_size = labels.resolved_size(tick_size).into();
        state.measure_subtitles(
            self.axis,
            renderer.hint_factor(),
            labels.resolved_font(base_font),
            labels.resolved_size(base_size),
        );

        let measure = |state: &mut State<Renderer::Paragraph>| match self.axis.orientation() {
            Orientation::Left | Orientation::Right => self.layout_vertical(
                state,
                renderer,
                max_size,
                tick_length,
                label_offset,
                min_value,
                max_value,
                overflow,
                min_inset,
                self.wraps_categories(),
            ),
            Orientation::Bottom | Orientation::Top => self.layout_horizontal(
                state,
                renderer,
                max_size,
                tick_length,
                label_offset,
                min_value,
                max_value,
                overflow,
                min_inset,
            ),
        };

        let (mut size, mut labels) = measure(state);
        if !state.subtitles_fit(self.axis.orientation(), max_size, &labels) {
            state.subtitles.clear();
            (size, labels) = measure(state);
        }

        tree.size = match self.axis.orientation() {
            Orientation::Left | Orientation::Right => Size::new(size.width + band, size.height),
            Orientation::Bottom | Orientation::Top => Size::new(size.width, size.height + band),
        };
        tree.children.resize_with(labels.len(), Tree::empty);
        for (child, label) in tree.children.iter_mut().zip(labels) {
            child.size = label.size();
            child.translation = Vector::new(label.x, label.y);
        }
    }

    /// Shapes the axis title in its resolved font and fits it to the axis
    /// length. Like edge tick labels, the title may run into the empty
    /// corners the `overflow` budget names.
    fn fit_title(
        &self,
        renderer: &Renderer,
        axis_length: f32,
        overflow: (f32, f32),
        design: Option<&dyn crate::design::Design>,
    ) -> Option<title::Fitted> {
        use text::Paragraph;

        let content = self.axis.get_title()?;
        let base_font = design
            .map(|d| d.axis_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let base_size = design.and_then(|d| d.axis_text().size).map(|p| p.0).unwrap_or(12.0);
        let style = self.axis.resolved_title_style();
        let font = style.resolved_font(base_font);
        let size: crate::core::Pixels = style.resolved_size(base_size).into();
        let hint_factor = renderer.hint_factor();
        title::Fitted::new(content, font, size, axis_length, overflow, |candidate| {
            Renderer::Paragraph::with_text(text::Text {
                content: candidate,
                bounds: Size::INFINITE,
                size,
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Left,
                align_y: crate::core::alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::None,
                hint_factor,
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            })
            .min_bounds()
        })
    }

    /// Indices of the labels nearest the start (unit `0`) and end (unit
    /// `1`) of the axis. Ticks are generated in ascending value order, so
    /// these are the first and last labels, swapped on a reversed axis.
    fn edge_label_indices(&self, labels: &[(f64, String)], min_value: f64, max_value: f64) -> (usize, usize) {
        let last = labels.len().saturating_sub(1);
        match (labels.first(), labels.last()) {
            (Some(first), Some(end))
                if self.mapping.map_to_unit(end.0, min_value, max_value)
                    < self.mapping.map_to_unit(first.0, min_value, max_value) =>
            {
                (last, 0)
            }
            _ => (0, last),
        }
    }

    fn label_alignment(&self) -> TextAlign {
        self.axis.labels.align.unwrap_or(match self.axis.orientation() {
            Orientation::Bottom | Orientation::Top => TextAlign::Center,
            Orientation::Left => TextAlign::Right,
            Orientation::Right => TextAlign::Left,
        })
    }

    /// Smallest distance between consecutive label centers in the mapped plot.
    fn label_spacing(&self, label_data: &[(f64, String)], min_value: f64, max_value: f64, extent: f32) -> f32 {
        if max_value > min_value && label_data.len() >= 2 {
            let stride = label_data
                .windows(2)
                .map(|pair| {
                    (self.mapping.map_to_unit(pair[1].0, min_value, max_value)
                        - self.mapping.map_to_unit(pair[0].0, min_value, max_value))
                    .abs()
                })
                .filter(|stride| *stride > 0.0)
                .fold(f64::INFINITY, f64::min);
            if stride.is_finite() {
                (extent as f64 * stride) as f32
            } else {
                extent
            }
        } else {
            extent
        }
    }

    pub(super) fn wraps_categories(&self) -> bool {
        self.axis.is_categorical() && self.axis.labels.overflow == crate::axis::label::Overflow::Wrap
    }

    /// Layout a vertical axis (left/right)
    #[allow(clippy::too_many_arguments)]
    fn layout_vertical(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        max_size: Size,
        tick_length: f32,
        label_offset: f32,
        min_value: f64,
        max_value: f64,
        overflow: (f32, f32),
        min_inset: (f32, f32),
        wrap: bool,
    ) -> (Size, Vec<Rectangle>) {
        // Use cached label info from state
        let label_data = &state.label_info;
        let value_range = max_value - min_value;

        // Ensure we have enough paragraphs for all labels
        while state.labels.len() < label_data.len() {
            state.labels.push(paragraph::Plain::default());
        }

        // Calculate width and position each label
        let mut children = Vec::new();
        let mut max_label_width = 0.0f32;

        // First pass: measure all labels
        let label_font = state.label_font;
        let label_size_px = state.label_size;
        // Give each categorical gutter a quarter of the free width as a soft
        // target. A word that cannot break still gets its full measured width.
        let (bounds, wrapping, align_x) = if wrap {
            let free = max_size.width - state.title_band() - state.tick_space - label_offset;
            let alignment = match self.label_alignment() {
                TextAlign::Left => text::Alignment::Left,
                TextAlign::Center => text::Alignment::Center,
                TextAlign::Right => text::Alignment::Right,
            };
            (
                Size::new((free / 4.0).max(1.0), f32::INFINITY),
                text::Wrapping::Word,
                alignment,
            )
        } else {
            (Size::INFINITE, text::Wrapping::None, text::Alignment::Left)
        };
        for (i, (_pos, label)) in label_data.iter().enumerate() {
            let paragraph = &mut state.labels[i];

            use crate::core::alignment;
            let _ = paragraph.update(text::Text {
                content: label,
                bounds,
                size: label_size_px,
                line_height: text::LineHeight::default(),
                font: label_font,
                align_x,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping,
                ellipsis: text::Ellipsis::default(),
                hint_factor: renderer.hint_factor(),
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });

            max_label_width = max_label_width.max(state.label_bounds(i).width);
        }

        // Compute edge label insets (half-height of top/bottom center-aligned labels),
        // reduced by the overflow budget available on each side, floored by min_inset.
        // labels[last] = max value = top of axis, labels[0] = min value = bottom.
        //
        // The first/last tick is not necessarily at the plot's outer edge: a
        // categorical axis with OnTicks placement and `Kind::Categorical` bounds
        // (±0.5 padding) sits the first tick at `k_bottom * usable_height` above
        // the plot's bottom edge, giving the bottom label that much free space
        // inside the plot before any inset is needed. We credit that natural
        // space against the half-label overhang so short categorical labels
        // don't needlessly shrink the chart. For scalar axes the ticks sit at
        // the data extrema (`k_* == 0`), so the formula collapses to the
        // previous behavior.
        //
        // A reversed axis puts the first label at the top, so the edge labels
        // are picked by mapped position rather than by index.
        let n = label_data.len();
        let (bottom_index, top_index) = self.edge_label_indices(label_data, min_value, max_value);
        let top_half = if n > 0 {
            state.label_bounds(top_index).height / 2.0
        } else {
            0.0
        };
        let bottom_half = if n > 0 {
            state.label_bounds(bottom_index).height / 2.0
        } else {
            0.0
        };
        let (k_top, k_bottom) = if value_range > 0.0 && n > 0 {
            let bottom_tick = label_data[bottom_index].0;
            let top_tick = label_data[top_index].0;
            (
                (1.0 - self.mapping.map_to_unit(top_tick, min_value, max_value)) as f32,
                self.mapping.map_to_unit(bottom_tick, min_value, max_value) as f32,
            )
        } else {
            (0.0, 0.0)
        };
        let natural_top = k_top * max_size.height;
        let natural_bottom = k_bottom * max_size.height;
        let top_inset = (top_half - natural_top - overflow.0).max(0.0).max(min_inset.0);
        let bottom_inset = (bottom_half - natural_bottom - overflow.1).max(0.0).max(min_inset.1);
        let usable_height = (max_size.height - top_inset - bottom_inset).max(0.0);

        // Check the actual row height after edge and data-label insets.
        // A taller block would overlap its neighbors. Restore the single-line
        // gutter in one pass, keeping each category fully readable.
        if wrap {
            let band = self.label_spacing(label_data, min_value, max_value, usable_height);
            if state.labels[..n].iter().any(|label| label.min_bounds().height > band) {
                return self.layout_vertical(
                    state,
                    renderer,
                    max_size,
                    tick_length,
                    label_offset,
                    min_value,
                    max_value,
                    overflow,
                    min_inset,
                    false,
                );
            }
        }

        state.label_insets = (top_inset, bottom_inset);

        // Second pass: position labels within the inset range
        for (i, (pos, _label)) in label_data.iter().enumerate() {
            let size = state.label_bounds(i);

            if max_size.height < size.height {
                continue;
            }

            let tick_value = *pos;
            let y = if value_range > 0.0 {
                let normalized = self.mapping.map_to_unit(tick_value, min_value, max_value) as f32;
                top_inset + usable_height - normalized * usable_height
            } else {
                max_size.height / 2.0
            };

            children.push(Rectangle::new(Point::new(0.0, y), size));
        }

        let tick_space = if self.axis.shows_ticks() { tick_length } else { 0.0 };
        let width = if self.axis.has_labels() {
            max_label_width + tick_space + label_offset
        } else if self.axis.shows_ticks() {
            tick_length
        } else {
            0.0
        };

        (Size::new(width, max_size.height), children)
    }

    /// Layout a horizontal axis (top/bottom)
    #[allow(clippy::too_many_arguments)]
    fn layout_horizontal(
        &self,
        state: &mut State<Renderer::Paragraph>,
        renderer: &Renderer,
        max_size: Size,
        tick_length: f32,
        label_offset: f32,
        min_value: f64,
        max_value: f64,
        overflow: (f32, f32),
        min_inset: (f32, f32),
    ) -> (Size, Vec<Rectangle>) {
        // Use cached label info from state
        let label_data = &state.label_info;
        let value_range = max_value - min_value;
        let angle = self.axis.labels.angle.filter(|angle| !angle.is_zero());

        // Ensure we have enough paragraphs for all labels
        while state.labels.len() < label_data.len() {
            state.labels.push(paragraph::Plain::default());
        }

        // Position each label along the x-axis
        let mut children = Vec::new();
        let n = label_data.len();

        // First pass: measure all labels.
        //
        // Compute the allotted column width per label: the pixel distance
        // between adjacent ticks, measured in mapped (unit) space so log and
        // sqrt axes get their real on-screen spacing. The overflow strategy
        // constrains labels to this width so they don't crowd each other.
        // Using `max_size.width` (not post-inset `usable_width`) is a slight
        // over-allocation when insets end up non-zero, but it lets us avoid a
        // fixed-point iteration between label widths and inset sizes.
        let column_width = self.label_spacing(label_data, min_value, max_value, max_size.width);

        // Pick wrapping + ellipsis from the overflow strategy. Rotated labels
        // turn to fit instead, so they keep their full single-line text.
        let (bounds, wrapping, ellipsis) = match (angle, self.axis.labels.overflow) {
            (Some(_), _) => (Size::INFINITE, text::Wrapping::None, text::Ellipsis::None),
            (None, crate::data::axis::label::Overflow::Ellipsize) => (
                Size::new(column_width, f32::INFINITY),
                text::Wrapping::None,
                text::Ellipsis::End,
            ),
            (None, crate::data::axis::label::Overflow::Wrap) => (
                Size::new(column_width, f32::INFINITY),
                text::Wrapping::Word,
                text::Ellipsis::None,
            ),
        };

        // Measure all labels with bounds constrained to the column width so
        // the overflow strategy engages automatically inside iced's paragraph
        // update. If intrinsic < column_width, the paragraph's `min_bounds`
        // shrinks to intrinsic (the bound is an upper limit). If intrinsic >
        // column_width, the paragraph either wraps or ellipsizes at
        // column_width.
        let label_font = state.label_font;
        let label_size_px = state.label_size;
        for (i, (_pos, label)) in label_data.iter().enumerate() {
            let paragraph = &mut state.labels[i];

            use crate::core::alignment;
            let _ = paragraph.update(text::Text {
                content: label,
                bounds,
                size: label_size_px,
                line_height: text::LineHeight::default(),
                font: label_font,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping,
                ellipsis,
                hint_factor: renderer.hint_factor(),
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            });
        }

        let units: Vec<f32> = label_data
            .iter()
            .map(|(pos, _)| {
                if value_range > 0.0 {
                    self.mapping.map_to_unit(*pos, min_value, max_value) as f32
                } else {
                    0.5
                }
            })
            .collect();

        // Compute edge label insets, reduced by the overflow budget available
        // on each side and floored by min_inset.
        //
        // The first/last tick is not necessarily at the plot's outer edge: a
        // categorical axis with OnTicks placement and `Kind::Categorical` bounds
        // (±0.5 padding) sits the first tick at `k_left * usable_width` inside
        // the plot's left edge, giving the first label that much free space to
        // extend leftward before any inset is needed. We credit that natural
        // space against the overhang so short categorical labels don't
        // needlessly shrink the chart. For scalar axes the ticks sit at the
        // data extrema (`k_* == 0`).
        let (left_need, right_need) = match angle {
            // A label starts, centers or ends at its tick. Reserve the part
            // that lies outside the plot at each end, also on reversed axes.
            None => {
                let (start, end) = self.edge_label_indices(label_data, min_value, max_value);
                let width = |i: usize| if n == 0 { 0. } else { state.label_bounds(i).width };
                let (before, after) = match self.label_alignment() {
                    TextAlign::Left => (0., width(end)),
                    TextAlign::Center => (width(start) / 2., width(end) / 2.),
                    TextAlign::Right => (width(start), 0.),
                };
                let (k_left, k_right) = if value_range > 0.0 && n > 0 {
                    (units[start], 1.0 - units[end])
                } else {
                    (0.0, 0.0)
                };
                (before - k_left * max_size.width, after - k_right * max_size.width)
            }
            // Rotated labels reach well past their tick on one side, so any
            // of them can set the inset; take the worst.
            Some(angle) => units
                .iter()
                .enumerate()
                .fold((0.0f32, 0.0f32), |(left, right), (i, unit)| {
                    let footprint = Footprint::rotated(state.label_bounds(i), angle, self.axis.orientation());
                    (
                        left.max(footprint.before() - unit * max_size.width),
                        right.max(footprint.after() - (1.0 - unit) * max_size.width),
                    )
                }),
        };
        let left_inset = (left_need - overflow.0).max(0.0).max(min_inset.0);
        let right_inset = (right_need - overflow.1).max(0.0).max(min_inset.1);
        let usable_width = (max_size.width - left_inset - right_inset).max(0.0);

        state.label_insets = (left_inset, right_inset);

        // Track the tallest label so the axis area can grow vertically when
        // `Wrap` produces multi-line labels or rotation stands labels up.
        // Single-line (Ellipsize) keeps the historical height
        // (label_size + tick_length + label_offset).
        let mut max_label_height: f32 = label_size_px.0;

        // Second pass: position labels within the inset range
        for (i, unit) in units.iter().enumerate() {
            let measured = state.label_bounds(i);
            let size = match angle {
                Some(angle) => Footprint::rotated(measured, angle, self.axis.orientation())
                    .bounds
                    .size(),
                None => measured,
            };
            max_label_height = max_label_height.max(size.height);

            let x = if value_range > 0.0 {
                left_inset + unit * usable_width
            } else {
                max_size.width / 2.0
            };

            children.push(Rectangle::new(Point::new(x, 0.0), size));
        }

        let tick_space = if self.axis.shows_ticks() { tick_length } else { 0.0 };
        let height = max_label_height + tick_space + label_offset;
        (Size::new(max_size.width, height), children)
    }

    /// Draws tick marks and labels at their laid-out positions.
    /// Call before the plot area so labels appear behind marks.
    #[allow(clippy::too_many_arguments)]
    pub fn draw<D>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        design: &D,
        _style: &crate::core::renderer::Style,
        layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        viewport: &crate::core::Rectangle,
    ) where
        D: crate::design::Design + ?Sized,
        Renderer: crate::widget::renderer::geometry::Renderer,
    {
        self.draw_slots(tree, renderer, design, layout, viewport, &[]);
    }

    pub(super) fn draw_slots<D>(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        design: &D,
        layout: crate::core::Layout,
        viewport: &Rectangle,
        slots: &[super::Slot],
    ) where
        D: crate::design::Design + ?Sized,
        Renderer: crate::widget::renderer::geometry::Renderer,
    {
        use crate::widget::canvas::{Frame, Path, Stroke};

        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let label_data = &state.label_info;
        let tick_positions = &state.tick_positions;

        let bounds = layout.bounds();

        let background = design.background_color();
        let text_pair = design.text_pair();
        let seed = design.seed();

        let axis_color = self
            .axis
            .axis_color()
            .unwrap_or(design.axis_color())
            .resolve(background, text_pair, &seed, None);
        let label_color = self
            .axis
            .label_color()
            .unwrap_or_else(|| design.tick_label_color())
            .resolve(background, text_pair, &seed, None);

        // Get bounds for coordinate mapping
        let (min_value, max_value) = (state.bounds.min(), state.bounds.max());
        let value_range = max_value - min_value;

        // Draw all tick marks using canvas geometry (same pipeline as marks)
        let tick_length = 5.0;
        let (inset_start, inset_end) = state.label_insets;
        if !tick_positions.is_empty() && self.axis.shows_ticks() {
            let mut frame = Frame::new(renderer, bounds.size());
            let snap_h = |x| super::plot_area::snap(x, bounds.width);
            let snap_v = |y| super::plot_area::snap(y, bounds.height);
            // Each tick ends half a pixel beyond the guide. Its frame
            // shifts as a unit to meet the inset spine.
            let path = Path::new(|builder| {
                for &tick_pos in tick_positions {
                    let normalized = if value_range > 0.0 {
                        self.mapping.map_to_unit(tick_pos, min_value, max_value) as f32
                    } else {
                        0.5
                    };

                    match self.axis.orientation() {
                        Orientation::Bottom => {
                            let usable = bounds.width - inset_start - inset_end;
                            let x = snap_h(inset_start + normalized * usable);
                            builder.move_to(Point::new(x, -0.5));
                            builder.line_to(Point::new(x, tick_length - 0.5));
                        }
                        Orientation::Top => {
                            let usable = bounds.width - inset_start - inset_end;
                            let x = snap_h(inset_start + normalized * usable);
                            builder.move_to(Point::new(x, bounds.height + 0.5));
                            builder.line_to(Point::new(x, bounds.height - tick_length + 0.5));
                        }
                        Orientation::Left => {
                            let usable = bounds.height - inset_start - inset_end;
                            let y = snap_v(inset_start + usable - normalized * usable);
                            builder.move_to(Point::new(bounds.width - tick_length + 0.5, y));
                            builder.line_to(Point::new(bounds.width + 0.5, y));
                        }
                        Orientation::Right => {
                            let usable = bounds.height - inset_start - inset_end;
                            let y = snap_v(inset_start + usable - normalized * usable);
                            builder.move_to(Point::new(-0.5, y));
                            builder.line_to(Point::new(tick_length - 0.5, y));
                        }
                    }
                }
            });
            frame.stroke(&path, Stroke::default().with_width(1.0).with_color(axis_color));
            let geometry = frame.into_geometry();
            renderer.with_translation(Vector::new(bounds.x, bounds.y) + self.tick_shift, |renderer| {
                renderer.draw_geometry(geometry);
            });
        }

        let secondary = if state.subtitles.is_empty() {
            label_color
        } else {
            let ink = self
                .axis
                .label_color()
                .unwrap_or_else(|| design.axis_label_color())
                .resolve(background, text_pair, &seed, None);
            if ink.a == 0. {
                ink
            } else {
                super::labels::point_ink(ink.scale_alpha(0.74), background, None, text_pair)
            }
        };
        if self.axis.has_labels() && label_color.a > 0. {
            let count = label_data.len().min(tree.children.len()).min(state.labels.len());
            crate::record::Recorder::axis(renderer, self.axis, state, count, || {
                use super::labels;
                (
                    labels::over(label_color, background),
                    labels::over(secondary, background),
                )
            });
        }

        // Rotated labels on horizontal axes draw as canvas text, which can
        // turn; shaped paragraphs can't.
        let rotation = match self.axis.orientation() {
            Orientation::Bottom | Orientation::Top => self.axis.labels.angle.filter(|angle| !angle.is_zero()),
            Orientation::Left | Orientation::Right => None,
        };
        if let Some(angle) = rotation {
            if self.axis.has_labels() {
                self.draw_rotated_labels(tree, renderer, layout, angle, label_color, secondary);
            }
            return;
        }

        let emphasis = (!slots.is_empty() && label_color.a > 0.).then(|| {
            if self.axis.label_color().is_some() {
                label_color
            } else {
                super::labels::point_ink(seed.primary, background, None, text_pair)
            }
        });
        let allow_bold = self.axis.labels.text.or(self.axis.text()).weight.is_none();
        // Then, draw labels at their positions from layout
        for ((i, (pos, _label)), (child_layout, _)) in label_data.iter().enumerate().zip(layout.iter(&tree.children)) {
            let child_bounds = child_layout.bounds();

            // Draw label if we have it
            if i < state.labels.len() && self.axis.has_labels() {
                let paragraph = &state.labels[i];
                let paragraph_bounds = paragraph.min_bounds();

                let tick_space = state.tick_space;
                let label_offset = state.label_offset;

                let orientation = self.axis.orientation();
                let text_align = self.label_alignment();

                let w = paragraph_bounds.width;

                let anchor = match orientation {
                    Orientation::Bottom => {
                        let x = match text_align {
                            TextAlign::Left => child_bounds.x,
                            TextAlign::Center => child_bounds.x - w / 2.0,
                            TextAlign::Right => child_bounds.x - w,
                        };
                        Point::new(x, bounds.y + tick_space + label_offset)
                    }
                    Orientation::Left => {
                        // The title band sits on the outer (left) edge.
                        let col_start = bounds.x + state.title_band();
                        let col_w = bounds.width - tick_space - label_offset - state.title_band();
                        let x = match text_align {
                            TextAlign::Left => col_start,
                            TextAlign::Center => col_start + (col_w - w) / 2.0,
                            TextAlign::Right => col_start + col_w - w,
                        };
                        Point::new(x, child_bounds.y - child_bounds.height / 2.0)
                    }
                    Orientation::Right => {
                        let col_start = bounds.x + tick_space + label_offset;
                        let col_w = bounds.width - tick_space - label_offset - state.title_band();
                        let x = match text_align {
                            TextAlign::Left => col_start,
                            TextAlign::Center => col_start + (col_w - w) / 2.0,
                            TextAlign::Right => col_start + col_w - w,
                        };
                        Point::new(x, child_bounds.y - child_bounds.height / 2.0)
                    }
                    Orientation::Top => {
                        let x = match text_align {
                            TextAlign::Left => child_bounds.x,
                            TextAlign::Center => child_bounds.x - w / 2.0,
                            TextAlign::Right => child_bounds.x - w,
                        };
                        Point::new(
                            x,
                            bounds.y + bounds.height - tick_space - label_offset - child_bounds.height,
                        )
                    }
                };

                let accent = emphasis.filter(|_| slots.iter().any(|slot| slot.matches(orientation, *pos)));
                let ink = accent.unwrap_or(label_color);
                use text::Paragraph;
                // Preserve the cached line breaks of wrapped and fitted labels.
                // Only a single unconstrained line can gain weight in place.
                let raw = paragraph.raw();
                if accent.is_some()
                    && allow_bold
                    && raw.wrapping() == text::Wrapping::None
                    && w * 1.15 <= raw.bounds().width
                    && !paragraph.content().contains('\n')
                {
                    let (align_x, dx) = match text_align {
                        TextAlign::Left => (text::Alignment::Left, 0.),
                        TextAlign::Center => (text::Alignment::Center, w * 0.5),
                        TextAlign::Right => (text::Alignment::Right, w),
                    };
                    renderer.fill_text(
                        text::Text {
                            content: paragraph.content().to_owned(),
                            bounds: Size::INFINITE,
                            size: raw.size(),
                            line_height: raw.line_height(),
                            font: crate::core::Font {
                                weight: crate::core::font::Weight::Bold,
                                ..raw.font()
                            },
                            align_x,
                            align_y: crate::core::alignment::Vertical::Top,
                            shaping: text::Shaping::Basic,
                            wrapping: text::Wrapping::None,
                            ellipsis: text::Ellipsis::default(),
                            hint_factor: renderer.hint_factor(),
                            font_features: Vec::new(),
                            font_variations: Vec::new(),
                            letter_spacing: Default::default(),
                            weight: None,
                        },
                        anchor + Vector::new(dx, 0.),
                        ink,
                        *viewport,
                    );
                } else {
                    renderer.fill_paragraph(raw, anchor, ink, *viewport);
                }
                if let Some(line) = state.subtitle(i) {
                    let difference = w - line.min_bounds().width;
                    let dx = match text_align {
                        TextAlign::Left => 0.,
                        TextAlign::Center => difference * 0.5,
                        TextAlign::Right => difference,
                    };
                    let origin = anchor + Vector::new(dx, paragraph_bounds.height + subtitle::GAP);
                    renderer.fill_paragraph(line.raw(), origin, secondary, *viewport);
                }
            }
        }
    }

    /// Draws the axis title on the guide's outer edge.
    ///
    /// Unlike [`Guide::draw`], the title stays in the gutter when the axis
    /// crosses the plot at a value, so call this without the crossing
    /// offset.
    pub fn draw_title<D>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        design: &D,
        layout: crate::core::Layout,
    ) where
        D: crate::design::Design + ?Sized,
        Renderer: crate::widget::renderer::geometry::Renderer,
    {
        use crate::widget::canvas::{Frame, Text};

        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let Some(title) = state.title.as_ref().filter(|title| !title.content().is_empty()) else {
            return;
        };
        let bounds = layout.bounds();
        let color = self
            .axis
            .label_color()
            .unwrap_or_else(|| design.axis_label_color())
            .resolve(design.background_color(), design.text_pair(), &design.seed(), None);
        let (start, end) = state.label_insets;
        let length = match self.axis.orientation() {
            Orientation::Bottom | Orientation::Top => bounds.width,
            Orientation::Left | Orientation::Right => bounds.height,
        };
        let placement = title.place(self.axis.orientation(), bounds.size(), (start, length - end));

        // Widen the frame along the axis over the corners the title may
        // reach into, since a frame clips to its own size.
        let (before, after) = title.reach();
        let (origin, size) = match self.axis.orientation() {
            Orientation::Bottom | Orientation::Top => (
                Vector::new(bounds.x - before, bounds.y),
                Size::new(bounds.width + before + after, bounds.height),
            ),
            Orientation::Left | Orientation::Right => (
                Vector::new(bounds.x, bounds.y - before),
                Size::new(bounds.width, bounds.height + before + after),
            ),
        };
        let center = placement.center - (origin - Vector::new(bounds.x, bounds.y));
        let mut frame = Frame::new(renderer, size);
        frame.with_save(|frame| {
            frame.translate(Vector::new(center.x, center.y));
            frame.rotate(placement.rotation);
            frame.fill_text(Text {
                content: title.content().to_owned(),
                position: Point::ORIGIN,
                color,
                size: title.size(),
                line_height: text::LineHeight::default(),
                font: title.font(),
                align_x: text::Alignment::Center,
                align_y: crate::core::alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
                ..Text::default()
            });
        });
        let geometry = frame.into_geometry();
        renderer.with_translation(origin, |renderer| {
            renderer.draw_geometry(geometry);
        });
    }

    /// Draws rotated tick labels on a horizontal axis.
    ///
    /// Each label's [`Footprint`] pivot is pinned below (bottom axis) or
    /// above (top axis) its tick, offset so the rotated bounding box starts
    /// at the same distance from the axis as unrotated labels do.
    fn draw_rotated_labels(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        layout: crate::core::Layout,
        angle: crate::axis::Angle,
        color: crate::core::Color,
        secondary: crate::core::Color,
    ) where
        Renderer: crate::widget::renderer::geometry::Renderer,
    {
        use crate::widget::canvas::{Frame, Text};

        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let bounds = layout.bounds();
        let orientation = self.axis.orientation();
        let gap = state.tick_space + state.label_offset;
        // A canvas frame clips to its own size, but edge labels may overhang
        // the guide into the sibling axis gutters (the overflow budget the
        // layout granted), so widen the frame to cover every footprint.
        let footprints: Vec<Footprint> = (0..state.label_info.len().min(state.labels.len()))
            .map(|i| Footprint::rotated(state.label_bounds(i), angle, orientation))
            .collect();
        let reach = footprints.iter().fold(0.0f32, |reach, footprint| {
            reach.max(footprint.before()).max(footprint.after())
        });
        let origin = Vector::new(bounds.x - reach, bounds.y);
        let mut frame = Frame::new(renderer, Size::new(bounds.width + 2.0 * reach, bounds.height));

        for (i, (footprint, (child_layout, _))) in footprints.iter().zip(layout.iter(&tree.children)).enumerate() {
            let tick_x = child_layout.bounds().x - origin.x;
            let pivot_y = match orientation {
                Orientation::Top => bounds.height - gap - (footprint.bounds.y + footprint.bounds.height),
                Orientation::Bottom | Orientation::Left | Orientation::Right => gap - footprint.bounds.y,
            };
            frame.with_save(|frame| {
                frame.translate(Vector::new(tick_x, pivot_y));
                // `Frame::rotate` turns clockwise on screen; label angles
                // are counterclockwise-positive.
                frame.rotate(-angle.as_radians());
                use text::Paragraph;
                let mut paint = |line: &paragraph::Plain<Renderer::Paragraph>, dy, color| {
                    let x = if footprint.pivot.x > 0. {
                        -line.min_bounds().width
                    } else {
                        0.
                    };
                    frame.fill_text(Text {
                        content: line.content().to_owned(),
                        position: Point::new(x, dy - footprint.pivot.y),
                        color,
                        size: line.raw().size(),
                        line_height: text::LineHeight::default(),
                        font: line.raw().font(),
                        align_x: text::Alignment::Left,
                        align_y: crate::core::alignment::Vertical::Top,
                        shaping: text::Shaping::Basic,
                        ..Text::default()
                    });
                };
                paint(&state.labels[i], 0., color);
                if let Some(line) = state.subtitle(i) {
                    paint(line, state.labels[i].min_bounds().height + subtitle::GAP, secondary);
                }
            });
        }

        let geometry = frame.into_geometry();
        renderer.with_translation(origin, |renderer| {
            renderer.draw_geometry(geometry);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoomed_log_windows_keep_readable_ticks() {
        // Four decades keep their powers of ten.
        assert_eq!(log_ticks(1.0, 10_000.0), [1.0, 10.0, 100.0, 1000.0, 10_000.0]);
        // Two powers inside add the 3x steps.
        assert_eq!(log_ticks(18.0, 5688.0), [30.0, 100.0, 300.0, 1000.0, 3000.0]);
        // Within one decade, 1-2-5 steps.
        assert_eq!(log_ticks(15.0, 90.0), [20.0, 50.0]);
        // Too narrow for two steps: the endpoints.
        assert_eq!(log_ticks(21.0, 29.0), [21.0, 29.0]);
    }

    type TestGuide<'a> = Guide<'a, (), crate::widget::Renderer>;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn rotated_footprint_stands_upright_at_ninety_degrees() {
        let fp = Footprint::rotated(
            Size::new(100.0, 20.0),
            crate::axis::Angle::degrees(90.0),
            Orientation::Bottom,
        );
        // The text's end sits at the tick and the label hangs straight down,
        // centered on it.
        assert!(near(fp.before(), 10.0) && near(fp.after(), 10.0), "{fp:?}");
        assert!(near(fp.bounds.y, 0.0) && near(fp.bounds.height, 100.0), "{fp:?}");
    }

    #[test]
    fn rotated_footprint_rising_label_reaches_back_from_its_tick() {
        let fp = Footprint::rotated(
            Size::new(100.0, 20.0),
            crate::axis::Angle::degrees(45.0),
            Orientation::Bottom,
        );
        let c = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(fp.pivot, Point::new(100.0, 10.0));
        assert!(near(fp.before(), 110.0 * c), "before {}", fp.before());
        assert!(near(fp.after(), 10.0 * c), "after {}", fp.after());
        assert!(near(fp.bounds.height, 120.0 * c), "depth {}", fp.bounds.height);
        // The corner nearest the tick pokes slightly above the pivot.
        assert!(near(fp.bounds.y, -10.0 * c));
    }

    #[test]
    fn rotated_footprint_falling_label_mirrors_the_rising_one() {
        let rising = Footprint::rotated(
            Size::new(100.0, 20.0),
            crate::axis::Angle::degrees(45.0),
            Orientation::Bottom,
        );
        let falling = Footprint::rotated(
            Size::new(100.0, 20.0),
            crate::axis::Angle::degrees(-45.0),
            Orientation::Bottom,
        );
        assert_eq!(falling.pivot, Point::new(0.0, 10.0));
        assert!(near(falling.before(), rising.after()));
        assert!(near(falling.after(), rising.before()));
        assert!(near(falling.bounds.height, rising.bounds.height));
    }

    #[test]
    fn rotated_footprint_on_top_axis_rises_away_from_the_plot() {
        let fp = Footprint::rotated(
            Size::new(100.0, 20.0),
            crate::axis::Angle::degrees(45.0),
            Orientation::Top,
        );
        let c = std::f32::consts::FRAC_1_SQRT_2;
        // Starts at the tick and climbs up and to the right.
        assert_eq!(fp.pivot, Point::new(0.0, 10.0));
        assert!(near(fp.after(), 110.0 * c));
        assert!(near(fp.bounds.y + fp.bounds.height, 10.0 * c));
        assert!(near(fp.bounds.y, -110.0 * c));
    }

    #[test]
    fn rotated_footprint_box_matches_the_rotated_extent() {
        let size = Size::new(84.0, 17.0);
        for degrees in [-90.0f32, -60.0, -30.0, -5.0, 10.0, 33.0, 75.0, 90.0] {
            let fp = Footprint::rotated(size, crate::axis::Angle::degrees(degrees), Orientation::Bottom);
            let (sin, cos) = degrees.to_radians().sin_cos();
            let width = size.width * cos.abs() + size.height * sin.abs();
            let height = size.width * sin.abs() + size.height * cos.abs();
            assert!(near(fp.bounds.width, width), "{degrees}°: width {}", fp.bounds.width);
            assert!(
                near(fp.bounds.height, height),
                "{degrees}°: height {}",
                fp.bounds.height
            );
            // The pivot (on the tick) always lies inside the box.
            assert!(fp.before() >= -1e-3 && fp.after() >= -1e-3, "{degrees}°: {fp:?}");
        }
    }

    #[test]
    fn auto_ticks_land_on_multiples_of_the_step() {
        let (ticks, step) = nice_ticks(-6.0, 9.0, 4, Alignment::Auto);
        assert_eq!(step, 5.0);
        assert_eq!(ticks, vec![-5.0, 0.0, 5.0]);
        let (ticks, _) = nice_ticks(-3.0, 3.0, 4, Alignment::Auto);
        assert_eq!(ticks, vec![-2.0, 0.0, 2.0]);
        let (ticks, _) = nice_ticks(18.0, 28.0, 3, Alignment::Auto);
        assert_eq!(ticks, vec![20.0, 25.0]);
    }

    #[test]
    fn auto_ticks_keep_ends_that_sit_on_a_multiple() {
        let (ticks, _) = nice_ticks(0.0, 1.0, 5, Alignment::Auto);
        assert_eq!(ticks.len(), 6);
        assert_eq!(ticks.first(), Some(&0.0));
        assert!((ticks[5] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn named_positions_keep_whole_ticks_only() {
        let (ticks, step) = nice_ticks(0.0, 5.0, 10, Alignment::Auto);
        assert_eq!(step, 0.5);
        assert_eq!(whole_positions(ticks), vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        let (ticks, _) = nice_ticks(-0.4, 3.0, 20, Alignment::Auto);
        assert_eq!(whole_positions(ticks), vec![0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn numeric_intervals_use_the_visible_domain_and_keep_labels_on_grid_lines() {
        use crate::axis::tick::{Frequency, Ticks};

        let axis = Axis::new(Orientation::Left)
            .with_ticks(Ticks {
                frequency: Frequency::Interval(0.5),
                ..Ticks::default()
            })
            .labels(|value: f64| format!("{value:.1}"));
        let guide = Guide::<(), ()>::new(&axis, &[]);
        for length in [None, Some(90.0), Some(800.0)] {
            let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(-0.6, 1.7), length);
            assert_eq!(ticks, [-0.5, 0.0, 0.5, 1.0, 1.5]);
            assert_eq!(
                labels,
                ticks.iter().map(|&v| (v, format!("{v:.1}"))).collect::<Vec<_>>()
            );
        }
        let (_, ticks) = guide.ticks_and_labels(Bounds::exact(1.2, 2.5), None);
        assert_eq!(ticks, [1.5, 2.0, 2.5]);
    }

    #[test]
    fn shared_scatter_axes_keep_the_interval_when_the_domain_grows() {
        use crate::axis::tick::Frequency;
        use crate::facet::{Grid, Scales};

        let panel = |max| {
            let mut data = crate::data(crate::xy([(1.0, 0.1), (2.0, max)]));
            data.y_axis_mut().expect("y axis").ticks_mut().frequency = Frequency::Interval(0.5);
            data
        };
        let grid = Grid::new(vec![panel(1.0), panel(2.5)], 2, Scales::Fixed).expect("two panels");
        for panel in grid.panels() {
            let axis = panel.y_axis_ref().expect("y axis");
            let guide = Guide::<(), ()>::new(axis, &[]);
            let (_, ticks) = guide.ticks_and_labels(guide.compute_axis_bounds(), Some(90.0));
            assert!(ticks.contains(&2.5));
            assert!(ticks.windows(2).all(|pair| pair[1] - pair[0] == 0.5));
        }
    }

    #[test]
    fn interval_labels_keep_fractional_precision_and_explicit_alignment() {
        use crate::axis::tick::{Frequency, Ticks};

        let ticks = Ticks {
            frequency: Frequency::Interval(0.25),
            alignment: Alignment::SnapToEnd,
            ..Ticks::default()
        };
        let axis = Axis::new(Orientation::Bottom).with_ticks(ticks);
        let guide = Guide::<(), ()>::new(&axis, &[]);
        let (labels, positions) = guide.ticks_and_labels(Bounds::exact(0.1, 0.875), None);
        assert_eq!(positions, [0.125, 0.375, 0.625, 0.875]);
        assert_eq!(labels[0].1, "0.125");
        assert_eq!(labels[3].1, "0.875");
    }

    #[test]
    fn invalid_or_unrepresentable_intervals_fall_back_to_the_automatic_grid() {
        use crate::axis::tick::{Frequency, Ticks};

        let axis = Axis::new(Orientation::Bottom);
        let read = |axis: &Axis| Guide::<(), ()>::new(axis, &[]).ticks_and_labels(Bounds::exact(0.0, 1.0), None);
        let expected = read(&axis);
        for step in [f64::NAN, f64::INFINITY, -1.0, 0.0, f64::MIN_POSITIVE, 1.0 / 1024.0] {
            let fixed = axis.clone().with_ticks(Ticks {
                frequency: Frequency::Interval(step),
                ..Ticks::default()
            });
            assert_eq!(read(&fixed), expected);
        }
        let ticks = Ticks {
            frequency: Frequency::Interval(0.1),
            ..Ticks::default()
        };
        assert!(ticks.interval(1e16, 1e16 + 8.0).is_none());
        let (positions, _) = ticks.interval(0.1, 0.3).expect("third multiple");
        assert_eq!(positions, [0.1, 0.2, 0.3]);
    }

    #[test]
    fn automatic_scalar_ticks_use_at_most_five_intervals_and_keep_quarter_steps() {
        let axis = Axis::new(Orientation::Bottom);
        let guide = Guide::<(), ()>::new(&axis, &[]);
        let bounds = Bounds::exact(0.0, 25.0);
        assert_eq!(guide.ticks_and_labels(bounds, Some(770.0)).1, [
            0., 5., 10., 15., 20., 25.
        ]);
        assert_eq!(guide.ticks_and_labels(bounds, Some(230.0)).1, [0., 10., 20.]);
        let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(0.0, 1.25), Some(450.0));
        assert_eq!(ticks, [0., 0.25, 0.5, 0.75, 1., 1.25]);
        assert_eq!(labels[1].1, "0.25");
    }

    #[test]
    fn whole_millions_keep_labels_and_grid_on_the_same_step() {
        let axis = Axis::new(Orientation::Left).labels(|value: f64| format!("{:.0}", value / 1_000_000.0));
        let guide = Guide::<(), ()>::new(&axis, &[]);
        let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(14_000_000.0, 20_000_000.0), Some(432.0));
        let expected: Vec<_> = (14..=20)
            .step_by(2)
            .map(|n| (f64::from(n) * 1_000_000.0, n.to_string()))
            .collect();
        assert_eq!(labels, expected);
        assert_eq!(ticks, expected.iter().map(|&(pos, _)| pos).collect::<Vec<_>>());
    }

    #[test]
    fn wide_line_with_month_names_never_repeats_a_month() {
        let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"];
        let marks = vec![crate::line([3.0, 5.0, 4.0, 6.0, 8.0, 7.0]).into()];
        let axis = Axis::new(Orientation::Bottom).labels(months);
        let guide = Guide::<(), ()>::new(&axis, &marks);
        let bounds = guide.compute_axis_bounds();
        let (labels, _) = guide.ticks_and_labels(bounds, Some(2400.0));
        let names: Vec<&str> = labels.iter().map(|(_, name)| name.as_str()).collect();
        let mut deduped = names.clone();
        deduped.dedup();
        assert_eq!(names, deduped, "repeated names: {names:?}");
        assert!(names.contains(&"Jan") && names.contains(&"Jun"));
    }

    #[test]
    fn hidden_origin_label_drops_only_the_crossing_label() {
        let marks = scatter(&[(-6.0, -3.0), (6.0, 3.0)]);
        let crossing = Axis::new(Orientation::Left).crosses_at(0.0);
        let labels = |axis: &Axis| {
            let guide = Guide::<(), ()>::new(axis, &marks).crossed_by(Some(&crossing));
            let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(-6.0, 6.0), Some(400.0));
            (labels.into_iter().map(|(at, _)| at).collect::<Vec<_>>(), ticks)
        };
        let (shown, ticks) = labels(&Axis::new(Orientation::Bottom));
        assert!(shown.contains(&0.0));
        let (hidden, kept) = labels(&Axis::new(Orientation::Bottom).show_origin_label(false));
        assert!(!hidden.contains(&0.0));
        assert_eq!(hidden.len(), shown.len() - 1);
        assert_eq!(kept, ticks, "the tick itself stays");
    }

    #[test]
    fn edge_axis_has_no_origin_to_hide() {
        let marks = scatter(&[(-6.0, -3.0), (6.0, 3.0)]);
        let edge = Axis::new(Orientation::Left);
        let axis = Axis::new(Orientation::Bottom).show_origin_label(false);
        let guide = Guide::<(), ()>::new(&axis, &marks).crossed_by(Some(&edge));
        let (labels, _) = guide.ticks_and_labels(Bounds::exact(-6.0, 6.0), Some(400.0));
        assert!(labels.iter().any(|(at, _)| *at == 0.0));
    }

    #[test]
    fn broken_axis_skips_the_gap_and_keeps_one_step() {
        let marks = scatter(&[(0.0, 5.0), (1.0, 40.0), (2.0, 960.0), (3.0, 1000.0)]);
        let axis = Axis::new(Orientation::Left).broken(60.0, 940.0);
        let guide = Guide::<(), ()>::new(&axis, &marks);
        let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(0.0, 1000.0), Some(400.0));
        assert!(!ticks.is_empty());
        assert!(ticks.iter().all(|t| *t < 60.0 || *t > 940.0), "{ticks:?}");
        assert!(ticks.iter().any(|t| *t < 60.0) && ticks.iter().any(|t| *t > 940.0));
        let below: Vec<f64> = ticks.iter().copied().filter(|t| *t < 60.0).collect();
        let above: Vec<f64> = ticks.iter().copied().filter(|t| *t > 940.0).collect();
        if let ([a, b, ..], [c, d, ..]) = (below.as_slice(), above.as_slice()) {
            assert_eq!(b - a, d - c, "one step on both sides");
        }
        assert_eq!(labels.len(), ticks.len());

        let mut fixed = axis;
        fixed.ticks_mut().frequency = crate::axis::tick::Frequency::Interval(25.0);
        let guide = Guide::<(), ()>::new(&fixed, &marks);
        let (labels, ticks) = guide.ticks_and_labels(Bounds::exact(0.0, 1000.0), Some(400.0));
        assert!(ticks.contains(&25.0) && ticks.contains(&975.0));
        assert!(ticks.iter().all(|t| *t < 60.0 || *t > 940.0));
        assert_eq!(labels.iter().map(|&(pos, _)| pos).collect::<Vec<_>>(), ticks);
    }

    #[test]
    fn breaks_only_bend_bottom_and_left_guides() {
        let marks = scatter(&[(0.0, 0.0), (1.0, 1000.0)]);
        let left = Axis::new(Orientation::Left).broken(100.0, 900.0);
        let right = Axis::new(Orientation::Right).broken(100.0, 900.0);
        assert!(Guide::<(), ()>::new(&left, &marks).mapping().gap.is_some());
        assert!(Guide::<(), ()>::new(&right, &marks).mapping().gap.is_none());
    }

    #[test]
    fn snapped_ticks_count_from_their_end() {
        let (start, _) = nice_ticks(-6.0, 9.0, 4, Alignment::SnapToStart);
        assert_eq!(start, vec![-6.0, -1.0, 4.0, 9.0]);
        let (end, _) = nice_ticks(-6.0, 9.0, 4, Alignment::SnapToEnd);
        assert_eq!(end, vec![-6.0, -1.0, 4.0, 9.0]);
        let (end, _) = nice_ticks(-7.0, 9.0, 4, Alignment::SnapToEnd);
        assert_eq!(end, vec![-6.0, -1.0, 4.0, 9.0]);
    }

    #[test]
    fn extent_tracks_smallest_positive_value() {
        let mut extent = Extent::EMPTY;
        for v in [0.0, -3.0, 4.0, f64::NAN, 0.25, 90.0] {
            extent.include(v);
        }
        assert_eq!(extent.range(), (-3.0, 90.0));
        assert_eq!(extent.min_positive, 0.25);
        assert_eq!(Extent::EMPTY.range(), (0.0, 1.0));
    }

    fn scatter(points: &[(f64, f64)]) -> Vec<crate::Mark> {
        vec![crate::Mark::from(crate::xy(points.to_vec()))]
    }

    #[test]
    fn a_fixed_floor_survives_step_padding_and_outward_tick_rounding() {
        use crate::waterfall;
        use crate::waterfall::EntryKind;

        let bridge = crate::waterfall([
            waterfall::entry(195.5, EntryKind::Total),
            waterfall::entry(1.0, EntryKind::Increase),
            waterfall::entry(0.4, EntryKind::Increase),
            waterfall::entry(-3.0, EntryKind::Decrease),
            waterfall::entry(-2.5, EntryKind::Decrease),
            waterfall::entry(191.4, EntryKind::Total),
        ]);
        let marks = [crate::Mark::from(bridge)];
        let axis = crate::Waterfall::y_axis().with_bounds(185.0, None);
        let guide = TestGuide::new(&axis, &marks);
        let bounds = guide.compute_axis_bounds();
        assert_eq!(bounds.as_tuple(), (185.0, 205.0));

        for length in [160.0, 320.0] {
            let (labels, ticks) = guide.ticks_and_labels(bounds, Some(length));
            assert!(!ticks.is_empty());
            assert!(ticks.iter().all(|tick| (185.0..=205.0).contains(tick)));
            assert!(labels.iter().all(|(at, _)| ticks.contains(at)));
        }
    }

    #[test]
    fn each_value_axis_rounds_only_its_free_end() {
        let data = crate::Data::from(crate::line([14.8, 15.1, 19.3]))
            .y_axis_bounds(14.0, None)
            .secondary([crate::Mark::from(crate::line([-8.1, -5.3, -2.7]))])
            .right_axis(|axis| axis.with_bounds(None, -2.5));
        let left = TestGuide::new(data.y_axis_ref().unwrap(), data.primary().marks());
        let right = TestGuide::new(data.secondary.y_axis.as_ref().unwrap(), data.secondary.marks());
        assert_eq!(left.compute_axis_bounds().as_tuple(), (14.0, 20.0));
        assert_eq!(right.compute_axis_bounds().as_tuple(), (-9.0, -2.5));
        assert_eq!(left.with_nice(false).compute_axis_bounds().as_tuple(), (14.0, 19.3));
        assert_eq!(right.with_nice(false).compute_axis_bounds().as_tuple(), (-8.1, -2.5));
    }

    #[test]
    fn an_anchored_axis_keeps_a_pinned_endpoint_even_at_a_flat_zero() {
        let axis = Axis::new(Orientation::Left).with_kind(Kind::ScalarAnchored);
        let marks = scatter(&[(0.0, 0.0), (1.0, 0.0)]);
        for (lower, upper, expected) in [
            (Some(0.0), None, (0.0, 1.0)),
            (None, Some(0.0), (-1.0, 0.0)),
            (Some(-2.5), Some(2.5), (-2.5, 2.5)),
        ] {
            let pinned = axis.clone().with_bounds(lower, upper);
            assert_eq!(
                TestGuide::new(&pinned, &marks).compute_axis_bounds().as_tuple(),
                expected
            );
        }
        let marks = scatter(&[(0.0, -8.1), (1.0, -2.7)]);
        let floor = axis.clone().with_bounds(-10.0, None);
        assert_eq!(
            TestGuide::new(&floor, &marks).compute_axis_bounds().as_tuple(),
            (-10.0, 0.0)
        );
        let auto = TestGuide::new(&axis, &marks).compute_axis_bounds();
        assert!(auto.min() <= -8.1);
        assert_eq!(auto.max(), 0.0);
        let ceiling = axis.with_bounds(None, -2.5);
        assert_eq!(
            TestGuide::new(&ceiling, &marks).compute_axis_bounds().as_tuple(),
            (-9.0, -2.5)
        );
    }

    #[test]
    fn a_log_axis_rounds_only_the_automatic_end_to_a_decade() {
        let marks = scatter(&[(3.0, 1.0), (450.0, 2.0)]);
        let bounds = |axis: &Axis, marks: &[crate::Mark]| {
            TestGuide::new(axis, marks)
                .with_transform(crate::Transform::Log)
                .compute_axis_bounds()
                .as_tuple()
        };
        let axis = Axis::new(Orientation::Bottom);
        assert_eq!(bounds(&axis.clone().with_bounds(2.0, None), &marks), (2.0, 1000.0));
        assert_eq!(bounds(&axis.clone().with_bounds(None, 500.0), &marks), (1.0, 500.0));
        let flat = scatter(&[(100.0, 1.0), (100.0, 2.0)]);
        assert_eq!(bounds(&axis.with_bounds(None, 100.0), &flat), (10.0, 100.0));
    }

    #[test]
    fn log_x_nice_domain_ignores_nonpositive_samples() {
        let marks = scatter(&[(0.0, 1.0), (-2.0, 1.0), (3.0, 1.0), (450.0, 2.0)]);
        let axis = Axis::new(Orientation::Bottom);
        let guide = TestGuide::new(&axis, &marks).with_transform(crate::Transform::Log);
        let bounds = guide.compute_axis_bounds();
        assert_eq!(bounds.as_tuple(), (1.0, 1000.0));
    }

    #[test]
    fn log_x_without_nice_keeps_the_positive_data_range() {
        let marks = scatter(&[(0.0, 1.0), (3.0, 1.0), (450.0, 2.0)]);
        let axis = Axis::new(Orientation::Bottom);
        let guide = TestGuide::new(&axis, &marks)
            .with_transform(crate::Transform::Log)
            .with_nice(false);
        assert_eq!(guide.compute_axis_bounds().as_tuple(), (3.0, 450.0));
    }

    #[test]
    fn log_x_explicit_zero_lower_bound_clamps_to_four_decades() {
        let marks = scatter(&[(3.0, 1.0), (450.0, 2.0)]);
        let axis = Axis::new(Orientation::Bottom).with_bounds(0.0, 1000.0);
        let guide = TestGuide::new(&axis, &marks).with_transform(crate::Transform::Log);
        assert_eq!(guide.compute_axis_bounds().as_tuple(), (0.1, 1000.0));
    }

    #[test]
    fn log_axis_without_positive_data_falls_back_to_one_decade() {
        let marks = scatter(&[(-5.0, 1.0), (0.0, 2.0)]);
        let axis = Axis::new(Orientation::Bottom);
        let guide = TestGuide::new(&axis, &marks).with_transform(crate::Transform::Log);
        assert_eq!(guide.compute_axis_bounds().as_tuple(), (1.0, 10.0));
    }

    #[test]
    fn log_x_ticks_land_on_decades() {
        let marks = scatter(&[(0.02, 1.0), (4000.0, 2.0)]);
        let axis = Axis::new(Orientation::Bottom);
        let guide = TestGuide::new(&axis, &marks).with_transform(crate::Transform::Log);
        let bounds = guide.compute_axis_bounds();
        assert_eq!(bounds.as_tuple(), (0.01, 10_000.0));
        let (labels, ticks) = guide.ticks_and_labels(bounds, Some(600.0));
        assert_eq!(ticks.len(), 7);
        let texts: Vec<&str> = labels.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts, ["0.01", "0.1", "1", "10", "100", "1000", "10000"]);
    }

    #[test]
    fn reversed_axis_swaps_edge_labels() {
        let marks = scatter(&[(0.0, 0.0), (10.0, 10.0)]);
        let labels: Vec<(f64, String)> = [0.0, 5.0, 10.0].iter().map(|v| (*v, v.to_string())).collect();
        let forward = Axis::new(Orientation::Left);
        let reversed = Axis::new(Orientation::Left).reverse();
        assert_eq!(
            TestGuide::new(&forward, &marks).edge_label_indices(&labels, 0.0, 10.0),
            (0, 2)
        );
        assert_eq!(
            TestGuide::new(&reversed, &marks).edge_label_indices(&labels, 0.0, 10.0),
            (2, 0)
        );
        assert_eq!(
            TestGuide::new(&reversed, &marks).mapping().order,
            crate::axis::Order::Reverse
        );
    }

    /// Helper to create a timestamp from date components using jiff
    fn ymd_to_timestamp(year: i16, month: i8, day: i8) -> i64 {
        jiff::civil::date(year, month, day)
            .to_zoned(TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_second()
    }

    #[test]
    fn test_interval_floor_minutes() {
        // 12:07:30 should floor to 12:00:00 for 5-minute intervals
        // (jiff floors to the unit, not to multiples)
        let base = ymd_to_timestamp(2024, 6, 15) + 12 * 3600; // 12:00:00
        let ts_12_07_30 = base + 7 * 60 + 30; // 12:07:30
        let interval = TimeInterval::new(TimeUnit::Minute, 5);
        let floored = interval.floor(ts_12_07_30);

        // Should floor to 12:07:00 (minute boundary)
        // Note: jiff rounds to the unit, so 5-min interval floors to minute
        assert_eq!(floored % 60, 0, "Should be on minute boundary");
    }

    #[test]
    fn test_interval_floor_hours() {
        let base = ymd_to_timestamp(2024, 6, 15);
        let ts_14_37 = base + 14 * 3600 + 37 * 60; // 14:37:00
        let interval = TimeInterval::new(TimeUnit::Hour, 1);
        let floored = interval.floor(ts_14_37);

        // Should be 14:00:00
        let expected = base + 14 * 3600;
        assert_eq!(floored, expected);
    }

    #[test]
    fn test_interval_floor_days() {
        // Any time on 2024-06-15 should floor to midnight UTC
        let midnight = ymd_to_timestamp(2024, 6, 15);
        let ts = midnight + 12 * 3600; // 12:00:00
        let interval = TimeInterval::new(TimeUnit::Day, 1);
        let floored = interval.floor(ts);

        assert_eq!(floored, midnight);
    }

    #[test]
    fn test_interval_floor_months() {
        // 2024-06-15 should floor to 2024-06-01 for 1-month intervals
        let june_15 = ymd_to_timestamp(2024, 6, 15);
        let interval = TimeInterval::new(TimeUnit::Month, 1);
        let floored = interval.floor(june_15);

        let expected = ymd_to_timestamp(2024, 6, 1);
        assert_eq!(floored, expected);

        // For 3-month (quarter) intervals, June should floor to April (Q2 start)
        let interval_q = TimeInterval::new(TimeUnit::Month, 3);
        let floored_q = interval_q.floor(june_15);
        let expected_q = ymd_to_timestamp(2024, 4, 1);
        assert_eq!(floored_q, expected_q);
    }

    #[test]
    fn test_interval_advance() {
        let base = ymd_to_timestamp(2024, 6, 15) + 12 * 3600; // 12:00:00

        // Advance by 15 minutes
        let interval = TimeInterval::new(TimeUnit::Minute, 15);
        let next = interval.advance(base);
        assert_eq!(next, base + 15 * 60);

        // Advance by 1 month from 2024-06-01
        let june_1 = ymd_to_timestamp(2024, 6, 1);
        let interval_m = TimeInterval::new(TimeUnit::Month, 1);
        let july_1 = interval_m.advance(june_1);
        assert_eq!(july_1, ymd_to_timestamp(2024, 7, 1));

        // Advance by 1 year
        let jan_2024 = ymd_to_timestamp(2024, 1, 1);
        let interval_y = TimeInterval::new(TimeUnit::Year, 1);
        let jan_2025 = interval_y.advance(jan_2024);
        assert_eq!(jan_2025, ymd_to_timestamp(2025, 1, 1));
    }

    #[test]
    fn test_select_interval() {
        // 1 hour range, target 6 ticks -> ~10 min per tick
        let interval = select_time_interval(3600.0, 6);
        assert_eq!(interval.unit, TimeUnit::Minute);
        assert_eq!(interval.count, 10);

        // 6 hour range, target 6 ticks -> ~1 hour per tick
        let interval = select_time_interval(6.0 * 3600.0, 6);
        assert_eq!(interval.unit, TimeUnit::Hour);
        assert_eq!(interval.count, 1);

        // 1 day range, target 6 ticks -> ~4 hours per tick
        let interval = select_time_interval(24.0 * 3600.0, 6);
        assert_eq!(interval.unit, TimeUnit::Hour);
        assert_eq!(interval.count, 4);

        // 1 year range, target 6 ticks -> ~2 months per tick -> selects 3 months
        // (365*24*3600)/6 = 5,256,000 secs; 3 months ≈ 7,776,000 is first >= target
        let interval = select_time_interval(365.0 * 24.0 * 3600.0, 6);
        assert_eq!(interval.unit, TimeUnit::Month);
        assert_eq!(interval.count, 3);
    }

    #[test]
    fn test_nice_time_ticks_one_hour() {
        // 1 hour from 12:00 to 13:00
        let base = ymd_to_timestamp(2024, 6, 15) + 12 * 3600;
        let min = base as f64;
        let max = min + 3600.0;

        let (ticks, interval) = nice_time_ticks(min, max, 6, Alignment::Auto);

        // Should select 10-minute intervals
        assert_eq!(interval.unit, TimeUnit::Minute);
        assert_eq!(interval.count, 10);

        // Verify ticks are at 10-minute boundaries
        for tick in &ticks {
            assert_eq!(tick % 600, 0, "Tick {} not aligned to 10 minutes", tick);
        }

        // Should have 6-7 ticks (depends on whether 13:00 is included)
        assert!(
            ticks.len() >= 6 && ticks.len() <= 7,
            "Expected 6-7 ticks, got {}",
            ticks.len()
        );
    }

    #[test]
    fn test_target_tick_count_short_extent() {
        // 100 px vertical numeric axis: 100 / 36 = 2.77 -> floor 2
        let n = target_tick_count(Some(100.0), Kind::Scalar, Orientation::Left);
        assert!((2..=3).contains(&n), "short y-axis should produce 2-3 ticks, got {}", n);
    }

    #[test]
    fn test_target_tick_count_tall_extent() {
        // 500 px vertical numeric axis: 500 / 36 = 13.88 -> clamped to 12
        let n = target_tick_count(Some(500.0), Kind::Scalar, Orientation::Left);
        assert!(
            (6..=12).contains(&n),
            "tall y-axis should produce 6-12 ticks, got {}",
            n
        );
    }

    #[test]
    fn test_target_tick_count_wide_x_axis() {
        // 700 px horizontal numeric axis: 700 / 70 = 10
        let n = target_tick_count(Some(700.0), Kind::Scalar, Orientation::Bottom);
        assert_eq!(n, 10, "wide x-axis at 700px with 70px spacing should yield 10");
    }

    #[test]
    fn test_target_tick_count_narrow_x_time_axis() {
        // 180 px horizontal time axis: 180 / 90 = 2
        let n = target_tick_count(Some(180.0), Kind::Time, Orientation::Bottom);
        assert_eq!(n, 2, "narrow x-time axis at 180px should yield 2");
    }

    #[test]
    fn test_target_tick_count_zero_extent_falls_back() {
        assert_eq!(target_tick_count(Some(0.0), Kind::Scalar, Orientation::Left), 6);
        assert_eq!(target_tick_count(Some(-50.0), Kind::Scalar, Orientation::Left), 6);
        assert_eq!(target_tick_count(Some(f32::NAN), Kind::Scalar, Orientation::Left), 6);
        assert_eq!(target_tick_count(None, Kind::Scalar, Orientation::Left), 6);
    }

    #[test]
    fn test_target_tick_count_clamped_max() {
        // Arbitrarily huge extent should still clamp to 12.
        let n = target_tick_count(Some(100_000.0), Kind::Scalar, Orientation::Left);
        assert_eq!(n, 12, "huge extent should clamp to 12");
        let n = target_tick_count(Some(100_000.0), Kind::Time, Orientation::Bottom);
        assert_eq!(n, 12, "huge x-time extent should clamp to 12");
    }

    #[test]
    fn test_target_tick_count_clamped_min() {
        // Tiny extent (below 2 * spacing) should still produce at least 2.
        let n = target_tick_count(Some(20.0), Kind::Scalar, Orientation::Left);
        assert_eq!(n, 2, "tiny y-axis should clamp up to 2");
        let n = target_tick_count(Some(20.0), Kind::Time, Orientation::Bottom);
        assert_eq!(n, 2, "tiny x-time axis should clamp up to 2");
    }

    #[test]
    fn test_target_tick_count_categorical_fallback() {
        // Categorical axes don't use this path in practice, but if they do,
        // keep the historical default rather than derive a surprising count.
        let n = target_tick_count(Some(400.0), Kind::Categorical, Orientation::Bottom);
        assert_eq!(n, 6);
    }

    #[test]
    fn test_interval_format() {
        let ts = ymd_to_timestamp(2024, 6, 15) + 14 * 3600 + 30 * 60; // 14:30:00

        let minute_interval = TimeInterval::new(TimeUnit::Minute, 10);
        assert_eq!(minute_interval.format(ts), "14:30");

        let day_interval = TimeInterval::new(TimeUnit::Day, 1);
        assert_eq!(day_interval.format(ts), "Jun 15");

        let month_interval = TimeInterval::new(TimeUnit::Month, 1);
        assert_eq!(month_interval.format(ts), "Jun 2024");

        let year_interval = TimeInterval::new(TimeUnit::Year, 1);
        assert_eq!(year_interval.format(ts), "2024");
    }
}

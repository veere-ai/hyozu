//! Renders [`crate::mark::Annotation`]: subject, connector and note.
//!
//! Layout runs in two steps. [`Annotation::layout`] shapes the note text,
//! which needs only the renderer. Once every other series has laid out,
//! [`Annotation::place`] resolves the target to a pixel anchor (through the
//! domain's per-axis mappings, or through the rendered geometry of the
//! targeted mark) and computes a [`Placement`]: the subject, the connector
//! route and the note box. `draw` only paints the cached placement.
//!
//! Annotations move with the marks' [`crate::animation::Tick`]: on mount
//! they fade in over the end of the entrance, once the marks they point at
//! have mostly drawn, and on a data change they glide from their previous
//! anchor to the new one (see [`Motion`]).
use super::{Domain, Series, line, rule, to_pixel};
use crate::Orientation;
use crate::chart::labels;
use crate::core::text::{self, paragraph};
use crate::core::widget::{Tree, tree};
use crate::core::{Point, Rectangle, Size, Vector};
use crate::data::Datum;
use crate::mark::annotation::{Connector, End, Subject, Target};
use crate::mark::text::TextAlign;
use crate::widget::canvas::{Frame, LineCap, LineJoin, Path, Stroke};
use crate::widget::renderer::geometry;

/// Gap between the title and the body.
const LINE_GAP: f32 = 2.0;
/// Space between the symbol and the text column.
const ICON_GAP: f32 = 5.0;
/// Note padding with a background plate.
const PLATE_PADDING: f32 = 6.0;
/// Note padding without a background, so the connector doesn't touch text.
const BARE_PADDING: f32 = 3.0;
/// Arrowhead length along the connector.
const ARROW_LENGTH: f32 = 7.0;
/// Arrowhead half-width across the connector.
const ARROW_HALF_WIDTH: f32 = 3.5;
/// Radius of the dot end.
const DOT_RADIUS: f32 = 2.5;
const GUIDE_WIDTH: f32 = 1.;
/// Tolerance for an anchor sitting exactly on the data rectangle's edge.
const EDGE_TOLERANCE: f32 = 0.5;
/// Entrance progress at which a mounting annotation starts to fade in.
const FADE_START: f32 = 0.6;

/// State for an annotation: the shaped note text and its placement.
pub struct State<P>
where
    P: text::Paragraph,
{
    /// The note title, shaped in `layout`. Empty without a title.
    pub title: paragraph::Plain<P>,
    /// The note body, shaped in `layout`. Empty without a body.
    pub body: paragraph::Plain<P>,
    /// Where everything lands, or `None` when the target is hidden.
    pub placement: Option<Placement>,
    /// Precut dashes when a settled guide crosses a visible marker.
    guide: Option<Path>,
    /// Entrance and transition lifecycle, shared with the marks.
    pub tick: crate::animation::Tick,
    /// The anchor before a data change, which the annotation glides from.
    /// `None` on mount, when it fades in instead.
    pub previous_anchor: Option<Point>,
}

/// How far into its animation an annotation is drawn: a shift from its
/// placement and an opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// Added to every part of the placement.
    pub offset: Vector,
    /// Multiplies the annotation's colors.
    pub alpha: f32,
}

impl Motion {
    /// Fully arrived: no shift, fully opaque.
    pub const SETTLED: Self = Self {
        offset: Vector::ZERO,
        alpha: 1.0,
    };

    /// The motion at eased `progress` toward `anchor`. With a `previous`
    /// anchor the annotation glides from it, fully opaque; without one it
    /// stays put and fades in over the last stretch of the entrance.
    pub fn new(progress: f32, previous: Option<Point>, anchor: Point) -> Self {
        let progress = progress.clamp(0.0, 1.0);
        match previous {
            Some(from) => Self {
                offset: (from - anchor) * (1.0 - progress),
                alpha: 1.0,
            },
            None => Self {
                offset: Vector::ZERO,
                alpha: ((progress - FADE_START) / (1.0 - FADE_START)).clamp(0.0, 1.0),
            },
        }
    }
}

/// The resolved pixel geometry of one annotation, in plot-local
/// coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The target's pixel position.
    pub anchor: Point,
    /// The highlight drawn at the anchor.
    pub subject: Subject,
    /// The connector from the subject edge to the note, if any.
    pub route: Option<Route>,
    /// The note box, padding included.
    pub note: Rectangle,
    /// Top-left of the title paragraph.
    pub title: Point,
    /// Top-left of the body paragraph.
    pub body: Point,
    /// The data rectangle the subject is clipped to.
    pub content: Rectangle,
}

/// The path a connector takes. Every route starts on the subject edge and
/// ends where it meets the note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Route {
    /// A straight segment.
    Line { from: Point, to: Point },
    /// Two segments meeting at `corner`.
    Elbow { from: Point, corner: Point, to: Point },
    /// A quadratic Bézier through `control`.
    Curve { from: Point, control: Point, to: Point },
}

/// The shaped note's text extents, which [`Placement::new`] lays out.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Text {
    /// Title extent, zero without a title.
    pub title: Size,
    /// Body extent, zero without a body.
    pub body: Size,
}

/// An annotation series.
pub struct Annotation<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(super) data: &'a crate::mark::Annotation,
    /// Mirrors [`crate::Data::animate`]; `false` draws the annotation
    /// settled from the first frame.
    animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

impl Route {
    /// Where the route leaves the subject.
    pub fn from(&self) -> Point {
        match *self {
            Route::Line { from, .. } | Route::Elbow { from, .. } | Route::Curve { from, .. } => from,
        }
    }

    /// Where the route meets the note.
    pub fn to(&self) -> Point {
        match *self {
            Route::Line { to, .. } | Route::Elbow { to, .. } | Route::Curve { to, .. } => to,
        }
    }

    /// The point the first leg heads toward: the next vertex, or the
    /// control point of a curve.
    fn heading(&self) -> Point {
        match *self {
            Route::Line { to, .. } => to,
            Route::Elbow { corner, .. } => corner,
            Route::Curve { control, .. } => control,
        }
    }
}

impl Placement {
    /// Lays out an annotation at `anchor`, or returns `None` when the anchor
    /// is hidden: non-finite, or outside the `content` data rectangle.
    ///
    /// The note box sits `offset` pixels from the anchor, grows away from
    /// it, and is nudged back inside `bounds` (the plot area) when it would
    /// leave it; the connector follows the nudged box.
    pub fn new(
        data: &crate::mark::Annotation,
        anchor: Point,
        text: Text,
        content: Rectangle,
        bounds: Rectangle,
    ) -> Option<Self> {
        if !anchor.x.is_finite() || !anchor.y.is_finite() || !content.expand(EDGE_TOLERANCE).contains(anchor) {
            return None;
        }

        let padding = note_padding(data);
        let has_title = text.title.width > 0.0;
        let has_body = text.body.width > 0.0;
        let gap = if has_title && has_body { LINE_GAP } else { 0.0 };
        let inner = Size::new(
            text.title.width.max(text.body.width),
            text.title.height + gap + text.body.height,
        );
        let icon = data.note.icon.as_ref().map_or(0.0, |icon| icon.extent);
        let leading = if icon > 0.0 && (has_title || has_body) {
            icon + ICON_GAP
        } else {
            icon
        };
        let height = inner.height.max(icon);
        let size = Size::new(leading + inner.width + 2.0 * padding, height + 2.0 * padding);

        let (dx, dy) = data.offset;
        let attach = Point::new(anchor.x + dx, anchor.y + dy);
        let x = side(attach.x, dx, size.width);
        let y = side(attach.y, dy, size.height);
        let desired = Rectangle::new(Point::new(x, y), size);
        let note = clamp(desired, bounds);
        let attach = attach + Vector::new(note.x - desired.x, note.y - desired.y);

        let align = |width: f32| match data.note.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => (inner.width - width) / 2.0,
            TextAlign::Right => inner.width - width,
        };
        let left = note.x + padding + leading;
        let top = note.y + padding + (height - inner.height) / 2.0;
        let title = Point::new(left + align(text.title.width), top);
        let body = Point::new(left + align(text.body.width), top + text.title.height + gap);

        let route = if note.contains(anchor) {
            None
        } else {
            route(data.connector, data.subject, anchor, attach)
        };

        Some(Self {
            anchor,
            subject: data.subject,
            route,
            note,
            title,
            body,
            content,
        })
    }
}

impl<'a, Message, Renderer> Annotation<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    /// Create a new annotation series borrowing data.
    pub fn new(data: &'a crate::mark::Annotation) -> Self {
        Self {
            data,
            animate: true,
            _marker: std::marker::PhantomData,
        }
    }

    /// Set from [`super::PlotArea::with_animate`].
    pub(crate) fn set_animate(&mut self, animate: bool) {
        self.animate = animate;
    }

    /// Returns the initial tree state.
    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State<Renderer::Paragraph>>(),
            state: tree::State::new(State::<Renderer::Paragraph> {
                title: paragraph::Plain::default(),
                body: paragraph::Plain::default(),
                placement: None,
                guide: None,
                tick: crate::animation::Tick::new(),
                previous_anchor: None,
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    /// Reconcile the tree with the current annotation.
    pub(super) fn diff(&self, _tree: &mut Tree) {
        // No children to diff
    }

    /// Shapes the note text. Placement waits for [`Annotation::place`],
    /// since an entry target reads geometry the other series lay out.
    pub fn layout(&self, tree: &mut Tree, renderer: &Renderer, design: Option<&dyn crate::design::Design>) {
        let state = tree.state.downcast_mut::<State<Renderer::Paragraph>>();
        let font = design
            .map(|d| d.data_label_text().resolved_font(renderer.font()))
            .unwrap_or_else(|| renderer.font());
        let mut title_font = font;
        title_font.weight = crate::core::font::Weight::Bold;
        let note = &self.data.note;
        shape(
            &mut state.title,
            note.title.as_deref(),
            self.data.title_size(),
            title_font,
            note.wrap,
            note.align,
            renderer,
        );
        shape(
            &mut state.body,
            note.body.as_deref(),
            self.data.body_size(),
            font,
            note.wrap,
            note.align,
            renderer,
        );
        state.placement = None;
        state.guide = None;
    }

    /// Resolves the target and caches the [`Placement`].
    ///
    /// `index` is this annotation's position in `series`, which shares
    /// indices with `children`. `area` is the range of `series` that forms
    /// this annotation's plotting area (primary or secondary), the space an
    /// entry target's mark index counts in.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &self,
        children: &mut [Tree],
        index: usize,
        series: &[Series<'_, Message, Renderer>],
        area: std::ops::Range<usize>,
        domain: &Domain,
        content: Rectangle,
        bounds: Rectangle,
    ) {
        let anchor = match self.data.target {
            Target::Coordinates(datum) => Some(to_pixel(domain, content, datum)),
            Target::Entry {
                mark,
                series: series_index,
                index: datum,
            } => {
                let target = area.start + mark;
                (area.contains(&target) && target != index)
                    .then(|| entry_anchor(&series[target], &children[target], series_index, datum, domain, content))
                    .flatten()
            }
        };

        let state = children[index].state.downcast_mut::<State<Renderer::Paragraph>>();
        let text = Text {
            title: extent(&state.title, self.data.note.title.is_some()),
            body: extent(&state.body, self.data.note.body.is_some()),
        };
        state.placement = anchor.and_then(|anchor| Placement::new(self.data, anchor, text, content, bounds));
    }

    /// A nudge can use the whole plot, including the insets around the data.
    /// Only a requested connector lost to the note covering its anchor counts.
    pub(crate) fn overflows(&self, placement: Placement, available: Size) -> bool {
        let note = &self.data.note;
        let has_text = [note.title.as_deref(), note.body.as_deref()]
            .into_iter()
            .flatten()
            .any(|text| !text.trim().is_empty());
        has_text
            && (placement.note.width > available.width
                || placement.note.height > available.height
                || (self.data.connector != Connector::None && placement.note.contains(placement.anchor)))
    }

    /// Entry indices start over on the secondary axes. Coordinate targets
    /// stay visible independently of the legend.
    pub(crate) fn target_name<'plot>(
        &self,
        plot: &'plot super::PlotArea<'a, Message, Renderer>,
        side: super::AxisSide,
    ) -> Option<&'plot str> {
        let Target::Entry { mark, series, .. } = self.data.target else {
            return None;
        };
        let start = plot.axis_side.iter().position(|&candidate| candidate == side)?;
        match plot.series.get(start + mark)? {
            Series::Line(line) => line.data.name(),
            Series::Xy(xy) => xy.data.name(),
            Series::Area(area) => area.data.series(series)?.name(),
            Series::Bars(bars) => bars.data.series(series)?.name(),
            _ => None,
        }
    }

    pub(super) fn interrupt(&self, state: &mut State<Renderer::Paragraph>, markers: &[line::Footprint]) {
        if let Some(Placement {
            anchor,
            content,
            subject: Subject::Guide(side),
            ..
        }) = state.placement
        {
            state.guide = cut_guide(anchor, guide_end(anchor, content, side), markers);
        }
    }

    /// Paints the cached placement. Called after every other series and
    /// their data labels, so annotations sit on top.
    pub fn draw<Theme>(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        layout: crate::core::Layout,
        viewport: &Rectangle,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State<Renderer::Paragraph>>();
        let Some(placement) = state.placement else {
            return;
        };
        let motion = if self.animate {
            Motion::new(state.tick.progress(), state.previous_anchor, placement.anchor)
        } else {
            Motion::SETTLED
        };
        if motion.alpha <= 0.0 {
            return;
        }

        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();
        let text_color = theme.text_color().resolve(background, text_pair, &seed, None);
        let color = self
            .data
            .color
            .map_or(text_color, |c| c.resolve(background, text_pair, &seed, None));
        // The title sits on the note, but its inherited stroke sits on the plot.
        // Resolve contrast before the entrance fade so the color stays stable.
        let stroke = if self.data.note.background.is_some()
            && color.a > 0.
            && labels::over(color, background).relative_contrast(background) < 3.
        {
            labels::point_ink(color, background, None, text_pair)
        } else {
            color
        };
        let stroke = stroke.scale_alpha(motion.alpha);
        let color = color.scale_alpha(motion.alpha);
        let text_color = text_color.scale_alpha(motion.alpha);

        let bounds = layout.bounds();
        let origin = Vector::new(bounds.x, bounds.y);

        // The subject stays inside the data rectangle, which holds still
        // while the annotation glides.
        // A settled guide already ends on the axis. Keep its frame in the
        // same coordinates as the markers and connector, including plot insets.
        let subject_bounds = if matches!(placement.subject, Subject::Guide(_)) && motion.offset == Vector::ZERO {
            bounds
        } else {
            placement.content + origin
        };
        if let Some(clip) = subject_bounds.intersection(viewport) {
            let mut frame = Frame::new(renderer, bounds.size());
            draw_subject(&mut frame, &placement, motion.offset, stroke, state.guide.as_ref());
            let geometry = frame.into_geometry();
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(origin, |renderer| renderer.draw_geometry(geometry));
            });
        }

        let translation = origin + motion.offset;
        // The connector and note may use the plot area's breathing room.
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let mut frame = Frame::new(renderer, bounds.size());
        if let Some(route) = placement.route {
            if matches!(placement.subject, Subject::Guide(_)) && self.data.end == End::Dot {
                frame.fill(&Path::circle(route.from(), DOT_RADIUS * 2.5), stroke.scale_alpha(0.18));
            }
            draw_route(&mut frame, route, self.data.end, stroke);
        }
        if let Some(fill) = self.data.note.background {
            let fill = fill
                .resolve(background, text_pair, &seed, None)
                .scale_alpha(motion.alpha);
            let plate = Path::rounded_rectangle(placement.note.position(), placement.note.size(), 4.0.into());
            frame.fill(&plate, fill);
            frame.stroke(
                &plate,
                Stroke::default().with_width(1.0).with_color(color.scale_alpha(0.35)),
            );
        }
        if let Some(icon) = &self.data.note.icon {
            let x = placement.note.x + note_padding(self.data);
            let y = placement.note.center_y() - icon.extent / 2.0;
            frame.translate(Vector::new(x, y));
            if let Some(width) = icon.stroke {
                let stroke = Stroke::default()
                    .with_color(color)
                    .with_width(width)
                    .with_line_cap(LineCap::Round)
                    .with_line_join(LineJoin::Round);
                frame.stroke(&icon.path, stroke);
            } else {
                frame.fill(&icon.path, color);
            }
        }
        let geometry = frame.into_geometry();
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(translation, |renderer| renderer.draw_geometry(geometry));
            if self.data.note.title.is_some() {
                renderer.fill_paragraph(state.title.raw(), placement.title + translation, color, clip);
            }
            if self.data.note.body.is_some() {
                renderer.fill_paragraph(state.body.raw(), placement.body + translation, text_color, clip);
            }
        });
    }
}

fn note_padding(data: &crate::mark::Annotation) -> f32 {
    if data.note.background.is_some() {
        PLATE_PADDING
    } else {
        BARE_PADDING
    }
}

/// Pixel position of datum `index` in `series_index` of `target`, read from
/// the geometry that series laid out. Bars anchor at their value end.
fn entry_anchor<Message, Renderer>(
    target: &Series<'_, Message, Renderer>,
    tree: &Tree,
    series_index: usize,
    index: usize,
    domain: &Domain,
    content: Rectangle,
) -> Option<Point>
where
    Renderer: text::Renderer + geometry::Renderer,
{
    match target {
        Series::Line(_) if series_index == 0 => tree
            .state
            .downcast_ref::<super::line::State<Renderer::Paragraph>>()
            .pixel_points
            .get(index)
            .copied(),
        Series::Xy(_) if series_index == 0 => tree
            .state
            .downcast_ref::<super::xy::State>()
            .pixel_points
            .get(index)
            .copied(),
        Series::Area(_) => tree
            .state
            .downcast_ref::<super::area::State<Renderer::Paragraph>>()
            .series_points
            .get(series_index)?
            .get(index)
            .copied(),
        Series::Bars(bars) => {
            let rect = *tree
                .state
                .downcast_ref::<super::bars::State<Renderer::Paragraph>>()
                .series_rects
                .get(series_index)?
                .get(index)?;
            let zero = to_pixel(domain, content, Datum::ORIGIN);
            Some(value_end(rect, zero, bars.data.direction))
        }
        Series::Tick(tick) if series_index == 0 => {
            let point = tick.data.points.get(index)?;
            let datum = match tick.data.orientation {
                crate::mark::tick::Orientation::Horizontal => *point,
                crate::mark::tick::Orientation::Vertical => Datum::new(point.y, point.x),
            };
            Some(to_pixel(domain, content, datum))
        }
        _ => None,
    }
}

/// The midpoint of the bar edge farther from the zero line: the end a
/// value grows toward, whatever the axis direction.
fn value_end(rect: Rectangle, zero: Point, direction: crate::mark::bar::Direction) -> Point {
    let center = rect.center();
    match direction {
        crate::mark::bar::Direction::Vertical => {
            let (top, bottom) = (rect.y, rect.y + rect.height);
            let y = if (top - zero.y).abs() >= (bottom - zero.y).abs() {
                top
            } else {
                bottom
            };
            Point::new(center.x, y)
        }
        crate::mark::bar::Direction::Horizontal => {
            let (left, right) = (rect.x, rect.x + rect.width);
            let x = if (right - zero.x).abs() >= (left - zero.x).abs() {
                right
            } else {
                left
            };
            Point::new(x, center.y)
        }
    }
}

/// Start coordinate of a note box of `extent` whose attachment point is
/// `attach`, growing away from the subject along an offset of `delta`.
fn side(attach: f32, delta: f32, extent: f32) -> f32 {
    if delta > 0.0 {
        attach
    } else if delta < 0.0 {
        attach - extent
    } else {
        attach - extent / 2.0
    }
}

/// Moves `rect` inside `bounds`, pinning to the top-left when it can't fit.
fn clamp(rect: Rectangle, bounds: Rectangle) -> Rectangle {
    let x = rect.x.min(bounds.x + bounds.width - rect.width).max(bounds.x);
    let y = rect.y.min(bounds.y + bounds.height - rect.height).max(bounds.y);
    Rectangle::new(Point::new(x, y), rect.size())
}

/// Routes `connector` from the edge of `subject` at `anchor` to `attach`.
fn route(connector: Connector, subject: Subject, anchor: Point, attach: Point) -> Option<Route> {
    let route = match connector {
        Connector::None => return None,
        Connector::Line => Route::Line {
            from: edge(subject, anchor, attach),
            to: attach,
        },
        Connector::Elbow | Connector::Curve => {
            let bend = Point::new(attach.x, anchor.y);
            // A note straight above or below has no horizontal leg.
            if bend.distance(anchor) < 1.0 || bend.distance(attach) < 1.0 {
                Route::Line {
                    from: edge(subject, anchor, attach),
                    to: attach,
                }
            } else if connector == Connector::Elbow {
                Route::Elbow {
                    from: edge(subject, anchor, bend),
                    corner: bend,
                    to: attach,
                }
            } else {
                Route::Curve {
                    from: edge(subject, anchor, bend),
                    control: bend,
                    to: attach,
                }
            }
        }
    };
    // A note overlapping its subject needs no connector.
    (route.from().distance(route.to()) >= 1.0 && route.from().distance(route.heading()) > 0.0).then_some(route)
}

/// Where a ray from `anchor` toward `toward` leaves `subject`.
fn edge(subject: Subject, anchor: Point, toward: Point) -> Point {
    let d = toward - anchor;
    let length = (d.x * d.x + d.y * d.y).sqrt();
    if length == 0.0 {
        return anchor;
    }
    let u = Vector::new(d.x / length, d.y / length);
    let reach = match subject {
        Subject::Point | Subject::Guide(_) | Subject::Crosshair | Subject::Threshold { .. } => 0.0,
        Subject::Circle { radius } => radius,
        Subject::Rect { width, height } => {
            let x = if u.x == 0.0 {
                f32::INFINITY
            } else {
                width / 2.0 / u.x.abs()
            };
            let y = if u.y == 0.0 {
                f32::INFINITY
            } else {
                height / 2.0 / u.y.abs()
            };
            x.min(y)
        }
    };
    let reach = reach.min(length);
    anchor + Vector::new(u.x * reach, u.y * reach)
}

/// Shapes `content` into `paragraph`, or clears it.
pub(super) fn shape<P: text::Paragraph, R: text::Renderer<Paragraph = P>>(
    paragraph: &mut paragraph::Plain<P>,
    content: Option<&str>,
    size: f32,
    font: crate::core::Font,
    wrap: Option<f32>,
    align: TextAlign,
    renderer: &R,
) {
    let content = content.unwrap_or_default();
    let text = |bounds: Size, align_x: text::Alignment| text::Text {
        content,
        bounds,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font,
        align_x,
        align_y: crate::core::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: if wrap.is_some() {
            text::Wrapping::Word
        } else {
            text::Wrapping::None
        },
        ellipsis: text::Ellipsis::default(),
        hint_factor: renderer.hint_factor(),
        font_features: Vec::new(),
        font_variations: Vec::new(),
        letter_spacing: Default::default(),
        weight: None,
    };
    let bounds = Size::new(wrap.unwrap_or(f32::INFINITY), f32::INFINITY);
    let _ = paragraph.update(text(bounds, text::Alignment::Left));
    // Wrapped lines align within the paragraph's own width; a second pass
    // at that width applies the alignment line by line.
    if wrap.is_some() && align != TextAlign::Left {
        let width = paragraph.min_bounds().width;
        let align_x = match align {
            TextAlign::Left => text::Alignment::Left,
            TextAlign::Center => text::Alignment::Center,
            TextAlign::Right => text::Alignment::Right,
        };
        let _ = paragraph.update(text(Size::new(width, f32::INFINITY), align_x));
    }
}

/// The drawn extent of a shaped paragraph, zero when it holds no text.
fn extent<P: text::Paragraph>(paragraph: &paragraph::Plain<P>, present: bool) -> Size {
    if present { paragraph.min_bounds() } else { Size::ZERO }
}

/// Project the moving anchor onto a stationary edge of the data rectangle.
fn guide_end(anchor: Point, content: Rectangle, side: Orientation) -> Point {
    match side {
        Orientation::Bottom => Point::new(anchor.x, content.y + content.height),
        Orientation::Top => Point::new(anchor.x, content.y),
        Orientation::Left => Point::new(content.x, anchor.y),
        Orientation::Right => Point::new(content.x + content.width, anchor.y),
    }
}

/// Measure every dash from the anchor. Starting a fresh dashed stroke on
/// each side of a marker would shift the remainder of the pattern.
fn cut_guide(anchor: Point, end: Point, markers: &[line::Footprint]) -> Option<Path> {
    if anchor == end {
        return None;
    }
    let runs = rule::runs(anchor, end, GUIDE_WIDTH, &[], markers)?;
    let direction = (end - anchor) * anchor.distance(end).recip();
    let [ink, space] = line::DASHED;
    let period = ink + space;
    Some(Path::new(|builder| {
        for (a, b) in runs {
            let (a, b) = (anchor.distance(a), anchor.distance(b));
            let (near, far) = (a.min(b), a.max(b));
            for i in (near / period).floor() as usize..(far / period).ceil() as usize {
                let dash = i as f32 * period;
                let start = dash.max(near);
                let stop = (dash + ink).min(far);
                if start < stop {
                    builder.move_to(anchor + direction * start);
                    builder.line_to(anchor + direction * stop);
                }
            }
        }
    }))
}

fn draw_subject<Renderer: geometry::Renderer>(
    frame: &mut Frame<Renderer>,
    placement: &Placement,
    offset: Vector,
    color: crate::core::Color,
    guide: Option<&Path>,
) {
    let anchor = placement.anchor + offset;
    let content = placement.content;
    let outline = Stroke::default().with_width(1.5).with_color(color);
    match placement.subject {
        Subject::Point => {}
        Subject::Circle { radius } => {
            let circle = Path::circle(anchor, radius);
            frame.fill(&circle, color.scale_alpha(0.15));
            frame.stroke(&circle, outline);
        }
        Subject::Rect { width, height } => {
            let rect = Path::rectangle(
                Point::new(anchor.x - width / 2.0, anchor.y - height / 2.0),
                Size::new(width, height),
            );
            frame.fill(&rect, color.scale_alpha(0.15));
            frame.stroke(&rect, outline);
        }
        Subject::Guide(side) => {
            let end = guide_end(anchor, content, side);
            let ink = color.scale_alpha(0.5);
            if let Some(guide) = guide
                && offset == Vector::ZERO
            {
                frame.stroke(guide, Stroke::default().with_width(GUIDE_WIDTH).with_color(ink));
            } else if anchor != end {
                frame.stroke(
                    &Path::line(anchor, end),
                    line::stroke(ink, GUIDE_WIDTH, &crate::LineStyle::Dashed),
                );
            }
        }
        Subject::Crosshair => {
            let hairlines = Path::new(|b| {
                b.move_to(Point::new(content.x, anchor.y));
                b.line_to(Point::new(content.x + content.width, anchor.y));
                b.move_to(Point::new(anchor.x, content.y));
                b.line_to(Point::new(anchor.x, content.y + content.height));
            });
            frame.stroke(
                &hairlines,
                Stroke::default().with_width(1.0).with_color(color.scale_alpha(0.6)),
            );
            frame.fill(&Path::circle(anchor, DOT_RADIUS), color);
        }
        Subject::Threshold { span } => {
            let segment = Path::line(
                Point::new(anchor.x - span / 2.0, anchor.y),
                Point::new(anchor.x + span / 2.0, anchor.y),
            );
            frame.stroke(&segment, Stroke::default().with_width(2.0).with_color(color));
        }
    }
}

fn draw_route<Renderer: geometry::Renderer>(
    frame: &mut Frame<Renderer>,
    route: Route,
    end: End,
    color: crate::core::Color,
) {
    let from = route.from();
    let heading = route.heading() - from;
    let length = (heading.x * heading.x + heading.y * heading.y).sqrt();
    let u = Vector::new(heading.x / length, heading.y / length);

    // The line starts behind an arrowhead so its cap doesn't poke through
    // the tip.
    let start = if end == End::Arrow {
        from + Vector::new(u.x * ARROW_LENGTH.min(length), u.y * ARROW_LENGTH.min(length))
    } else {
        from
    };
    let path = Path::new(|b| {
        b.move_to(start);
        match route {
            Route::Line { to, .. } => b.line_to(to),
            Route::Elbow { corner, to, .. } => {
                b.line_to(corner);
                b.line_to(to);
            }
            Route::Curve { control, to, .. } => b.quadratic_curve_to(control, to),
        }
    });
    frame.stroke(&path, Stroke::default().with_width(1.0).with_color(color));

    match end {
        End::None => {}
        End::Dot => frame.fill(&Path::circle(from, DOT_RADIUS), color),
        End::Arrow => {
            let base = from + Vector::new(u.x * ARROW_LENGTH, u.y * ARROW_LENGTH);
            let normal = Vector::new(-u.y * ARROW_HALF_WIDTH, u.x * ARROW_HALF_WIDTH);
            let head = Path::new(|b| {
                b.move_to(from);
                b.line_to(base + normal);
                b.line_to(base - normal);
                b.close();
            });
            frame.fill(&head, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mark::annotation::{self, Connector, Subject};

    const CONTENT: Rectangle = Rectangle {
        x: 40.0,
        y: 10.0,
        width: 300.0,
        height: 200.0,
    };
    const BOUNDS: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 360.0,
        height: 240.0,
    };
    const TEXT: Text = Text {
        title: Size::new(0.0, 0.0),
        body: Size::new(60.0, 14.0),
    };

    fn place(a: &crate::mark::Annotation, anchor: Point) -> Option<Placement> {
        Placement::new(a, anchor, TEXT, CONTENT, BOUNDS)
    }

    #[test]
    fn line_connector_starts_on_the_circle_edge() {
        let a = annotation::annotation(0, 0)
            .subject(Subject::circle(10.0))
            .offset(40.0, -30.0);
        let anchor = Point::new(150.0, 120.0);
        let p = place(&a, anchor).expect("visible");
        let route = p.route.expect("connector");
        assert!((route.from().distance(anchor) - 10.0).abs() < 1e-4);
        // Toward the attachment point at (+40, -30): the 3-4-5 direction.
        assert!((route.from().x - 158.0).abs() < 1e-4 && (route.from().y - 114.0).abs() < 1e-4);
        assert_eq!(route.to(), Point::new(190.0, 90.0));
    }

    #[test]
    fn line_connector_starts_on_the_rect_edge() {
        let a = annotation::annotation(0, 0)
            .subject(Subject::rect(40.0, 20.0))
            .offset(-60.0, -60.0);
        let anchor = Point::new(200.0, 150.0);
        let route = place(&a, anchor).and_then(|p| p.route).expect("connector");
        // A 45° ray leaves a 40×20 box through its top edge, 10 px up.
        assert!((route.from().y - 140.0).abs() < 1e-4);
        assert!((route.from().x - 190.0).abs() < 1e-4);
    }

    #[test]
    fn elbow_leaves_the_subject_horizontally_then_turns_into_the_note() {
        let a = annotation::annotation(0, 0)
            .subject(Subject::circle(8.0))
            .connector(Connector::Elbow)
            .offset(50.0, -40.0);
        let anchor = Point::new(100.0, 150.0);
        let Some(Route::Elbow { from, corner, to }) = place(&a, anchor).and_then(|p| p.route) else {
            panic!("expected an elbow");
        };
        assert_eq!(from, Point::new(108.0, 150.0));
        assert_eq!(corner, Point::new(150.0, 150.0));
        assert_eq!(to, Point::new(150.0, 110.0));
    }

    #[test]
    fn curve_heads_along_its_control_point() {
        let a = annotation::annotation(0, 0)
            .subject(Subject::circle(5.0))
            .connector(Connector::Curve)
            .offset(-50.0, 40.0);
        let anchor = Point::new(200.0, 60.0);
        let Some(Route::Curve { from, control, to }) = place(&a, anchor).and_then(|p| p.route) else {
            panic!("expected a curve");
        };
        assert_eq!(from, Point::new(195.0, 60.0));
        assert_eq!(control, Point::new(150.0, 60.0));
        assert_eq!(to, Point::new(150.0, 100.0));
    }

    #[test]
    fn note_grows_away_from_the_subject() {
        let a = annotation::annotation(0, 0).offset(30.0, -30.0);
        let p = place(&a, Point::new(150.0, 120.0)).expect("visible");
        // Up-right offset: the attachment is the note's bottom-left corner.
        assert_eq!(p.note.x, 180.0);
        assert_eq!(p.note.y + p.note.height, 90.0);
    }

    #[test]
    fn anchor_outside_the_data_rect_is_clipped() {
        let a = annotation::annotation(0, 0).subject(Subject::circle(6.0));
        assert!(place(&a, Point::new(CONTENT.x - 5.0, 100.0)).is_none());
        assert!(place(&a, Point::new(150.0, CONTENT.y + CONTENT.height + 3.0)).is_none());
        assert!(place(&a, Point::new(f32::NAN, 100.0)).is_none());
        // The edge itself still shows.
        assert!(place(&a, Point::new(CONTENT.x, 100.0)).is_some());
    }

    #[test]
    fn note_past_the_plot_edge_is_nudged_inside_and_the_connector_follows() {
        let a = annotation::annotation(0, 0).offset(80.0, -100.0);
        let anchor = Point::new(320.0, 40.0);
        let p = place(&a, anchor).expect("visible");
        assert!(p.note.x + p.note.width <= BOUNDS.x + BOUNDS.width);
        assert!(p.note.y >= BOUNDS.y);
        let route = p.route.expect("connector");
        assert_eq!(route.to(), Point::new(p.note.x, p.note.y + p.note.height));
    }

    #[test]
    fn connector_none_draws_only_subject_and_note() {
        let a = annotation::annotation(0, 0).connector(Connector::None);
        assert!(place(&a, Point::new(150.0, 120.0)).expect("visible").route.is_none());
    }

    #[test]
    fn coordinates_land_on_log_and_reversed_axes() {
        let domain = Domain::new(
            super::super::Range { min: 1.0, max: 1000.0 },
            super::super::Range { min: 0.0, max: 100.0 },
            super::super::Mappings {
                x: crate::scale::Mapping::new(crate::scale::Transform::Log, crate::axis::Order::Forward),
                y: crate::scale::Mapping::new(crate::scale::Transform::Linear, crate::axis::Order::Reverse),
            },
        );
        let a = annotation::annotation(10.0, 25.0).subject(Subject::circle(6.0));
        let crate::mark::annotation::Target::Coordinates(datum) = a.target() else {
            panic!("coordinates");
        };
        let anchor = to_pixel(&domain, CONTENT, datum);
        // One decade of three: a third of the width. Reversed y: 25 sits a
        // quarter of the way down from the top.
        assert!((anchor.x - (CONTENT.x + CONTENT.width / 3.0)).abs() < 1e-3);
        assert!((anchor.y - (CONTENT.y + CONTENT.height * 0.25)).abs() < 1e-3);
        let p = place(&a, anchor).expect("visible");
        assert_eq!(p.anchor, anchor);
        assert!((p.route.expect("connector").from().distance(anchor) - 6.0).abs() < 1e-4);
    }

    #[test]
    fn bar_value_end_follows_the_axis_direction() {
        use crate::mark::bar::Direction;
        let rect = Rectangle::new(Point::new(10.0, 40.0), Size::new(20.0, 100.0));
        // Forward axis: zero at the bottom, the value end is the top.
        assert_eq!(
            value_end(rect, Point::new(0.0, 140.0), Direction::Vertical),
            Point::new(20.0, 40.0)
        );
        // Reversed axis: zero at the top, the value end is the bottom.
        assert_eq!(
            value_end(rect, Point::new(0.0, 40.0), Direction::Vertical),
            Point::new(20.0, 140.0)
        );
        assert_eq!(
            value_end(rect, Point::new(10.0, 0.0), Direction::Horizontal),
            Point::new(30.0, 90.0)
        );
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    const ANCHOR: Point = Point::new(100.0, 50.0);

    #[test]
    fn mounting_annotation_waits_then_fades_in_with_the_entrance() {
        assert_eq!(Motion::new(0.0, None, ANCHOR).alpha, 0.0);
        assert_eq!(Motion::new(FADE_START, None, ANCHOR).alpha, 0.0);
        let halfway = Motion::new((FADE_START + 1.0) / 2.0, None, ANCHOR);
        assert!((halfway.alpha - 0.5).abs() < 1e-5);
        assert_eq!(halfway.offset, Vector::ZERO);
        assert_eq!(Motion::new(1.0, None, ANCHOR), Motion::SETTLED);
    }

    #[test]
    fn moved_annotation_glides_from_its_previous_anchor() {
        let from = Point::new(60.0, 90.0);
        let start = Motion::new(0.0, Some(from), ANCHOR);
        assert_eq!(start.offset, Vector::new(-40.0, 40.0));
        assert_eq!(start.alpha, 1.0);
        assert_eq!(Motion::new(0.75, Some(from), ANCHOR).offset, Vector::new(-10.0, 10.0));
        assert_eq!(Motion::new(1.0, Some(from), ANCHOR), Motion::SETTLED);
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;
    use crate::chart::plot_area::{AxisSide, Mappings, PlotArea, Range};

    type Renderer = crate::widget::Renderer;
    type Paragraph = <Renderer as text::Renderer>::Paragraph;

    const CONTENT: Rectangle = Rectangle {
        x: 40.0,
        y: 10.0,
        width: 300.0,
        height: 200.0,
    };

    fn domain() -> Domain {
        Domain::new(
            Range { min: 0.0, max: 3.0 },
            Range { min: 0.0, max: 10.0 },
            Mappings::default(),
        )
    }

    /// Lays out the trees by hand: the line's pixel points as its layout
    /// would map them, then the annotations' placements.
    fn placements(marks: &[crate::Mark], secondary: &[crate::Mark]) -> Vec<Option<Placement>> {
        let plot = PlotArea::<(), Renderer>::new(marks).with_secondary(secondary);
        let mut tree = plot.state();
        let domain = domain();
        for (i, series) in plot.series.iter().enumerate() {
            if let Series::Line(line) = series {
                let state = tree.children[i]
                    .state
                    .downcast_mut::<super::super::line::State<Paragraph>>();
                state.pixel_points = line
                    .data
                    .points
                    .iter()
                    .map(|p| to_pixel(&domain, CONTENT, *p))
                    .collect();
            }
        }
        let primary = plot.axis_side.iter().filter(|s| **s == AxisSide::Primary).count();
        let bounds = Rectangle::new(Point::ORIGIN, Size::new(360.0, 240.0));
        for (i, series) in plot.series.iter().enumerate() {
            if let Series::Annotation(a) = series {
                let area = match plot.axis_side[i] {
                    AxisSide::Primary => 0..primary,
                    AxisSide::Secondary => primary..plot.series.len(),
                };
                a.place(&mut tree.children, i, &plot.series, area, &domain, CONTENT, bounds);
            }
        }
        tree.children
            .iter()
            .zip(&plot.series)
            .map(|(child, series)| match series {
                Series::Annotation(_) => child.state.downcast_ref::<State<Paragraph>>().placement,
                _ => None,
            })
            .collect()
    }

    #[test]
    fn entry_target_anchors_on_the_rendered_datum() {
        let marks = vec![
            crate::line([2.0, 8.0, 5.0, 6.0]).into(),
            crate::mark::annotation::entry(0, 0, 1).into(),
        ];
        let placed = placements(&marks, &[]);
        let anchor = placed[1].expect("placed").anchor;
        assert_eq!(anchor, to_pixel(&domain(), CONTENT, Datum::new(1.0, 8.0)));
    }

    #[test]
    fn entry_target_counts_marks_within_its_own_area() {
        let primary = vec![crate::line([1.0, 1.0, 1.0, 1.0]).into()];
        let secondary = vec![
            crate::line([2.0, 4.0, 6.0, 8.0]).with_name("Visits").into(),
            crate::mark::annotation::entry(0, 0, 2).into(),
        ];
        let placed = placements(&primary, &secondary);
        let anchor = placed[2].expect("placed").anchor;
        assert_eq!(anchor, to_pixel(&domain(), CONTENT, Datum::new(2.0, 6.0)));
        let plot = PlotArea::<(), Renderer>::new(&primary).with_secondary(&secondary);
        let Series::Annotation(callout) = &plot.series[2] else {
            panic!("secondary callout");
        };
        assert_eq!(callout.target_name(&plot, plot.axis_side[2]), Some("Visits"));
    }

    #[test]
    fn unresolvable_entry_draws_nothing() {
        let marks = vec![
            crate::line([2.0, 8.0]).into(),
            crate::mark::annotation::entry(0, 0, 9).into(),
            crate::mark::annotation::entry(0, 3, 0).into(),
            crate::mark::annotation::entry(7, 0, 0).into(),
        ];
        let placed = placements(&marks, &[]);
        assert!(placed[1..].iter().all(Option::is_none));
    }
}

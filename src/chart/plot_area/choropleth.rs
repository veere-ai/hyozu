use std::cell::RefCell;
use std::collections::HashMap;

use crate::animation;
use crate::core::layout::Limits;
use crate::core::widget::{Tree, tree};
use crate::widget::canvas::{Frame, Path, Stroke};

use crate::core::text;
use crate::widget::renderer::geometry;

use super::{Domain, geo};

mod context;

/// Per-feature display state, derived from the entries map and the
/// feature's value (or absence thereof). Drives the 3-way color decision
/// in `draw`: gradient sample / muted neutral / decorative land fill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeatureState {
    /// Has a finite value — render at the gradient sample for `t`.
    Value(f32),
    /// Has an entry but no value (the caller signalled "available, no
    /// measurement") — render at the neutral `available_fill`.
    Available,
    /// No entry at all — render at `land_fill` (decorative background).
    Missing,
}

/// State for Choropleth -- stores the entry-derived per-frame view of the
/// chart-level [`super::geo::Plane`]: feature display states, value range,
/// and the resolved-fill snapshot pipeline used by the
/// data-change animation.
///
/// Geometry (projected polygons, filtered ids, feature bboxes) lives on
/// the shared `geo::Plane` reachable from [`super::State::geo_plane`] —
/// not duplicated here.
///
/// The per-feature `feature_state` values and the data value range are
/// theme-independent and computed in `layout` so
/// `draw` doesn't re-walk `self.data.entries` or rebuild the value lookup
/// HashMap on every repaint. See the `iced layout-vs-draw discipline` note
/// for the broader principle.
pub struct State {
    /// Per-filtered-feature display state, in
    /// `geo::Plane::filtered_ids` order.
    pub feature_state: Vec<FeatureState>,
    /// One compound path per feature for decorative maps. Build at layout
    /// so hovering a point never retraces the coast.
    silhouettes: Vec<Path>,
    context: context::Context,
    /// The color domain from [`color_domain`]. Cached so `draw` doesn't
    /// need to re-walk entries.
    pub value_range: (f64, f64),
    /// Per-filtered-feature resolved fill colors, written by
    /// [`Choropleth::draw`] at the start of each repaint and read by
    /// [`crate::chart::Chart::diff`] to seed `previous_fill_colors`
    /// during a data-change replant. Aligned 1:1 with
    /// `geo::Plane::filtered_ids`. Lives in a [`RefCell`] because fill
    /// resolution is theme-dependent and only `draw` carries the
    /// theme — `layout` cannot bake fills without staling on a theme
    /// change.
    pub fill_colors: RefCell<Vec<crate::core::Color>>,
    /// Per-feature fill colors from the most recent layout before the
    /// current one, captured by [`crate::chart::Chart::diff`] when data
    /// changes so the next sweep can interpolate from previous fills to
    /// current fills. Empty on a fresh mount, in which case the
    /// animation collapses to an alpha fade-in at the final color.
    pub previous_fill_colors: Vec<crate::core::Color>,
    /// Per-frame entrance/transition lifecycle (progress, pending-start
    /// flag, latest captured `Instant`) advanced by the chart widget.
    pub tick: animation::Tick,
}

#[cfg(feature = "raster")]
impl State {
    pub(crate) fn density_at(&self, local: crate::core::Point) -> Option<(f32, usize)> {
        self.context.density.as_ref()?.sample(local)
    }
}

/// A Choropleth series that renders geographic features filled with
/// data-driven colors using a sequential color scale.
pub struct Choropleth<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub(crate) data: &'a crate::mark::choropleth::Choropleth,
    /// Whether the mount/data-change sweep runs. Mirrors
    /// [`crate::Data::animate`] (the chart-level toggle); `false` makes
    /// `draw` snap to the laid-out fill colors.
    pub(crate) animate: bool,
    _marker: std::marker::PhantomData<(Message, Renderer)>,
}

/// Format a legend value with human-friendly abbreviations. Used as
/// the built-in fallback when the choropleth's legend / ColorScale /
/// Data chain doesn't supply a closure. Also reused by the choropleth
/// hover overlay so hover values pick up the same K/M/B units the
/// legend shows.
pub(crate) fn format_legend_value(v: f64) -> String {
    // Exact zero gets a clean "0" rather than the scientific form
    // produced by the `< 0.01` branch below — `{:.1e}` on 0.0 prints
    // "0.0e0", which is technically right and visually unacceptable.
    if v == 0.0 {
        return "0".to_string();
    }
    let abs = v.abs();
    let raw = if abs >= 1_000_000_000.0 {
        format!("{:.1}B", v / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{:.1}K", v / 1_000.0)
    } else if abs >= 100.0 {
        format!("{:.0}", v)
    } else if abs >= 1.0 {
        format!("{:.1}", v)
    } else if abs >= 0.01 {
        format!("{:.2}", v)
    } else {
        format!("{:.1e}", v)
    };
    // Strip trailing ".0" from results like "25.0K" → "25K"
    if let Some(rest) = raw.strip_suffix(".0K") {
        format!("{rest}K")
    } else if let Some(rest) = raw.strip_suffix(".0M") {
        format!("{rest}M")
    } else if let Some(rest) = raw.strip_suffix(".0B") {
        format!("{rest}B")
    } else if let Some(rest) = raw.strip_suffix(".0") {
        rest.to_string()
    } else {
        raw
    }
}

/// Map a raw value to [0, 1] via the color scale's transform, clamping
/// the result to the unit interval so non-finite or below-domain inputs
/// can never reach the gradient sampler.
fn normalize(value: f64, v_min: f64, v_max: f64, transform: crate::scale::Transform) -> f32 {
    transform.map_to_unit(value, v_min, v_max).clamp(0.0, 1.0) as f32
}

/// Compute the data-derived `(min, max)` value range for a Choropleth.
/// Filters entries with no value (the "available, no measurement"
/// signal) and skips non-finite values so the gradient sampler never
/// sees NaN or Inf. When all entries are filtered out, returns
/// `(0.0, 1.0)` so the legend has a printable degenerate range.
fn compute_value_range(entries: &[crate::mark::choropleth::ChoroplethEntry]) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for entry in entries {
        if let Some(v) = entry.value()
            && v.is_finite()
        {
            if v < lo {
                lo = v;
            }
            if v > hi {
                hi = v;
            }
        }
    }
    if lo.is_infinite() {
        lo = 0.0;
    }
    if hi.is_infinite() || hi <= lo {
        hi = lo + 1.0;
    }
    (lo, hi)
}

/// Resolve a [`Palette`](crate::palette::Palette) into a continuous list
/// of raw RGB stops suitable for [`crate::palette::sample_gradient`].
///
/// For [`Palette::Gradient`], stops resolve through their seed slots one
/// by one — preserving the original stop count so a 3-stop "success →
/// warning → danger" gradient samples to its midpoint at `t = 0.5`. For
/// [`Palette::Sequential`], [`Palette::Tonal`], and
/// [`Palette::Categorical`], the palette is
/// discretized through [`crate::palette::Resolved::resolve`] with a
/// fixed sample count and the wrapper colors are then resolved against
/// the same seed.
///
/// Shared with [`super::heatmap`] (Heatmap's layout step needs the same
/// Palette → Vec<core::Color> bridge to feed `sample_gradient`).
pub(crate) fn palette_to_continuous_stops(
    palette: &crate::palette::Palette,
    seed: &crate::palette::Seed,
) -> Vec<crate::core::Color> {
    /// Sample count used to discretize non-gradient palettes. Eight is
    /// enough for a smooth visual sweep without the perceptual banding
    /// of three or four stops.
    const DISCRETE_SAMPLES: usize = 8;
    match palette {
        crate::palette::Palette::Gradient(stops) => stops.iter().map(|c| c.resolve_seed(seed)).collect(),
        crate::palette::Palette::Diverging { low, mid, high } => {
            [*low, *mid, *high].into_iter().map(|c| c.resolve_seed(seed)).collect()
        }
        crate::palette::Palette::Sequential(_)
        | crate::palette::Palette::Tonal(_)
        | crate::palette::Palette::Categorical => {
            let resolved = crate::palette::Resolved::resolve(palette, seed, DISCRETE_SAMPLES);
            resolved.colors().iter().map(|c| c.resolve_seed(seed)).collect()
        }
    }
}

/// Default palette for a Choropleth when the user hasn't set one.
/// Continuous choropleths default to a single-hue sequential scale from
/// the active theme's primary color; semantic green/yellow/red gradients
/// are too opinionated for unknown measures.
fn default_choropleth_palette() -> crate::palette::Palette {
    crate::palette::Palette::SEQUENTIAL
}

/// The `(lo, hi)` domain a choropleth's fills map onto its palette: the
/// explicit color domain, else the entry range niced outward. The renderer
/// and the scale legend both read it, so the bar's ends are the colors of
/// the extreme features.
pub(crate) fn color_domain(data: &crate::mark::choropleth::Choropleth) -> (f64, f64) {
    // Color legends target ~5 ticks; the niceing step in
    // `resolved_numeric_domain` snaps the data-derived range to clean
    // round endpoints (matches D3's `.nice()` default). Explicit
    // `.domain(lo, hi)` on the color scale bypasses nicing — the user's
    // number always wins.
    const COLOR_LEGEND_TICK_TARGET: usize = 5;
    data.color
        .resolved_numeric_domain(|| compute_value_range(&data.entries), COLOR_LEGEND_TICK_TARGET)
}

/// The palette a choropleth samples: the explicit one, else the default.
pub(crate) fn resolved_palette(scale: &crate::scale::ColorScale<f64>) -> crate::palette::Palette {
    scale.resolved_palette(default_choropleth_palette)
}

fn color_stops_for_scale(
    scale: &crate::scale::ColorScale<f64>,
    seed: &crate::palette::Seed,
) -> Vec<crate::core::Color> {
    let mut stops = palette_to_continuous_stops(&resolved_palette(scale), seed);
    if scale.reverse {
        stops.reverse();
    }
    stops
}

/// Linear-RGB blend of `a` toward `b` by `t` in `[0.0, 1.0]`. `t = 0`
/// returns `a`, `t = 1` returns `b`. Used to fade non-selected
/// value-bearing features toward the muted `land_fill` so the selection
/// reads as the focus without actually hiding the data.
fn blend_colors(a: crate::core::Color, b: crate::core::Color, t: f32) -> crate::core::Color {
    let t = t.clamp(0.0, 1.0);
    crate::core::Color {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: a.a * (1.0 - t) + b.a * t,
    }
}

/// Per-channel linear interpolation between `prev` and `cur`. At
/// `progress == 0.0` returns `prev`; at `1.0` returns `cur` exactly.
fn lerp_color(prev: crate::core::Color, cur: crate::core::Color, progress: f32) -> crate::core::Color {
    crate::core::Color {
        r: prev.r + (cur.r - prev.r) * progress,
        g: prev.g + (cur.g - prev.g) * progress,
        b: prev.b + (cur.b - prev.b) * progress,
        a: prev.a + (cur.a - prev.a) * progress,
    }
}

/// Pure helper that maps each filtered feature to its display state
/// given the entries map and the value range. Pulled out so it can be
/// unit-tested without spinning up the full layout pipeline.
pub(super) fn compute_feature_states(
    entries: &[crate::mark::choropleth::ChoroplethEntry],
    filtered_ids: &[crate::feature::Id],
    lo: f64,
    hi: f64,
    transform: crate::scale::Transform,
    quantiles: Option<&crate::mark::choropleth::Quantiles>,
) -> Vec<FeatureState> {
    // Entry lookup: id → value (or None to mean "available, no value").
    // NaN/Inf-valued entries get downgraded to Available so the gradient
    // path never sees a non-finite t.
    let entry_map: HashMap<&str, Option<f64>> = entries
        .iter()
        .map(|e| {
            let v = e.value.filter(|v| v.is_finite());
            (e.id.as_str(), v)
        })
        .collect();

    filtered_ids
        .iter()
        .map(|id| match entry_map.get(id.as_str()) {
            Some(Some(v)) => FeatureState::Value(match quantiles {
                Some(ranks) => ranks.position(*v),
                None => normalize(*v, lo, hi, transform),
            }),
            Some(None) => FeatureState::Available,
            None => FeatureState::Missing,
        })
        .collect()
}

impl<'a, Message, Renderer> Choropleth<'a, Message, Renderer>
where
    Message: 'a,
    Renderer: text::Renderer + geometry::Renderer,
{
    pub fn new(data: &'a crate::mark::choropleth::Choropleth) -> Self {
        Self {
            data,
            animate: true,
            _marker: std::marker::PhantomData,
        }
    }

    /// Sets whether the mount/data-change sweep should run. Wired by
    /// [`super::PlotArea::with_animate`] from [`crate::Data::animate`].
    pub(crate) fn set_animate(&mut self, animate: bool) {
        self.animate = animate;
    }

    pub(super) fn state(&self) -> Tree {
        Tree {
            tag: tree::Tag::of::<State>(),
            state: tree::State::new(State {
                feature_state: Vec::new(),
                silhouettes: Vec::new(),
                context: context::Context::default(),
                value_range: (0.0, 1.0),
                fill_colors: RefCell::new(Vec::new()),
                previous_fill_colors: Vec::new(),
                tick: animation::Tick::new(),
            }),
            children: Vec::new(),
            ..Tree::empty()
        }
    }

    pub(super) fn diff(&self, _tree: &mut Tree) {}

    pub fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        _limits: &Limits,
        _domain: &Domain,
        _rect: crate::core::Rectangle,
        geo_plane: Option<&geo::Plane>,
    ) {
        let state = tree.state.downcast_mut::<State>();

        // Entry-derived state recomputed every layout. value_range and
        // feature_state depend on `self.data.entries` and the color
        // scale's transform, neither of which is covered by the geo
        // plane's projection dirty check. The work is O(n) on entries
        // (typically dozens, not millions), so unconditional recompute is
        // fine. Moves the per-frame walk out of `draw`.
        let entries = &self.data.entries;
        let (lo, hi) = color_domain(self.data);
        state.value_range = (lo, hi);

        // 3-way state per filtered feature:
        //   Value(t) — entry with a finite value, gradient-encoded.
        //   Available — entry with `value = None` (caller signalled the
        //     feature is in the active context but carries no measurement;
        //     renders muted).
        //   Missing — no entry; renders as decorative land fill.
        // NaN/Inf-valued entries are downgraded to Available so non-finite
        // values can never reach `sample_gradient → from_oklch`.
        let filtered_ids: &[crate::feature::Id] = match geo_plane {
            Some(plane) => &plane.filtered_ids,
            None => &[],
        };
        if let Some(plane) = geo_plane {
            state.context.layout(renderer, self.data, plane);
        } else {
            state.context = context::Context::default();
        }
        state.silhouettes.clear();
        if self.data.backdrop
            && (!state.context.has_relief() || self.data.borders == Some(true))
            && let Some(plane) = geo_plane
        {
            state
                .silhouettes
                .extend(plane.projected_polygons.iter().map(|rings| contour(rings)));
        }
        state.feature_state = compute_feature_states(
            entries,
            filtered_ids,
            lo,
            hi,
            self.data.color.transform,
            self.data.quantiles.as_ref(),
        );
    }

    pub(super) fn place(&self, state: &mut State, field: &mut super::obstacles::Field) {
        state.context.place(field);
    }

    fn land_ink(&self, theme: &(impl crate::design::Design + ?Sized)) -> crate::core::Color {
        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();
        let default_land_fill = crate::core::Color {
            r: background.r * 0.92 + 0.08 * 0.7,
            g: background.g * 0.92 + 0.08 * 0.72,
            b: background.b * 0.92 + 0.08 * 0.74,
            a: 1.0,
        };
        let resolve = |ink: crate::Color| ink.resolve(background, text_pair, &seed, None);
        self.data.land_color.map(resolve).unwrap_or(default_land_fill)
    }

    #[cfg(feature = "raster")]
    pub(super) fn draw_relief(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &(impl crate::design::Design + ?Sized),
        bounds: crate::core::Rectangle,
    ) -> bool {
        let state = tree.state.downcast_ref::<State>();
        let Some(raster) = &state.context.raster else {
            return false;
        };
        let ocean = self.data.ocean_color.unwrap_or_else(|| theme.ocean_fill());
        let surface = blend_colors(theme.background_color(), ocean, ocean.a);
        let land = self.land_ink(theme);
        let land = blend_colors(surface, land, land.a);
        let resolve = |ink: crate::Color, base| {
            let color = ink.resolve(theme.background_color(), theme.text_pair(), &theme.seed(), None);
            blend_colors(base, color, color.a)
        };
        let image = raster.image(crate::geo::relief::Inks {
            land,
            surface,
            deep: self.data.deep.map(|ink| resolve(ink, surface)),
            high: self.data.high.map(|ink| resolve(ink, land)),
        });
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(crate::core::Point::ORIGIN, bounds.size(), ocean);
        frame.draw_image(crate::core::Rectangle::with_size(bounds.size()), &image);
        renderer.with_translation(bounds.position() - crate::core::Point::ORIGIN, |renderer| {
            renderer.draw_geometry(frame.into_geometry());
        });
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw<Theme>(
        &self,
        tree: &crate::core::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &crate::core::renderer::Style,
        layout: crate::core::Layout,
        _cursor: crate::core::mouse::Cursor,
        _viewport: &crate::core::Rectangle,
        _color_offset: usize,
        _palette: &crate::palette::Resolved,
        geo_plane: Option<&geo::Plane>,
    ) where
        Theme: crate::design::Design + ?Sized,
    {
        let state = tree.state.downcast_ref::<State>();

        let Some(plane) = geo_plane else {
            return;
        };
        if plane.projected_polygons.is_empty() && state.context.empty() {
            return;
        }

        let background = theme.background_color();
        let text_pair = theme.text_pair();
        let seed = theme.seed();
        let layout_bounds = layout.bounds();

        // ── Resolve color scale ───────────────────────────────────
        // Theme-dependent (uses the palette seed when no explicit
        // palette is set), so it stays in draw. The user's explicit
        // palette and direction win; otherwise the mark defaults to the
        // theme's primary sequential scale.
        let color_stops = color_stops_for_scale(&self.data.color, &seed);

        // ── Derived colors ───────────────────────────────────────
        let resolve = |ink: crate::Color| ink.resolve(background, text_pair, &seed, None);
        let land_fill = self.land_ink(theme);
        // "In scope, clickable, but no value to encode" tint — same neutral
        // hue family as `land_fill`, nudged one OKLch lightness pass toward
        // the foreground so the eye reads it as a distinct interactive
        // affordance rather than as decorative background. Stays clear of
        // the gradient's red/yellow/green channel which carries value
        // semantics.
        let available_fill = self
            .data
            .available_color
            .map(resolve)
            .unwrap_or_else(|| crate::palette::shift_lightness(land_fill, background, 2));
        // "In-scope feature with no entry" — distinct slot from
        // `land_fill` (which paints purely out-of-scope decoration).
        // User override on the mark wins; otherwise fall back to the
        // theme's `missing_fill`.
        let missing_fill = self.data.missing_color.unwrap_or_else(|| theme.missing_fill());
        let border_color = theme.divider_color().resolve(background, text_pair, &seed, None);

        // ── Draw ocean background ────────────────────────────────
        let mut frame = Frame::new(renderer, layout_bounds.size());

        // Ocean color comes from the theme so a host wrapper can match
        // the choropleth's painted background via `theme.ocean_fill()`
        // without hardcoding an RGB constant that drifts when the theme
        // changes. A per-mark override on the data wins when set.
        let ocean_color = self.data.ocean_color.unwrap_or_else(|| theme.ocean_fill());

        let ocean = Path::new(|builder| {
            builder.rectangle(
                crate::core::Point::ORIGIN,
                crate::core::Size::new(layout_bounds.width, layout_bounds.height),
            );
        });
        if !state.context.has_relief() {
            frame.fill(&ocean, ocean_color);
        }

        // ── Resolve target fill per feature ──────────────────────
        // Target color resolution is theme-dependent (gradient seed,
        // land_fill blend) so it lives here rather than in layout.
        // The cache is written to `state.fill_colors` so a subsequent
        // data-change replant in `chart::diff` can snapshot it onto
        // the post-rebuild tree's `previous_fill_colors`.
        let target_fills: Vec<crate::core::Color> = plane
            .projected_polygons
            .iter()
            .enumerate()
            .map(|(feat_idx, _)| match state.feature_state.get(feat_idx).copied() {
                Some(FeatureState::Value(t)) => {
                    let gradient = crate::palette::sample_gradient(&color_stops, t);
                    let id = plane.filtered_ids.get(feat_idx);
                    let is_selected = self
                        .data
                        .selected
                        .as_ref()
                        .zip(id)
                        .map(|(set, id)| set.contains(id))
                        .unwrap_or(true);
                    if is_selected {
                        gradient
                    } else {
                        blend_colors(gradient, land_fill, 0.5)
                    }
                }
                Some(FeatureState::Available) => available_fill,
                Some(FeatureState::Missing) => missing_fill,
                None => land_fill,
            })
            .collect();

        // ── Animation gating ─────────────────────────────────────
        // With a previous-layout snapshot (data change), each region's
        // fill lerps per-channel from prev to cur. Without one (fresh
        // mount), the alpha component multiplies by progress so regions
        // fade in from fully transparent to their final color. With
        // `animate = false` progress pins to `1.0` and the rendered
        // color equals `target_fills[i]` exactly. Geometry (projected
        // polygons) does not animate — projection is too expensive to
        // recompute per-frame.
        let progress = if !self.animate { 1.0 } else { state.tick.progress() };
        let has_prev = !state.previous_fill_colors.is_empty();

        // ── Draw features ────────────────────────────────────────
        let borders = self.data.borders.unwrap_or(!self.data.backdrop) && plane.tiles.is_none();
        for (feat_idx, feature_rings) in plane.projected_polygons.iter().enumerate() {
            let relief = state.context.has_relief()
                && (self.data.backdrop || !matches!(state.feature_state.get(feat_idx), Some(FeatureState::Value(_))));
            if relief && !borders {
                continue;
            }
            let target = target_fills[feat_idx];
            let fill = if has_prev {
                let prev = state.previous_fill_colors.get(feat_idx).copied().unwrap_or(target);
                lerp_color(prev, target, progress)
            } else {
                crate::core::Color {
                    a: target.a * progress,
                    ..target
                }
            };

            if let Some(path) = state.silhouettes.get(feat_idx) {
                let mut paint = crate::widget::canvas::Fill::from(fill);
                paint.rule = crate::widget::canvas::fill::Rule::EvenOdd;
                if !relief {
                    frame.fill(path, paint);
                }
                if borders {
                    frame.stroke(path, Stroke::default().with_color(border_color).with_width(0.65));
                }
                continue;
            }
            for ring in feature_rings {
                if ring.len() < 3 {
                    continue;
                }
                let path = contour(std::slice::from_ref(ring));
                if !relief {
                    frame.fill(&path, fill);
                }
                if borders {
                    frame.stroke(&path, Stroke::default().with_color(border_color).with_width(0.5));
                }
            }
            if plane.tiles.is_some() && progress >= 1.0 {
                let code = plane.filtered_ids[feat_idx].as_str();
                let (x, y, right, bottom) = plane.feature_bboxes[feat_idx];
                let size = (right - x) * 0.84 / code.chars().count().max(1) as f32;
                if size >= 7. {
                    frame.fill_text(crate::widget::canvas::Text {
                        content: code.to_owned(),
                        position: crate::core::Point::new((x + right) / 2., (y + bottom) / 2.),
                        color: text_pair.resolve(fill, Some(background)),
                        font: theme.data_label_text().resolved_font(theme.font()),
                        size: crate::core::Pixels(size.min(theme.data_label_text().size.map_or(12., |s| s.0))),
                        align_x: crate::core::text::Alignment::Center,
                        align_y: crate::core::alignment::Vertical::Center,
                        ..Default::default()
                    });
                }
            }
        }

        #[cfg(feature = "raster")]
        if let Some(grid) = &state.context.density {
            let image = grid.image(&color_stops);
            frame.draw_image(crate::core::Rectangle::with_size(layout_bounds.size()), &image);
        }

        state
            .context
            .draw(&mut frame, text_pair.resolve(background, None), renderer.font());

        // Snapshot the resolved targets for the next replant to seed
        // `previous_fill_colors` from. Always written, regardless of
        // `self.animate`, so toggling animation on later still has a
        // valid baseline.
        *state.fill_colors.borrow_mut() = target_fills;

        // ── Composite ────────────────────────────────────────────
        let translation = crate::core::Vector::new(layout_bounds.x, layout_bounds.y);
        renderer.with_translation(translation, |renderer| {
            renderer.draw_geometry(frame.into_geometry());
        });
    }
}

fn contour(rings: &[Vec<(f32, f32)>]) -> Path {
    Path::new(|builder| {
        for ring in rings.iter().filter(|ring| ring.len() >= 3) {
            let (x, y) = ring[0];
            builder.move_to(crate::core::Point::new(x, y));
            for &(x, y) in &ring[1..] {
                builder.line_to(crate::core::Point::new(x, y));
            }
            builder.close();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Color, color};
    use crate::feature::Id;
    use crate::mark::choropleth::{choropleth_entry, choropleth_entry_available};
    use crate::palette::{Seed, sample_gradient, sequential, to_oklch};
    use crate::scale::Transform;

    fn id(s: &str) -> Id {
        Id::new(s.to_owned())
    }

    #[test]
    fn basemap_inks_stay_deferred_until_draw() {
        let pair = crate::Color::themed(color!(0xe4e8ee), color!(0x303642));
        let map = crate::mark::choropleth::choropleth([choropleth_entry_available("TX")])
            .land_ink(pair)
            .available_ink(pair);
        assert_eq!(map.land_color, Some(pair));
        assert_eq!(map.available_color, Some(pair));

        let map = map.land_color(Color::WHITE).available_color(Color::BLACK);
        assert_eq!(map.land_color, Some(crate::Color::WHITE));
        assert_eq!(map.available_color, Some(crate::Color::BLACK));
    }

    #[test]
    fn feature_state_distinguishes_value_available_and_missing() {
        // Mirrors the drill_down map case: CA has a fill value, TX has
        // no fill value but is in the active context (e.g., size-metric
        // sibling layer carries data), NM has no entry at all.
        let entries = vec![choropleth_entry("CA", 4_500_000.0), choropleth_entry_available("TX")];
        let filtered_ids = vec![id("CA"), id("TX"), id("NM")];

        let states = compute_feature_states(&entries, &filtered_ids, 0.0, 4_500_000.0, Transform::Linear, None);

        assert_eq!(states.len(), 3);
        assert!(matches!(states[0], FeatureState::Value(_)), "CA should be Value");
        assert_eq!(states[1], FeatureState::Available, "TX should be Available");
        assert_eq!(states[2], FeatureState::Missing, "NM should be Missing");
    }

    #[test]
    fn nonfinite_entry_value_downgrades_to_available() {
        // Defence-in-depth: an entry whose value sneaks through as NaN
        // (e.g. through a missing tatami cell that wasn't filtered
        // upstream) must NOT reach the gradient sampler — that would
        // panic in iced's Color::new debug_assert. Downgrade to
        // Available so the renderer paints the muted neutral fill.
        let entries = vec![choropleth_entry("CA", f64::NAN), choropleth_entry("TX", f64::INFINITY)];
        let filtered_ids = vec![id("CA"), id("TX")];

        let states = compute_feature_states(&entries, &filtered_ids, 0.0, 1.0, Transform::Linear, None);

        assert_eq!(states[0], FeatureState::Available);
        assert_eq!(states[1], FeatureState::Available);
    }

    #[test]
    fn value_state_carries_normalized_t_in_unit_range() {
        let entries = vec![
            choropleth_entry("LO", 0.0),
            choropleth_entry("MID", 50.0),
            choropleth_entry("HI", 100.0),
        ];
        let filtered_ids = vec![id("LO"), id("MID"), id("HI")];

        let states = compute_feature_states(&entries, &filtered_ids, 0.0, 100.0, Transform::Linear, None);

        let unwrap_t = |s: FeatureState| match s {
            FeatureState::Value(t) => t,
            _ => panic!("expected Value, got {s:?}"),
        };
        assert!((unwrap_t(states[0]) - 0.0).abs() < 1e-6);
        assert!((unwrap_t(states[1]) - 0.5).abs() < 1e-6);
        assert!((unwrap_t(states[2]) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn blend_colors_at_50_percent_is_arithmetic_mean() {
        // The selection-fade blend uses linear-RGB interpolation. For a
        // black → white blend at t=0.5 the expected channels are 0.5;
        // for an orange (1, 0.5, 0) → grey (0.4, 0.4, 0.4) blend the
        // expected channels are (0.7, 0.45, 0.2). Both directions plus
        // the alpha channel are checked so a regression in any axis
        // surfaces immediately.
        let black = crate::core::Color::from_rgba(0.0, 0.0, 0.0, 1.0);
        let white = crate::core::Color::from_rgba(1.0, 1.0, 1.0, 1.0);
        let mid = blend_colors(black, white, 0.5);
        assert!((mid.r - 0.5).abs() < 1e-6);
        assert!((mid.g - 0.5).abs() < 1e-6);
        assert!((mid.b - 0.5).abs() < 1e-6);
        assert!((mid.a - 1.0).abs() < 1e-6);

        let orange = crate::core::Color::from_rgba(1.0, 0.5, 0.0, 1.0);
        let grey = crate::core::Color::from_rgba(0.4, 0.4, 0.4, 0.6);
        let blended = blend_colors(orange, grey, 0.5);
        assert!((blended.r - 0.7).abs() < 1e-6);
        assert!((blended.g - 0.45).abs() < 1e-6);
        assert!((blended.b - 0.2).abs() < 1e-6);
        assert!((blended.a - 0.8).abs() < 1e-6);
    }

    #[test]
    fn sequential_palette_produces_distinct_samples_across_t() {
        // End-to-end check for the path a caller hits when they pass a
        // single-hue palette (e.g. `palette::sequential(brand_blue)`)
        // through the chart's color scale. The renderer discretizes the
        // sequential palette to N stops via `palette_to_continuous_stops`,
        // then samples it with `sample_gradient` at each feature's `t`.
        // Adjacent t values must produce perceptibly distinct colors —
        // otherwise the choropleth flattens to a single shade.
        //
        // Property: samples at t ∈ {0.0, 0.5, 1.0} span ≥ 0.40 OKLch L on
        // both light and dark backgrounds. Lower than `generate_sequential`'s
        // own 0.45 span asserted in `palette.rs` because the sqrt domain
        // mapping squeezes the visible band slightly; 0.40 leaves headroom
        // without becoming a meaningless guard.
        let blue = color!(0x3366cc);
        let palette = sequential(blue);

        for (label, background) in [("light", Color::WHITE), ("dark", Color::BLACK)] {
            let seed = Seed {
                primary: blue,
                secondary: blue,
                success: blue,
                warning: blue,
                danger: blue,
                background,
            };
            let stops = palette_to_continuous_stops(&palette, &seed);
            let samples: Vec<Color> = [0.0, 0.5, 1.0]
                .into_iter()
                .map(|t| sample_gradient(&stops, t))
                .collect();
            let lightnesses: Vec<f32> = samples.iter().map(|c| to_oklch(*c).l).collect();
            let l_min = lightnesses.iter().copied().fold(f32::INFINITY, f32::min);
            let l_max = lightnesses.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            assert!(
                l_max - l_min >= 0.40,
                "{label} bg: sequential samples at t=0/0.5/1.0 should span ≥ 0.40 OKLch L, got {l_max} - {l_min} = {} ({:?})",
                l_max - l_min,
                lightnesses
            );
        }
    }

    #[test]
    fn reverse_scale_flips_continuous_stops() {
        let blue = color!(0x3366cc);
        let seed = Seed {
            primary: blue,
            secondary: blue,
            success: blue,
            warning: blue,
            danger: blue,
            background: Color::WHITE,
        };
        let forward = crate::scale::ColorScale::default().palette(sequential(blue));
        let reversed = forward.clone().reverse(true);

        let forward_stops = color_stops_for_scale(&forward, &seed);
        let reversed_stops = color_stops_for_scale(&reversed, &seed);

        assert_eq!(forward_stops.first(), reversed_stops.last());
        assert_eq!(forward_stops.last(), reversed_stops.first());
    }

    #[test]
    fn default_choropleth_palette_is_single_hue_primary() {
        assert_eq!(default_choropleth_palette(), crate::palette::Palette::SEQUENTIAL);
    }

    #[test]
    fn blend_colors_at_endpoints_returns_inputs() {
        let a = crate::core::Color::from_rgba(0.1, 0.2, 0.3, 0.4);
        let b = crate::core::Color::from_rgba(0.9, 0.8, 0.7, 0.6);
        let at_zero = blend_colors(a, b, 0.0);
        let at_one = blend_colors(a, b, 1.0);
        assert!((at_zero.r - a.r).abs() < 1e-6 && (at_zero.a - a.a).abs() < 1e-6);
        assert!((at_one.r - b.r).abs() < 1e-6 && (at_one.a - b.a).abs() < 1e-6);
    }
}

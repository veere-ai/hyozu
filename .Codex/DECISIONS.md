# Hyozu decisions

## D1 — Extend the native chart model

**Date:** 2026-11-18 · **Context:** chart coverage on feat/chart-catalog · **Status:** decided

### Issue

Adding missing chart families requires both sample transformations and layouts without Cartesian axes. Downstream applications construct charts with `chart(&Data)`.

### Investigation

At `2892f6c`, `src/data.rs:140` selects default axes from the mark. `src/chart/plot_area.rs` already routes layout, rendering and event handling for each native mark. The normal density curve can reuse the estimator in `src/data/mark/violin.rs:52`.

### Options

| | A — one widget per family | **B — native marks and transforms** | C — independent canvas gallery |
|---|---|---|---|
| API | Separate entry points per widget | **Existing chart model, themes and axes** | Owns an additional renderer |
| Geometry | Repeated scene and hit-test code | **Reuse existing mark geometry or add a shared geometry mark** | Requires separate interaction handling |
| Consumer reach | Special adapters for each widget | **Library users and gallery share one path** | Gallery visitors |

### Decision

Use B. Compute statistical transforms when observations change. Use native geometry for layouts requiring a different coordinate system.

### Why

This preserves the widget lifecycle and lets callers style, compose and inspect chart data through familiar APIs.

### Followups

Revisit layout ownership when a family requires a coordinate transform the shared mark cannot represent.

## D2 — Paint data labels in the chart scene

**Date:** 2026-11-18 · **Context:** stacked bar label clipping · **Status:** decided

### Issue

The stacked-bar gallery card clipped the top half of Q6's 260 label. The title band still had space for the glyphs. Several mark renderers used the same clipping boundary.

### Investigation

At `2892f6c`, `src/chart/plot_area/bars.rs:1325` supplied the plot rectangle to the renderer for each paragraph. The bars had already been rendered through a separate canvas frame. Line, area, pie, gauge, heatmap, waterfall, treemap and annotation renderers used the same paragraph pattern.

### Options

| | **A — chart-scoped label pass** | B — iced Overlay |
|---|---|---|
| Geometry | **Marks retain their own plot frames. Labels share chart bounds and the parent viewport** | Independent window-relative layout |
| Interaction | **Cached paragraphs and click targets use the same placement rule** | Requires additional event routing |
| Rendering | **Available to ordinary chart drawing and export renderers** | Depends on overlay processing |

### Decision

Use A. Defer paragraph drawing until every chart mark has drawn. Reserve title, legend and guide rectangles when positioning labels. Retain ordinary standalone mark drawing entry points.

### Why

Labels remain part of the chart's rendering and interaction lifecycle while gaining access to unused space at the plot edges.

### Followups

Revisit obstacle granularity if unusually dense layouts require placement between individual guide ticks.

## D3 — Compose facets from independent chart widgets

**Date:** 2026-11-18 · **Context:** ggplot2 facet coverage · **Status:** decided

### Issue

A facet group needs coordinated axis bounds while preserving each panel’s marks, legend interactions and keyboard targets.

### Investigation

Hyozu already calculates numeric bounds from each Data instance and routes interaction through its chart widget. iced rows and columns can assign each panel an equal share of the available space.

### Options

| | **A — compose ordinary charts** | B — add a facet mark to one plot area |
|---|---|---|
| Axes and titles | **Each panel owns its axes and title** | Requires multiple local transforms and guide sets |
| Interaction | **Existing chart handles each panel’s events** | The plot must identify the panel before each hit test |
| Shared scale | **Pool bounds at grid construction** | Resolve bounds within one compound scene |

### Decision

Use A. The Grid accepts pregrouped chart data and the caller chooses fixed or free scales on either axis. The Gallery maps panel indices back to the corresponding Data instance.

### Why

The same charts can appear independently or inside a grid. Each panel retains its established renderer, input behavior and event mapping.

### Followups

None.

## D4 — Keep geographic projection engines optional

**Date:** 2026-11-18 · **Context:** mixed geographic feature layers · **Status:** decided

### Issue

Geographic points, lines, polygons and their labels need one projected coordinate space. WKT and datum-grid operations may require the PROJ database. The native gallery and web-compatible chart core also need an installation that can use Rust dependencies alone.

### Investigation

GeoRust provides geometry traversal and interior-point algorithms. GeoJSON converts all seven geometry forms into those native types. Proj4rs resolves EPSG and PROJ strings in Rust. The PROJ bindings can build the upstream C++ library from source and run a WKT-defined coordinate operation.

### Options

| | A — require native PROJ | B — Rust-only transforms | **C — optional projection engines** |
|---|---|---|---|
| Deployment | Native build and database for every map | Rust-only | **Rust-only default for feature layers, native PROJ on request** |
| Coordinates | EPSG, WKT and installed datum grids | Subset implemented by Proj4rs | **Select the required operation through one layer API** |
| Existing maps | Would introduce a native dependency | Separate native model | **Existing map types and their feature requirements remain available** |

### Decision

Use C. The simple-features feature enables rich geometry, GeoJSON parsing and Proj4rs. The native-proj feature enables PROJ’s CRS resolver. Layer transformations happen ahead of widget layout. A caller can supply its own fallible transform and label-anchor function.

### Why

A geographic feature keeps its properties and identity through projection, drawing, hit testing and label placement. Polygon holes share one even–odd path with picking. Built-in chart families can still compile without either projection backend.

### Followups

None.

## D5 — Keep automatic point labels readable on light and dark surfaces

**Date** 2026-12-27 · **Context** Workplan Oracle B 0.90, B 0.87, B 0.88 · **Status** decided

### Issue

In an unmodified revenue dashboard the Budget line was pale enough that its inherited 19.3 label nearly disappeared.

### Options

| | A — Resolve with the text pair | **B — Adjust only weak ink** | C — Theme text |
|---|---|---|---|
| Legibility | Existing competition threshold | **Target 4.5∶1 for implicit small labels** | Theme dependent |
| Identity | Can lose readable hues | **Keep passing colors and mix minimally** | All implicit labels share ink |

### Decision

Use B for line and area point labels. The three reviewers agreed that legibility and series identity both matter. Composite any label fill over the chart background. Account for alpha when checking inherited ink. Mix toward contrasting text only as far as needed. Preserve explicit label colors and line strokes. Use the same ink in native and recorded output.

### Why

The current text pair can discard a readable series color. Label ink is independent of line weight and paint. The chart background is an estimate where a series passes behind an unfilled label.

## D6 — Measure vector symbols with annotation text

**Date** 2026-12-27 · **Context** Annotation callouts on dev, Veere D622 · **Status** decided

### Issue

A callout can show a symbol beside a value. Its background, connector and nearest data labels all need the combined bounds, including the ends of a round stroke.

### Investigation

At `5935e27`, `src/chart/plot_area/annotation.rs:196` sizes the note from its paragraphs and padding. `src/chart/plot_area/placement.rs:128` reserves that rectangle for surrounding labels. `src/record/path.rs:16` already represents moves, lines, quadratic and cubic curves, and closed subpaths.

### Options

| | A — Draw a separate overlay | **B — Measure a path inside the note** |
|---|---|---|
| Placement | Reproduce positioning after the note moves | **Move the symbol with the note and connector** |
| Output | Coordinate an additional rendering pass | **Reuse the chart frame and recorder** |
| Input | Accept an arbitrary widget | **Accept existing path segments in a bounded frame** |

### Decision

**Use B.** Compile absolute segments in a 24-unit frame when the annotation is built. Measure the symbol and its stroke beside the text column. Paint it with the resolved title color.

### Why

One rectangle governs edge placement, the background and collision avoidance. The screen and vector recorder see the same filled or round-stroked geometry. Callers own any source parsing.

### Followups

None.

## D7 — Reuse the series legend outside the plot

**Date** 2026-12-27 · **Context** Shared series legends, Veere D623 · **Status** decided

### Issue

Several charts may explain the same series. Their visual keys can agree even when stroke widths on the plots differ.

### Investigation

At `5935e27`, `src/chart/scene.rs:41` collects both plotting areas in order. The sample in `src/chart/legend.rs:683` has a fixed width of 1.5 pixels. The marker and dash pattern still depend on the series.

### Options

| | A — Draw separate swatches | **B — Expose the existing legend as a widget** |
|---|---|---|
| Appearance | Repeat palette, marker and wrapping rules | **Use the same layout, paint and recording code** |
| Local keys | Remove configuration from each chart | **Suppress the key in one view and retain chart data** |

### Decision

**Use B.** Compare passive legend entries by label and resolved swatch in drawing order. Let the caller choose which views omit their local series key.

### Why

A separate passive widget needs no plot layout or chart interaction state. A host can restore local legends after a mismatch by dropping the view override.

### Followups

None.

## D8 — Wrap category labels in vertical axes

**Date** 2026-12-27 · **Context** Horizontal bars on narrow dashboards · **Status** decided

### Issue

A long category name can take a third of the width of a narrow chart even when each bar has room for two lines of text.

### Investigation

At `d429161`, `src/chart/guide.rs:1593` gives vertical labels infinite width, while `src/chart/scene.rs:733` subtracts that measured width from the plot before measuring its legend. The final row height also depends on the legend and data-label insets.

### Options

| | A — Break strings in the caller | **B — Fit paragraphs in the guide** |
|---|---|---|
| Resizing | Breaks stay fixed across widths and fonts | **Use measured glyphs and tick spacing** |
| Short rows | Caller must predict final bar height | **Restore the full single-line gutter if the rows get too short** |

### Decision

**Use B.** On vertical category axes with `Overflow::Wrap`, target a quarter of the available width for each label column. Reserve the measured width, allow unbreakable words to exceed the target and check the wrapped height against the smallest mapped row. Keep the default and vertical numeric and time axes unchanged.

### Why

When both category axes fit their targets, the plot and its other decorations retain at least half the chart width. The same aligned paragraphs supply both display and export, and the chart can reclaim its full label gutter when a legend reduces the space for rows.

### Followups

None.

## D9 — Include Alaska and Hawaii in the United States preset

**Date** 2026-12-27 · **Context** US state maps on dev · **Status** decided

### Issue

A dashboard with data for 50 US states lost both Alaska and Hawaii in the default map.

### Investigation

At `59bccca`, `src/geo.rs:70` defines the US rectangle by the contiguous states. `src/chart/plot_area/geo.rs:114–115` uses it both for fitting and for filtering features. The state atlas contains all 50 states plus DC. The omitted states lie fully outside that rectangle.

### Options

| | **A — Insets** | B — Whole US extent | C — Warn about omissions |
|---|---|---|---|
| State coverage | **All states** | All states | 48 states |
| Mainland detail | **Unchanged** | Less room for small states | Unchanged |
| Cost | **Fit two additional rectangles** | Resolve the date line and show ocean | Explain missing data to every reader |

### Decision

**Use A.** Fit the Alaska and Hawaii insets relative to the fitted mainland in the United States preset. Project polygons and point overlays through the same transform. Keep the primary rectangle available for explicit crops.

### Why

An inset preserves mainland detail in narrow charts. Hit tests use the same rings that render the states. A custom extent still refers to the actual geographic coordinates, even if its bounds match the mainland.

### Followups

None.

## D10 — Share geographic targets and observed color bands across tile and polygon maps

**Date** 2026-12-27 · **Context** US income by state · **Status** decided

### Issue

Small states are hard to inspect in a narrow geographic map. The same data also needs a view in which five equally populated income bands are easy to compare, while readers can still inspect original values.

### Investigation

At `421000c`, `src/chart/plot_area/geo.rs:114–160` builds rings, IDs and bounding boxes shared by hover and drawing. `src/chart/plot_area/choropleth.rs:265–290` derives fill positions from raw values. `src/chart/scale_legend.rs:234–243` always requests a gradient for choropleths even though its stepped key already supports equal-width bands.

### Options

| | A — Heatmap | **B — Tile geometry on the shared map plane** | C — Dedicated chart |
|---|---|---|---|
| Interaction | Requires mapping row and column back to the feature | **Retains feature names, values, selection and hits** | Rebuild matching and hover |
| Classification | Grid-specific mapping | **One set of observed bounds for polygons, tiles and key** | Another scale and legend |

### Decision

**Use B.** Allow callers to assign unique IDs to equal squares and offer a US postal grid. Preserve geography for coordinate overlays and custom geographic crops. Rank finite measurements before applying selection, assigning ties to the same band. Show the observed minimum and inclusive upper limits in the original units.

### Why

A feature has the same meaning in either layout. Color bands describe the whole measured series even when a selection mutes the rest. Neither absent entries nor unavailable values affect the limits.

### Followups

None.

## D11 — Preserve authored axis limits in shared facets

**Date** 2026-12-27 · **Context** Regional scatter panels · **Status** decided

### Issue

A two-panel scatter chart requested a horizontal range of 35 to 70. Sharing its axes silently changed that range to 40 to 65.

### Investigation

At `4e716f5`, `src/facet.rs:490–497` replaces both endpoints with bounds from the pooled data. The standalone path in `src/chart/guide.rs:719–740` already respects each explicit endpoint individually when choosing the automatic limits.

### Options

| | A — Restore explicit limits after rounding | **B — Reuse the standalone axis calculation** |
|---|---|---|
| Fully explicit axes | Correct | **Correct** |
| One automatic end | May round against a different range | **Apply the fixed end before rounding** |
| Maintenance | Two policies | **One policy** |

### Decision

**Use B.** Apply the axis's explicit limits to the pooled observations and calculate only the automatic endpoints. Keep the existing scale-sharing and logarithmic rules.

### Why

The same numeric bounds should have the same meaning whether a chart stands alone or belongs to a grid. Moving that policy onto the axis lets the two layouts share it.

### Followups

None.

## D12 — Share the rounded tile outline with hover and clicks

**Date** 2026-12-27 · **Context** Geographic tile maps · **Status** decided

### Issue

The US tile preset should start with 4 px corners while allowing square tiles and larger radii. A transparent corner must not respond to a click or highlight the neighboring state.

### Investigation

At `98ce3d4`, `src/chart/plot_area/geo.rs:128–138` constructs a rectangular outline for each tile. The same rings supply the fills, hover checks and the click handler in `src/chart.rs:2494–2530`.

### Options

| | A — Round only the fill | **B — Cache rounded outlines** |
|---|---|---|
| Interaction | Invisible corners still hit | **One shape for drawing and hits** |
| Geometry | Build curves on repaint | **Flatten one template per layout and translate to each cell** |

### Decision

**Use B.** Apply a logical pixel radius to the US preset, clamp it to half the side and keep zero as the square option. Custom grids start square.

### Why

All tiles share a side length and a layout cache. The existing ray tests already handle arbitrary outlines, and the unchanged bounds keep labels centered.

### Followups

None.

## D13 — Space scalar ticks in data units

**Date** 2026-12-27 · **Context** Numeric scatter axes on dev · **Status** decided

### Issue

A scatter chart needs a tick every 0.5 cm while its data range can change. Counting every second automatic tick produces different intervals as the plot changes size.

### Investigation

At `44b46cb`, `src/data/axis/tick.rs:158–167` offers item counts or a fixed vector of positions. The guide in `src/chart/guide.rs:774–914` knows the final bounds. Grid lines use its positions in `src/chart/scene.rs:1307–1335`, including after `src/facet.rs:490–493` pools the axes.

### Options

| | A — Supply custom positions | **B — Resolve a numeric interval in the guide** |
|---|---|---|
| Changing bounds | The caller must predict every domain | **Uses the visible domain** |
| Grid and labels | Callers must also supply fractional formatting | **One position list with precision from the interval** |
| Cost | Existing API, repeated conversion in each caller | **One additional frequency variant** |

### Decision

**Use B.** Place ticks at multiples of the interval by default and honor explicit start or end alignment. Keep the existing format, gap and grid paths. Fall back to automatic spacing for invalid or unrepresentable intervals and for grids larger than 1,024 ticks. Gauges use their endpoints on fallback.

### Why

An integer index times the interval keeps positions stable across viewport changes. Checking the index range before allocation bounds the work for a mistyped step.

### Followups

None.

## D14 — Keep placed data-label bounds in vector recordings

**Date** 2026-12-28 · **Context** Chart fit checks on dev · **Status** decided

### Issue

At compact widths, adjacent bar values may overlap. A caller checking the finished plot needs to distinguish the values from numeric ticks, titles and legend entries.

### Investigation

At `bb5929e`, `src/chart/labels.rs:148–215` places the paragraphs before painting them. A paragraph can yield several font runs in `src/record/text.rs:103–166`. The recorder already manages the transform and clip in `src/record/recorder.rs:108–174`.

### Options

| | A — Infer labels from text runs | **B — Capture the placed paragraphs** |
|---|---|---|
| Identity | Requires matching text or tagging ink | **The chart already separates data labels from its guides** |
| Geometry | Reconstruct extents across fonts | **Use the shaped size at the final anchor** |
| Cost | Each caller implements matching | **One rectangle per visible label in the recording** |

### Decision

**Use B.** Expose `Recording::data_label_bounds()` in logical recording coordinates. Capture the clipped bounds inside the label layer when the active renderer is a recorder.

### Why

This keeps the original paint, placement and font selection intact. Each caller can choose how much overlap merits action.

### Followups

None.

## D15 — Resolve encoded colors against the display design

**Date** 2026-12-28 · **Context** Signed bar colors on dev · **Status** decided

### Issue

The order of a chart's series palette may differ from its named success and danger colors. Freezing those colors when building the data loses the choice of display design when a chart moves between screen and print.

### Investigation

At `762de58`, `src/design.rs:30–60` derives the palette seed from the first five series colors. Both the bar renderer in `src/chart/plot_area/bars.rs:1064–1088` and the tooltip in `src/chart.rs:3665–3683` use the same seed to paint the manually encoded fills.

### Options

| | A — Reorder the palette | B — Rebuild the chart per design | **C — Resolve encoded roles when painting** |
|---|---|---|---|
| Existing charts | Changes categorical colors | Retains colors | **Preserves series and point overrides** |
| Cost | No new API | Repeats extraction | **One additional seed, reuses the cached fill plan** |
| Screen and print | Forces both palettes into one order | Requires a separate data pass | **Uses the design already chosen by the renderer** |

### Decision

**Use C.** Add `Design::semantic_seed` with an identity default. Use this seed for bar fill encodings in both the plot and its tooltip. Keep the original palette for series assignment and point colors.

### Why

A design can choose its own role colors without changing other designs or repeating the work of mapping data to colors. The two render paths share a single precedence rule.

### Followups

None.

## D16 — Use display roles for waterfall steps and explicitly colored bars

**Date** 2026-12-28 · **Context** Bar and waterfall colors on dev · **Status** decided

### Issue

A waterfall rise and a signed bar can both request the same success role yet draw different colors. A bar legend must stay consistent with both the bar and the hover swatch.

### Investigation

At `b625602`, `src/chart/plot_area/waterfall.rs:398–400` and `src/chart/plot_area/bars.rs:1054` resolve these fills with the series palette. Flattening the legend in `src/chart/scene.rs:41–55` loses the source mark, and the square swatch is also used by other marks.

### Options

| | A — Recolor all square swatches | **B — Retain the source of bar fills** |
|---|---|---|
| Match with plot | Also changes other marks | **Only changes explicitly colored bars** |
| Storage | Unchanged | **One private flag per legend entry** |
| Public interface | Unchanged | **Unchanged** |

### Decision

**Use B.** Resolve waterfall and bar fill roles with the display design. Keep a private flag during legend extraction for drawing and comparing bar swatches.

### Why

The plot, hover and shared legend agree without changing automatic series colors, point overrides or other marks. A design with the default semantic seed retains its existing appearance.

### Followups

None.

## D17 — Resolve named line and area colors with the display design

**Date** 2026-12-28 · **Context** D16, explicit series colors · **Status** decided

### Issue

A line using the danger role could disagree with a bar using the same role.

### Investigation

Line and area drawing used a categorical palette slot for an explicit color. Hover and legend keys repeated that lookup. A design can assign different colors to the role and the slot.

### Options

| | A — Reorder the palette | **B — Extend D16 to lines and areas** |
|---|---|---|
| Automatic series | Changes their colors | **Keeps their order and colors** |
| Explicit roles | Couples names to slot order | **Uses the display design** |

### Decision

**Use B.** Resolve named line and area colors at display time, including markers, label ink and backgrounds, hover swatches and legend keys. Keep automatic colors on the existing palette.

### Why

The same role now follows appearance changes across these marks. Explicit literal colors and the default design preserve their existing behavior.

### Followups

None.

## D18 — Use measured point labels on Cartesian XY marks

**Date** 2026-12-28 · **Context** Sparse XY series on dev · **Status** decided

### Issue

A single selected value on a curve needs a visible label below its marker. That label must follow the selected datum when other values are missing.

### Investigation

At `d574c27`, `src/data/mark/xy.rs:50–61` holds geographic tooltip text. Cartesian XY drawing stops at markers. The line renderer at `src/chart/plot_area/line.rs:143–225,283–334` already measures point labels, retains source indices and positions labels against other series.

### Options

| | A — Add a text mark per point | **B — Share line label layout** |
|---|---|---|
| Identity | Requires a separate mapping to the point | **Retains the existing mark and source index** |
| Placement | Requires custom offsets and clipping | **Uses measured insets, marker diameter and shared obstacle checks** |

### Decision

**Use B.** Accept an optional line label configuration on Cartesian XY data. Shape its paragraphs during layout and use the existing XY coordinates and sizes. Leave geographic tooltip data independent.

### Why

A label can participate in the chart’s placement and hit testing without adding a plotted series or changing the point used for hover. Only labelled XY marks allocate a label layer.

### Followups

None.

## D19 — Resolve Cartesian marker hover and activation together

**Date** 2026-12-28 · **Context** Shared X values in scatter and mixed charts · **Status** decided

### Issue

Two states have the same 38.5% reading but different incomes. Hover chose the first state even over the second marker, and clicking the marker supplied no record.

### Investigation

At `0af436d`, the scan in `src/chart.rs` groups rows by horizontal position. The XY renderer in `src/chart/plot_area/xy.rs` knows both coordinates and the displayed diameter. Keyboard and linked cursors still need the horizontal scan.

### Options

| | A — Add clicks alone | **B — Share the marker hit test** | C — Replace all horizontal scans |
|---|---|---|---|
| Record identity | Tooltips can disagree | **Uses the same sparse index on hover and release** | Requires positions for linked cursors |
| Mixed plots | Distant dots can interfere | **Retains grouped line and bar readings** | Alters unrelated line interaction |

### Decision

**Use B.** Check visible Cartesian markers against their animated geometry on mouse and touch. Prefer direct hits, then closer centers, then paint order. Allow four logical pixels of tolerance without taking a direct bar hit. Put the selected record first in explicit grouped hover and retain other mark types at its X.

### Why

The record under the pointer stays identifiable even when another series shares its horizontal coordinate or missing values leave gaps in the source.

### Followups

Revisit only if pointer access to every exactly coincident record is required. Today the topmost marker wins.

## D20 — Keep rule captions and strokes clear of measured values

**Date** 2026-12-28 · **Context** Cartesian reference lines · **Status** decided

### Issue

A caption can straddle the edge of a filled bar. A line through the digits of a nearby value is hard to read even when the caption has room.

### Investigation

At `3bda068`, `src/chart/plot_area/placement.rs:83` reserves the measured bar labels. The caption search in `src/chart/plot_area/rule.rs:251` overlooks the bar bodies and can fall back to a position occupied by text. The stroke spans the entire plot.

### Options

| | A — Reserve a gutter | **B — Measure available space** | C — Always back captions |
|---|---|---|---|
| Plot area | Shrinks with every caption | **Unchanged** | Unchanged |
| Readability | Separates captions from bars | **Uses gaps first and protects values** | Can cover nearby text |
| Cost | Extra layout insets | **Extend the existing search** | One fill per caption |

### Decision

**Use B.** Search along both sides of a rule for a clear position. Allow a caption on a bar with a chart-colored backing only when the text has no clear position and still misses other labels. Interrupt the stroke wherever it crosses a measured value, including on rules without captions.

### Why

The original scale, mark locations and value anchors stay intact. A gap in the stroke preserves the actual surface and text contrast under a value.

### Followups

Revisit gutters if dense plots routinely leave no safe position for a caption.

## D21 — Give reference rules an explicit line style

**Date** 2026-12-28 · **Context** Reference marks · **Status** decided

### Issue

A threshold and an observed series can both appear as solid strokes. Authors need a way to distinguish them even in monochrome.

### Investigation

At `3bda068`, `src/data/mark/rule.rs:17` exposes width and color but no dash pattern. Lines already accept `LineStyle` in `src/data/mark/line.rs:156`. Lines and area edges use the same dash lengths and round caps for dots.

### Options

| | **A — Explicit style** | B — Dash new data-bound rules | C — Keep rules solid |
|---|---|---|---|
| Appearance | **Solid unless styled** | Depends on value origin | Always solid |
| Compatibility | **All defaults preserved** | Similar rules can differ | All defaults preserved |
| Author control | **Same choices as lines** | Requires a default policy at each source | Width and color only |

### Decision

**Use A.** Add `Rule::style(LineStyle)` with a solid default. Share stroke construction with lines and area edges. The gaps protecting values in D20 apply to every style.

### Why

An author can distinguish targets by pattern without depending on color. The value's origin has no effect on its appearance.

### Followups

Revisit automatic styling only if a chart theme defines roles for specific kinds of reference lines.

## D22 — Read distribution summaries from the plotted entries

**Date** 2026-12-28 · **Context** Box plots and violins · **Status** decided

### Issue

A reader who needs exact quartiles should get the same numbers as the chart. An empty category must remain distinguishable from a sample containing a single zero.

### Investigation

At `ef00c47`, `src/data/mark/boxplot.rs:34` creates five zeros for an empty sample. Its whiskers stop at observations inside the fences. The overlay in `src/data/mark/violin.rs:97` uses the full sample range. Neither entry exposes the number of observations.

### Options

| | A — Recompute in each client | **B — Read the stored summary** | C — Retain raw samples |
|---|---|---|---|
| Fidelity | Each client must match both whisker conventions | **Same values as the marks** | Requires a second calculation |
| Storage | Clients retain observations | **One count alongside existing statistics** | Grows with sample size |
| Precomputed data | Original samples unavailable | **Unknown count stays unknown** | Original samples unavailable |

### Decision

**Use B.** Expose a shared five-value summary and the sample count through read-only accessors. Keep box outliers separate. An empty sample has count zero and no summary, and retains its category without contributing to value bounds.

### Why

This keeps quartile interpolation in one place and preserves the distinct endpoints drawn by each mark. A precomputed density can carry a supplied overlay without implying a sample size.

### Followups

Revisit if precomputed entries need an explicit author-supplied count.

## D23 — Separate strip observations at layout time

**Date** 2026-12-28 · **Context** Categorical scatter · **Status** decided

### Issue

Repeated or nearby observations overlap when plotted at a category's center. A reader should be able to identify each point and recover its category and measured value.

### Investigation

At `e8a43b5`, `src/stats/fit.rs:108` applies seeded jitter to coordinates and skips incomplete pairs. Scatter painting and hit testing already share projected marker centers in `src/chart/plot_area/xy.rs:228`. The distribution axis in `src/data/axis.rs:275` retains category positions even when an entry has no observations.

### Options

| | A — Jitter data coordinates | **B — Offset projected XY markers** | C — Add a new mark |
|---|---|---|---|
| Accuracy | Alters coordinates before scaling | **Leaves both data coordinates intact** | Needs separate projection |
| Overlap | Moves isolated points too | **Uses actual marker sizes at the current width** | Requires its own layout |
| Interaction | Filtered indices can shift | **Reuses existing marker targets** | Requires separate targeting |

### Decision

**Use B.** Opt into named categories with `Xy::strip`. Group overlapping vertical spans within each category, including across series. Place their centers in horizontal lanes, preserving source order for ties. Keep the original point indices for keyboard, pointer and annotation targets.

### Why

The measured value remains on its exact scale. Blank rows retain their slots and disconnected observations stay centered. At very high density the available category width limits the separation, so markers can still partially overlap.

### Followups

Revisit packing if variable marker sizes routinely crowd a category.

## D24 — Orient strips without rewriting observations

**Date** 2026-12-28 · **Context** Categorical scatter · **Status** decided

### Issue

Long categories need more room than the bottom axis can provide. Comparing two groups in one strip also requires the legend to distinguish hollow and filled points of the same color.

### Investigation

At `09e8872`, `src/data/mark/xy.rs:134` puts all strip categories on the bottom axis. The packing in `src/chart/plot_area/strip.rs:23` measures the horizontal band and moves only x. The tooltip in `src/chart.rs:3815` uses the original x as the category index. Scatter legends use a square at `src/data/mark.rs:178` even though line legends already resolve marker fills and outlines.

### Options

| | A — Keep strips vertical | **B — Orient during projection** | C — Exchange input channels |
|---|---|---|---|
| Labels | Long names compete for width | **One name per row** | One name per row |
| Interaction | Existing targets | **Original category and value on either axis** | Every consumer needs the new order |
| Layout | No change | **Reuse one packing pass** | Adapt packing and mark semantics |

### Decision

**Use B.** Keep D23 as the default. After `strip`, `horizontal` maps the measured value to the bottom axis and puts the first named category at the top. Offset only the category coordinate. Use the same marker path for plot and legend and include fill opacity and outline in the legend comparison.

### Why

Source indices, measurement labels, keyboard selection and linked category cursors keep the same meaning in either orientation. Series with different symbols retain distinct keys.

### Followups

Revisit if a strip needs independent category axes within the same plot.

## D25 — Resolve point and distribution colors with the display design

**Date** 2026-12-28 · **Context** D16, D17 and D24 · **Status** decided

### Issue

An explicit success or danger color could change between a bar and a point, box or violin in the same chart.

### Investigation

At `783ad91`, `src/chart/plot_area/xy.rs:283`, `boxplot.rs:242` and `violin.rs:210` use the palette seed for explicit colors. The legend omits these marks from role resolution and `src/chart.rs:3657` drops the selected point color on hover.

### Options

| | A — Resolve at construction | **B — Extend D17 to points and distributions** |
|---|---|---|
| Different display designs | Rebuild chart data | **Resolve when drawing** |
| Explicit marker overrides | Resolve separately for each design | **Apply the same precedence to plot, legend and hover** |

### Decision

**Use B.** Resolve explicit XY, box and violin colors with the display design, including strip markers, outlines and legend keys. Preserve the palette seed for automatic assignment.

### Why

Named colors can follow screen and print designs without changing literal colors or palette order.

### Followups

None.

## D26 — Project waterfall steps as columns or rows

**Date** 2026-12-28 · **Context** D16, D24 and horizontal bars · **Status** decided

### Issue

Long step names compete for space below a narrow waterfall. Turning it must preserve the order of contributions and totals.

### Investigation

At `e9f89f5`, `src/data/mark/waterfall.rs` specifies bottom categories and left values. The plot projects the running total onto y. The click handler already retains source indices across missing steps.

### Options

| | A — Reverse input steps | **B — Project the same steps on either axis** |
|---|---|---|
| Running totals | Changes the calculation | **Same signed changes and resets** |
| Reading order | Affects source indices | **Use the category axis order of horizontal bars** |

### Decision

**Use B.** Keep vertical waterfalls as the default. Use `horizontal()` for rows and reverse the y axis to start at the top. Resolve labels and connectors from the projected endpoints. Keep the source slot and signed amount or absolute total for interaction.

### Why

One running total calculation supports either layout, including when the axis zooms into a small change.

### Followups

None.

## D27 — Expose a local point and draw its peer independently

**Date** 2026-12-28 · **Context** D19 and Veere D740 · **Status** decided

### Issue

Two earthquakes share longitude 181.96 but have depths of 649 km and 53 km. A shared horizontal cursor cannot distinguish them.

### Investigation

The local picker knows the exact mark and point. The host knows which observation an entry denotes after filtering and sorting each plot. Shared X cursors and keyboard navigation intentionally have different semantics.

### Options

| | A — Share X | **B — Expose the pointer target and accept an exact entry** | C — Store host row IDs in each chart |
|---|---|---|---|
| Duplicates | Can select another event | **Exact visible point or nothing** | Exact after copying identity into each plot |
| Cost | Existing interface | **Two optional widget builders** | Additional data and lookup rules |

### Decision

**Use B.** Notify the host when the local pointer changes or leaves a Cartesian XY entry. Let the host supply a peer entry for a passive ring. Keep existing action handlers and shared X cursors independent.

### Why

The host retains control of identity and access while the renderer resolves the exact entry against current visibility and animation. Highlighting a peer generates no further pointer event.

### Followups

None.

## D28 — Fit crossing map scopes on one longitude frame

**Date** 2026-12-28 · **Context** Veere D745, Oracle unanimous B · **Status** decided

### Issue

The longitude range 165.67° to 188.13° spans 22.46°. Wrapping observations to signed longitude without moving the map seam separates neighboring observations and land.

### Investigation

At `a58bee0`, `src/geo.rs` split imported polygons at ±180° and fitted literal longitude bounds. The cached plane in `src/chart/plot_area/geo.rs` filtered features before projecting them. Changing only point positions left western islands outside the frame.

### Options

| | A — Normalize points | **B — Use the fitted scope's meridian** | C — Add an independent center |
|---|---|---|---|
| Regional fit | Splits date-line groups | **One continuous regional frame** | Requires a second input |
| Integration | Keeps the old cut | **Existing custom bounds and cache key** | Another setting to coordinate |

### Decision

**Use B.** An ordered custom interval extending past ±180° centers the projection on its midpoint. Split land at the opposite meridian. Expose the same longitude and rings to label placement. Retain ordinary scopes, insets, and source coordinates.

### Why

A single cached plane keeps polygon drawing, labels, points, picking and recorded output aligned.

### Followups

None.

## D29 — Share marker picking with geographic observations

**Date** 2026-12-28 · **Context** D27, Veere D748, unanimous Oracle B · **Status** decided

### Issue

A larger bubble could take a click at a smaller bubble’s center. Distinct observations can share a geographic label.

### Investigation

At `c24cfff` the map picker subtracted each radius from its center distance and included hidden series. Cartesian picking already ranked direct hits before near misses and kept the nearest visible center.

### Options

| | A — Cap the diameter | **B — Share point settings** | C — New layer |
|---|---|---|---|
| Picking | Larger markers can still steal hits | **Same ranking for every XY marker** | Requires another picker |
| Identity | Geographic feature | **Entry or geographic feature** | New layer convention |

### Decision

**Use B.** Pick within the projected plane. Give geographic marks an opt-in entry target using the original mark and point indices. A feature id retains priority. Use the same geometry for clicks, linked hover and highlights.

### Why

Local indices distinguish observations independently of repeated text. The caller can map each hit through its own grouping and filtering.

### Followups

None.

## D30 — Read relative observation density on the fitted map

**Date** 2026-12-28 · **Context** dev, D28 and D29 · **Status** decided

### Issue

Dense groups of geographic observations hide one another. A reader needs to see concentrations while keeping the original point reading and geographic context available.

### Investigation

At `e65b096`, `src/chart/plot_area/geo.rs:184` projects observation centers through the fitted plane. The backdrop at `src/chart/plot_area/choropleth/context.rs:53` already registers raster imagery against that fit. The same projection handles both sides of the date line.

### Options

| | **A — Alternate reading** | B — Independent density layer | C — Separate chart |
|---|---|---|---|
| Data | **Reuse the active observations** | Can have separate filters | Repeat bindings |
| Geometry | **Same plane as the backdrop** | Can overlay points | Must synchronize viewports |
| Interaction | **One aggregate or one point** | Requires hit priority | Requires navigation |

### Decision

**Choose A.** Give the geographic backdrop an optional relative density reading. Project unit-weight observations and smooth with a Gaussian of 16 logical pixels by default. Cache a bounded field per map. Label the active count and display intensity relative to the peak. Hover reports the aggregate without targeting a record.

### Why

The caller owns filtering and chooses which reading to show. The default answers where records cluster within the current view. It does not estimate a geographic rate or use marker magnitude as weight. Keeping the field separate from its painted colors supports theme changes and the existing native image recorder.

### Followups

Revisit B if callers need independent density filters and simultaneous point overlays.

## D31 — Distinguish opacity differences in marker legends

**Date** 2026-12-28 · **Context** D24, D25 · **Status** decided

### Issue

A map and scatter chart can use the same categories and colors but different opacity to manage overlap. Authors need to know when that single choice prevents sharing a legend.

### Investigation

At `f3a0ffb`, `src/chart/legend/key.rs:108` resolves each marker fill with its own opacity. A fill at 82% and a solid fill yield distinct signatures even with matching labels, sizes, outlines and hues.

### Options

| | A — Exact comparison only | **B — Separate opacity comparison** | C — Ignore opacity in equality |
|---|---|---|---|
| Author feedback | Cannot identify the difference | **Can name the difference** | Hides the difference |
| Shared swatches | Exact | **Exact** | Can misrepresent either plot |

### Decision

**Use B.** Keep equality exact. Give callers a separate comparison that requires at least one differing visible fill alpha, identical ordered labels and equal remaining properties.

### Why

The author can preserve different opacity where it improves readability. Callers need no access to private drawing details.

### Followups

Revisit the scope if a different mark needs its own explanation.

## D32 — Fit labels to individual bar segments

**Date** 2026-12-28 · **Context** dev, 6a56bdd · **Status** decided

### Issue

An outside label on one segment can land across the next segment. Several values on a short stack can occupy the same space.

### Investigation

At `6a56bdd`, `src/chart/plot_area/bars.rs:1326` moves an inside label outside when its measured text exceeds the segment. At lines 1080–1150, the contrast check sees only the fills resolved so far and samples the anchor even if the glyphs extend across a boundary.

### Options

| | A — Keep every label | B — Hide all segment labels | **C — Fit labels inside** |
|---|---|---|---|
| Readability | Values can overlap | No values visible | **Keep values that fit** |
| Author control | Explicit positions remain | Loses useful labels | **Explicit positions remain** |

### Decision

**Use C.** Offer `Label::fit_inside()` for automatic placement. Reserve no outside space. Center each label where its measured text and padding fit and omit the rest from drawing and picking. Resolve stacked label contrast after every visible segment has a fill. Keep explicit positions, colors and backgrounds.

### Why

Only the renderer knows both the shaped text and the segment size at the current dimensions. A caller can choose this behavior for implicit labels while keeping authored positions and ordinary bars unchanged.

### Followups

Revisit if a chart requires every value to stay visible at narrow widths.

## D33 — Consistent widths for automatic integer labels

**Date** 2026-12-28 · **Context** D32 · **Status** decided

### Issue

Narrow digits can make individual counts look deliberately highlighted when wider digits disappear from equally tall or taller segments.

### Investigation

In a 675 px chart, an 18.66 px column fit “18” at 12.52 px with the 3 px selection padding on each side. “36” needed 14.51 px and disappeared. With a shared threshold, 5 labels fit using selection padding and 38 fit using the existing 1 px column inset.

### Options

| | A — Individual widths | **B — Shared width per digit count** | C — Adapt padding per label |
|---|---|---|---|
| Visibility | Depends on glyphs | **Consistent for equally wide columns** | Varies by glyph and inset |

### Decision

**Use B.** For automatic positive integer labels on stacked columns, use the widest shaped count of each length in the same font and size. Apply the existing cross-axis inset. Center the actual text and check each segment’s height independently. Keep individual measurements for custom formats and point overrides.

### Why

Readers can compare counts without digit shapes deciding which values appear. The layout already has the shaped labels available.

### Followups

Revisit this threshold if narrow charts require a separate reading of the values.

## D34 — Keep point centers aligned with edge ticks

**Date** 2026-12-28 · **Context** e22bd9e · **Status** decided

### Issue

Scatter and strip charts cropped points centered on a domain endpoint.

### Investigation

Without a fixed label, `chart/plot_area/xy.rs` requested no inset. A recorded 10 px marker at the origin extended 5 px beyond the frame on both axes.

### Options

| | A — Extend the domain | **B — Measure marker insets** | C — Expand the clip |
|---|---|---|---|
| Axis behavior | Changes authored bounds | **Ticks and centers share the inset** | Marks can overlap labels |
| Space | Depends on scale | **Only on edges reached by a marker** | Draws outside the frame |

### Decision

**Use B.** Feed each visible Cartesian marker's radius including stroke into the existing per-edge inset calculation. Preserve the geographic projection and zoom window clips.

### Why

The guide, projected centers and hit targets continue to use the same coordinates. The zero tick retains its meaning.

### Followups

Revisit if another mark needs a different clearance than its hit radius.

## D35 — Anchor sparse line labels at their samples

**Date** 2026-12-28 · **Context** be9693e · **Status** decided

### Issue

An end label can move to clear another series. Readers need to see which sample it identifies.

### Investigation

At be9693e, `src/chart/plot_area/line.rs` lines 214–271 retained the original indices of placed labels. The marker builder at `src/data/mark/line.rs` line 237 treated an explicit hide like an untouched line.

### Options

| | A — Explicit only | **B — Anchor visible labels** | C — Mark all samples |
|---|---|---|---|
| Sparse labels | Requires manual pairing | **Follows placement and clipping** | Adds dots to unlabeled samples |
| Density | Author decides | **Check distances in pixels** | Dots can merge into a stroke |

### Decision

**Use B.** A line with no marker override draws a circle in its series color at each labeled observation. Omit both automatic dots when adjacent labeled centers are less than one diameter apart. An explicit marker configuration, including `None`, replaces this default.

### Why

Layout knows which labels survived projection and where their samples sit. It can keep an isolated endpoint visible even on a dense line. Legend swatches continue to reflect only explicit markers.

### Followups

Revisit if a future series label has no associated sample.

## D36 — Separate automatic label dots from their lines

**Date** 2026-12-28 · **Context** 8df67e8 · **Status** decided

### Issue

On a thick line the automatic dot from D35 blends into the last segment.

### Investigation

At 8df67e8, `src/chart/plot_area/line.rs` lines 580–596 draw both marks in the same ink. The renderer already receives the plot surface through `Design::background_color`, including on transparent frames with a known host surface.

### Options

| | A — Shorten the line | **B — Stroke the dot** | C — Increase padding |
|---|---|---|---|
| Separation | Visible gap | **Visible gap on known surfaces** | Still touches |
| Geometry | Changes the trace | **Preserves the trace and dash phase** | Moves the plot |

### Decision

**Use B.** Draw automatic dots with a 4 px radius and a centered 2 px surface stroke. Reserve the outer 5 px radius for spacing. If the design reports a translucent surface, retain the original unstroked 3 px core.

### Why

The series keeps its original path and visible dot size. Explicit marker styles remain under author control.

### Followups

Revisit the translucent fallback if the renderer supports subtractive masks.

## D37 — Target five automatic numeric intervals

**Date** 2026-12-28 · **Context** dev at 04b62fd · **Status** decided

### Issue

The wide sugar scatter had 13 x labels. Fable used 6 for the same range. A fixed target of five intervals would crowd narrow charts.

### Investigation

At 04b62fd, src/chart/guide.rs lines 70–111 derive space from orientation. Lines 777–903 select ticks after computing domains and accounting for gaps. Fable's standalone cereal dashboard lines 274–279 use an upward step through 1, 2, 2.5, 5 and 10 in each decade. All three reviewers in dashboard-components-20261227/proof/oracle189 favored the adaptive cap.

### Options

| | A — Always target five | **B — Cap by available space** | C — Keep 2–12 |
|---|---|---|---|
| Narrow views | Labels can collide | **Budget respects extent** | Budget respects extent |
| Wide views | Consistent | **Consistent** | Adds ticks as width grows |
| Scope | Scalar guides | **Scalar guides** | Unchanged |

### Decision

**Use B.** For automatic scalar guides, aim for up to five visible intervals subject to orientation and space. Round up through 1, 2, 2.5, 5 and 10 per decade, allowing an extra decimal for quarter steps. Retry the prior rounding when an upward step would leave fewer than two ticks. Preserve the domain, broken-axis mapping and the explicit intervals from D13.

### Why

One scale retains its spacing across large widths. Narrow views can still reduce density. Named positions, time and logarithmic scales retain their specialized behavior.

### Followups

None.

## D38 — Category colors and summary marks on strip plots

**Date** 2026-12-28 · **Context** dev at 4c76d1e · **Status** decided

### Issue

A single strip series could only paint each group the same color. Median or mean labels required extra marks that could distort selection and the value domain.

### Investigation

At 4c76d1e, src/data/mark/xy.rs lines 123–193 already map each observation to a category index in either orientation. The plot collects projected dots in src/chart/plot_area/strip.rs lines 19–78. The shared obstacle pass in src/chart/plot_area/placement.rs lines 24–180 can reserve summary strokes before choosing a text location.

### Options

| | A — Extra series | **B — Strip options** | C — Compute statistics in Hyozu |
|---|---|---|---|
| Selection | Extra target indices | **Keeps source rows** | Keeps source rows |
| Statistics | Rebuild layers | **Caller chooses statistic and number format** | Duplicates grouping and filtering rules |

### Decision

**Use B.** Accept category-indexed color and summary values after strip configuration. Resolve colors against the theme for both marks and hover. Project summary ticks in the original data domain and place shaped captions in the shared collision pass. Retain the tick if no clear space remains.

### Why

The caller already knows the filtered population and the intended units. Hyozu owns projection, typography, contrast and pointer geometry.

### Followups

None.

## D39 — Record the final scalar tick groups

**Date** 2026-12-28 · **Context** dev at a1b1e64 · **Status** decided

### Issue

A consumer checking numeric label precision needs the actual values and text selected for a given viewport. A label formatter may see several candidate grids before layout settles.

### Investigation

At a1b1e64, src/chart/guide.rs lines 1361–1366 store final label data from the guide. Lines 2034–2053 draw those labels either rotated or as paragraphs. The recorder already captures label placement and plot geometry in src/record/recorder.rs lines 83–120. Reviewers in dashboard-components-20261227/proof/oracle191 favored checking the final labels.

### Options

| | A — Infer from formats | **B — Capture guide labels** | C — Parse glyphs |
|---|---|---|---|
| Coverage | Misses responsive steps | **Uses the actual grid after layout** | Includes unrelated text |
| Data positions | Unknown | **Preserved** | Must reconstruct |
| Cost | Low | **Only recordings copy strings** | Spatial search |

### Decision

**Use B.** Expose each drawn numeric guide’s orientation and its nonempty label pairs through Recording::numeric_axes. Skip explicit name lists, category, index, time and hidden guides. Keep formatting policy with the caller.

### Why

The guide retains the original data positions and formatted strings before the renderer splits them into glyph runs. Recording can capture both horizontal and rotated labels at one point without invoking a formatter again.

### Followups

None.

## D40 — Secondary category labels

**Date** 2026-12-28 · **Context** dev at 7ee5f2e · **Status** decided

### Issue

A category can have a short description or sample count that should read as a second line while keeping the primary name intact.

### Investigation

At 7ee5f2e, src/data/mark/xy.rs lines 218–228 create a category axis for either strip orientation. In src/chart/guide.rs lines 942–1002, the guide chooses ticks before formatting labels, retaining each data position. Reviewers in dashboard-components-20261227/proof/oracle192 favored separate secondary text with primary labels taking precedence.

### Options

| | **A — Native secondary lines** | B — Always stack counts | C — Embed newlines |
|---|---|---|---|
| Content | **Arbitrary category detail** | Counts only | Arbitrary strings |
| Measurement | **Separate style and collision fallback** | Separate style | Same style for both lines |
| Existing charts | **Opt in** | Changes inline counts | Caller handles wrapping |

### Decision

**Use A.** Axis::label_subtitles and Xy::strip_subtitles accept optional lines in category order. Fit both lines to the tick, then drop secondary lines together if they collide. Use the existing label contrast calculation for secondary text.

### Why

The category position survives reversal and tick thinning. Separate measurements keep primary names and axis spacing usable when the plot shrinks.

### Followups

None.

## D41 — Separate chart guide and summary styles

**Date** 2026-12-28 · **Context** dev at 175dffb · **Status** decided

### Issue

A host needs quieter gridlines and distinct, readable summary ticks without changing its data lines, axis borders or captions.

### Investigation

At 175dffb, src/chart/plot_area.rs lines 1299–1378 batch gridlines as solid paths. In src/chart/plot_area/xy.rs line 404, strip summary captions and strokes share the text color. In src/chart/plot_area/line.rs lines 704–715, dashed lines already start a new stroke per run to avoid diagonal jumps. Reviewers in dashboard-components-20261227/proof/oracle193 favored theming each role separately.

### Options

| | **A — Theme by role** | B — Dash every stroke | C — Style each chart |
|---|---|---|---|
| Control | **Independent grid and tick styles** | Includes axes and data | Per-chart settings |
| Defaults | **Host selects, chart overrides** | Replaces existing choices | Each host repeats work |
| Drawing | **Reuse line patterns** | Subpaths can connect | Duplicate host logic |

### Decision

**Use A.** Add grid_style, minor_grid_style and summary_color to Design with per-axis and per-strip overrides. Keep the summary caption in the theme text color. Expose chart::point_ink so hosts can use the same contrast calculation for quiet axis labels. Use a shared 7 px default point diameter for markers and automatic line-label anchors while preserving authored shapes and sizes.

### Why

A major grid can be dashed without weakening the solid summary ticks, reference rules or data. Sharing the dash implementation keeps each gridline separate and the solid path batched. Sharing the point diameter keeps auto-label margins and visible fills in sync.

### Followups

None.

## D42 — Exact coincidences in Cartesian scatter plots

**Date** 2026-12-28 · **Context** dev at 3e2ac90 · **Status** decided

### Issue

A category can hide every other category at a shared x and y. The chart still needs to target each source record and show how many records a color represents.

### Investigation

At 3e2ac90, src/chart/plot_area/xy.rs lines 97–100 resolve point sizes before measuring labels. Lines 344–388 paint each row separately. In src/chart/point.rs lines 231–256 the last painted point wins an exact tie. The U10 controls in dashboard-components-20261227/proof/zero/controls139 and controls160 each draw one sector per manufacturer. The first gives each manufacturer an equal angle. The second weights the angle by its row count.

### Options

| | A — Collapse records | **B — Share geometry during layout** | C — Offset centers |
|---|---|---|---|
| Coordinates | Exact | **Exact on the same axis pair** | Changes displayed values |
| Selection | One target per aggregate | **One angular range per source row** | One target per point |
| Work | Rebuild row mappings | **Group opted-in markers once during layout** | Resolve collisions in pixels |

### Decision

**Use B.** Group finite, identical data coordinates on visible, compatible circular marks. Keep one painted sector per mark in mark order. Split each sector into invisible subranges for row selection. Let callers choose equal angles per mark or angles proportional to record counts. Reuse the pie path and the resolved marker diameters.

### Why

Matching before projection avoids merging neighbors that round to the same pixel. Sharing diameters keeps insets, labels, selection and painting aligned. Size encodings, strip plots, other shapes and geographic coordinates keep their own layouts.

### Followups

None.

## D43 — Record category typography and placed strip dots

**Date** 2026-12-28 · **Context** dev at 72093be · **Status** decided

### Issue

Chart reviewers need to distinguish category names from other text, know whether a second line fits and measure how much space dots occupy within each category.

### Investigation

At 72093be, src/chart/guide.rs lines 1452–1454 discard crowded subtitles and lines 2033–2053 resolve the final secondary ink. In src/chart/plot_area/strip.rs lines 29–82, packing moves markers across a category band after projection. The marker iterator in src/chart/plot_area/xy.rs lines 276–306 retains source indices through gaps.

### Options

| | A — Read the input marks | **B — Extend recording** | C — Match vector primitives |
|---|---|---|---|
| Labels | Includes omitted lines | **Uses fitted labels and resolved ink** | Glyph runs can split a word |
| Dots | Lacks final spacing | **Keeps original categories through placement** | Loses identities at ties |
| Runtime | Repeat layout | **Only recorders collect results** | Search all paths and runs |

### Decision

**Use B.** Extend D39 with the visible category guides, the primary weight and composited color, and the same pair for subtitles when present. Record strip series separately from hover targets. Include each series’ available band width and each visible marker’s category index and bounds.

### Why

The layout already resolved the labels, colors, positions and sizes. Consumers can assess hierarchy and density at the intended dimensions without rerunning formatters or reconstructing category identities from pixels.

### Followups

None.

## D44 — Spread strip points across the category band

**Date** 2026-12-28 · **Context** dev at 7a410ab · **Status** decided

### Issue

Packed strips can leave a large band of unused space while many observations nearly touch. The measured coordinate must stay exact.

| | **A — Even lanes** | B — Farthest gap per observation | C — Keyed jitter |
|---|---|---|---|
| Separation | **Choose the largest guaranteed gap** | Depends on insertion order | Collisions possible |
| Work after sorting | **Bounded sliding window passes** | Repeated neighbor searches | One pass |
| Filtering | Reflow | Reflow | **Stable offsets** |

### Decision

**Adopt A for spread.** For each category find the largest feasible gap between dots within a lane and between adjacent lanes. Cycle through lanes by projected value with stable ties. Retain packing by default and offer keyed jitter when rows should keep their offsets across filters.

### Why

A single sliding window measures the number of lanes needed for any candidate gap. The count increases as the gap widens, so a bounded binary search handles dense ties without comparing every pair. Labels and hit testing use the same projected centers.

### Followups

Superseded by D45.

## D45 — Keep spread strips clustered around their category

**Date** 2026-12-28 · **Context** dev at c574880 · **Status** decided

### Issue

D44 filled most of each shelf even for sparse observations. The cereal plot lost its visible clusters.

### Investigation

At c574880, `src/chart/plot_area/strip.rs` lines 148–175 maximize spacing across the category. [Seaborn 0.13.2](https://github.com/mwaskom/seaborn/blob/v0.13.2/seaborn/categorical.py#L2965-L3139) favors positions near a centerline. [Observable Plot 0.6.17](https://github.com/observablehq/plot/blob/v0.6.17/src/transforms/dodge.js#L55-L111) computes tangent positions with padding.

### Options

| | A — Narrower fixed lanes | **B — Bounded swarm** | C — Center every free dot |
|---|---|---|---|
| Sparse points | Follow the densest stack | **Small, varied offsets** | Resemble packed strips |
| Clearance | Fixed pitch | **Use both radii and the value difference** | Same tangency calculation |

### Decision

**Adopt B.** Alternate five targets within the central 8% of the band, capped at one radius from center. Choose the nearest free position along the category axis with 1 px of extra clearance. Drop that gap if necessary. Use symmetric lanes for equal stacks and as a fallback for crowded groups, compressing the spacing if the band cannot fit the markers.

### Why

At 214 × 402 px, the 65 cereal observations occupied 48, 63 and 39 px between the outermost centers of each shelf. All three medians fit. The minimum center distance was 12 px for 11 px outlined markers. Measured coordinates, packing and keyed jitter stay unchanged.

### Followups

None.

## D46 — Shade between two straight lines by series ID

**Date** 2026-12-29 · **Context** dev at c32fe40 · **Status** decided

### Issue

Comparing a forecast with its budget needs a change of fill color where the lines cross. A missing observation or a hidden line must leave its space clear. Hover and labels still need the original observations.

### Investigation

At c32fe40, `src/chart/plot_area/line.rs` lines 395–410 project and split each path according to the line’s blank policy. `src/chart/plot_area.rs` lines 1637–1655 apply legend visibility when drawing the strokes. The group decorations in `src/data/mark/line/group.rs` lines 1–8 compare values only at sampled positions.

### Options

| | A — Separate area mark | **B — Link two line IDs** | C — Join legend names |
|---|---|---|---|
| Values | Repeat both series | **Reuse projected paths** | Reuse projected paths |
| Visibility | Track three marks | **Check the two lines** | Ambiguous when names repeat |
| Renames | Rebuild the area | **Keep the same IDs** | May break the comparison |

### Decision

**Adopt B.** Resolve one target ID on the same axes. Walk the two projected straight paths over their common x intervals. Split at each crossing, join contiguous spans of the same sign and paint behind the strokes once both sweeps settle. A missing or ambiguous target produces no fill.

### Why

The projected paths already incorporate gaps, axis transforms and direction. Solving for the zero of each segment pair’s difference locates the crossing even when the two lines sample different positions. The intersection belongs to the fill alone.

### Followups

None.

## D47 — Shade a signed line to zero

**Date** 2026-12-29 · **Context** dev at 5534322, D46 · **Status** decided

### Issue

A shortfall starts between samples. A fill that fades toward the axis floor can color positive values and place its strongest tint at zero.

### Investigation

At 5534322, `src/chart/plot_area/line.rs` lines 399–410 prepare the projected zero and the visible runs. The interval renderer splits at crossings, while `src/chart/plot_area/area.rs` lines 525–538 anchor the area gradient at the axis floor.

### Options

| | **A — Add a zero target** | B — General threshold bands | C — A synthetic zero series |
|---|---|---|---|
| Geometry | **Reuse the line's zero and crossing calculation** | Project arbitrary thresholds | Generate a second set of points |
| Compatibility | **Keep peer and area behavior** | Add a separate paint contract | Hide the extra legend entry and hits |

### Decision

**Adopt A.** Add `Line::fill_to_zero` alongside `fill_to`. Each side accepts an independent color or stays clear. The optional fade runs from transparent at zero to the authored opacity at the corresponding axis edge. Skip logarithmic value axes.

### Why

A shared axis scale keeps the tint consistent through gaps and across an actual-to-forecast boundary. The existing line path supplies the crossing positions and all interactive observations.

### Followups

None.

## D48 — Fade a line toward the lower plot edge

**Date** 2026-12-29 · **Context** dev at 5b457e7, D46–D47 · **Status** decided

### Issue

A compact trend can cross zero while its shading still needs to extend downward. A forecast may continue the same stroke with a dash pattern.

### Investigation

At 5b457e7, `src/chart/plot_area/interval.rs` lines 66–105 shade each signed span toward zero. The line already resolves its color in `src/chart/plot_area/line.rs` lines 518–523 and carries the projected path through missing values.

### Options

| | A — Add an area series | **B — Fade the line itself** | C — Reuse a zero fill |
|---|---|---|---|
| Domain | Anchors the value scale | **Keeps the line scale** | Keeps the line scale |
| Negative values | Requires a separate path | **Fade to the lower edge** | Fade upward toward zero |
| Labels and hover | Requires suppressing duplicates | **One set of observations** | One set of observations |

### Decision

**Adopt B.** Use `Line::set_fade_to_bottom` to shade continuous runs to the lower edge with the stroke's resolved ink. Share the opacity scale across the plot.

### Why

The projected paths already carry axis direction and missing values. The same preparation and rendering order serve each stroke, including a dashed forecast.

### Followups

None.

## D49 — Keep categories and units in Cartesian tooltips

**Date** 2026-12-29 · **Context** dev at b57cccf · **Status** decided

### Issue

The axis can scroll out of view or sit behind a disclosure. A reader following several traces needs one period and the unit of each reading.

### Investigation

The built-in box at `src/chart.rs` consumed each row separately. The scene already tracks the category labels, value axes and series visibility. A custom template owns its entire row.

### Options

| | **A — Shared defaults** | B — Opt in per chart | C — Provide custom overlays |
|---|---|---|---|
| Coverage | Every built-in line, area and bar tooltip | Configured charts | Selected applications |
| Number display | Series overrides fall back to their axis | Repeated settings | Each author resolves the scale |
| Existing templates | Preserved | Preserved | Must supply the entire display |

### Decision

**Adopt A.** Show the category once and the visible series in legend colors. Resolve each number through an optional series formatter, then the matching value axis and chart scale. Keep row templates and custom overlays authoritative.

### Why

A single display rule covers mouse and keyboard inspection without changing the data, the selection or the axis labels.

### Followups

None.

## D50 — Choose a solid or fading fill to the visible plot edge

**Date** 2026-12-29 · **Context** dev, D48 · **Status** decided

### Issue

A forecast can use a solid translucent fill or a gradient to the visible lower edge of a chart. Both need to follow a cropped domain and stop at gaps.

### Investigation

D48 prepared the projected path, stroke palette and shared opacity scale for a fade. In `src/chart/plot_area/interval.rs` the zero fill clips to the visible area while its fade remains anchored to numerical zero.

### Options

| | **A — Extend the lower-edge fill** | B — Add a numeric threshold | C — Move the area baseline |
|---|---|---|---|
| Domain changes | Follows the visible edge | Must revise the threshold | Changes existing charts |
| Missing values | Reuses the line runs | Requires new clipping cases | Uses area defaults |

### Decision

**Adopt A.** `set_fill_to_bottom` keeps the stroke’s color at constant opacity across the same area as `set_fade_to_bottom`. Each setter replaces the previous fill.

### Why

Independently colored strokes retain their own ink, gaps and labels. Zero and peer comparisons keep their original meaning.

### Followups

None.

## D51 — Keep a preferred label color on the surface beneath it

**Date** 2026-12-29 · **Context** dev, signed bar labels · **Status** decided

### Issue

A positive or negative value may have a meaningful text color. The label can sit on a bar, on its own fill, or outside on the plot. The caller cannot predict that surface or the final display theme.

### Investigation

`chart::point_ink` already preserves readable colors and solves the 4.5∶1 luminance threshold in linear light. Bars know the receiving surface after placement. A translucent bar also needs its plot background.

### Options

| | A — Resolve in the caller | **B — Opt in at color resolution** | C — Adjust all fixed colors |
|---|---|---|---|
| Surface | Guessed before layout | Final bar, label fill or plot | Final surface |
| Compatibility | Caller repeats drawing logic | Existing choices unchanged | Alters fixed overrides |

### Decision

**Adopt B.** `Color::readable` uses the existing solver with black and white endpoints. `ReadableSuccess` and `ReadableDanger` on bars use the same `Design::semantic_seed` as their signed fills. Adjusted ink rounds toward its legible side when converted to eight-bit channels.

### Why

Neutral endpoints preserve the ordering of color channels. The point keeps its preferred ink whenever it already meets the threshold, even on a translucent bar.

### Followups

None.

## D52 — Record the projected centers of geographic markers

**Date** 2026-12-29 · **Context** dev, chart recording · **Status** decided

### Issue

Distinct geographic locations can occupy the same pixel. A caller checking a static layout needs to distinguish this from duplicate source coordinates.

### Investigation

The chart already projects geographic markers through its active map plane, including custom extents and insets. The point picker and drawing code both consume `xy.markers`. Plot hits serve other charts and have existing index semantics.

### Options

| | A — Reproject in each caller | **B — Record the chart's marker geometry** |
|---|---|---|
| Coordinates | Requires scope, layout, inset and clip reconstruction | Includes the active projection and recording transform |
| Existing APIs | Callers duplicate chart state | Adds a read-only accessor and leaves plot hits unchanged |

### Decision

**Adopt B.** Expose each geographic marker's center and diameter in logical recording pixels. Skip hidden series and centers outside the map or recording clip.

### Why

The recording describes the rendered geometry. Each caller can choose a suitable test for crowded marks without access to source rows.

### Followups

None.

## D53 — Fit a gauge to its visible sweep

**Date** 2026-12-29 · **Context** dev, polar charts · **Status** decided

### Issue

A semicircle used only the upper half of the plot. Adjacent opaque gradient wedges showed through to the track at their joins.

### Investigation

At a02f731, `src/chart/plot_area/gauge.rs` lines 304–317 and 928–946 reserved a full circle for every sweep. Lines 843–877 painted adjacent wedges with independently antialiased edges.

### Options

| | **A — Fit the visible extent** | B — Move the pivot | C — Handle semicircles separately |
|---|---|---|---|
| Fit | Sizes any sweep and reserves text space | Centers an undersized dial | Only improves one angle |
| Complexity | One calculation for layout and drawing | Small offset | Adds a second geometry path |

### Decision

**Adopt A.** Use the sweep, ticks, needle and center labels to fit the dial. Bound overlap at opaque gradient joins to one logical pixel. Keep the endpoints and translucent blending unchanged.

### Why

A common geometry calculation keeps the shaped text and painted dial aligned without changing the public state. Full circles stay centered.

### Followups

None.

## D54 — Round the exposed ends of each bar stack

**Date** 2026-12-29 · **Context** dev, Cartesian charts · **Status** decided

### Issue

In alternating actual and forecast series, some columns rounded only at their base while adjacent ones rounded only at their top.

### Investigation

At a02f731, `src/chart/plot_area/bars.rs` lines 1058 and 1096 used series order for every category. Empty, zero and hidden marks could still suppress a visible corner.

### Options

| | **A — Find visible stack edges** | B — Flatten all bases | C — Reorder source data |
|---|---|---|---|
| Sparse or mixed signs | Finds both exposed ends | Leaves missing tips | Depends on category order |
| Scope | One pass over visible stack geometry | Changes unrelated bars | Each caller must reconstruct the chart |

### Decision

**Adopt A.** Use the final layout rectangles and current legend visibility. Round exposed edges while keeping interior joins and visible baselines square.

### Why

A common path for solid fills, hatches and overrides keeps their silhouettes consistent through animation and axis reversal.

### Followups

None.

## D55 — Fit gauge graduations and caption to the dial

**Date** 2026-12-29 · **Context** dev, polar charts · **Status** decided

### Issue

Automatic marks touched the rim and used one length. A semicircular dial's caption ended well above the base even when the arc had room for it.

### Investigation

At 2a8e81e, the gauge drew roughly five equal intervals for every radius, calculated their positions twice and spaced the caption from an estimated value height. A watch face uses a rhythm of long and short marks. The tick halo, arc and measured caption have to fit together.

### Options

| | **A — Fit the dial** | B — Fixed positions | C — Manual annotations |
|---|---|---|---|
| Readability | Adapts to available arc length | Crowds small gauges | Depends on each author |
| Control | Counts and gap adjustable independently | One density | Coordinates for every stroke |

### Decision

**Adopt A.** Fit outer marks with a proportional gap and choose automatic subdivisions by arc length. Keep authored major positions and allow an explicit minor count. Anchor measured captions to the base for semicircles without a needle.

### Why

Compact and wide dials use one layout and preserve their authored readings. A needle still needs the area around its pivot.

### Followups

None.

## D56 — Draw a square legend key from the bar it represents

**Date** 2026-12-29 · **Context** dev, series legends · **Status** decided

### Issue

Automatic bar keys had a two-pixel corner at every size. Hatching enlarged some keys, and the text sat lower than the mark.

### Investigation

At a509d0f the scene knows the source mark and the bar layout already stores its thickness. The independent legend has only the chart style. Shared legend signatures must remain independent of the chart viewport.

### Options

| | **A — Scale and cap** | B — Copy pixels | C — Fixed rounding |
|---|---|---|---|
| Wide bars | Keep the proportion | Exaggerate roundness | Ignore the bar |
| Pill bars | Keep a small square | Can become circles | Ignore the bar |

### Decision

**Adopt A.** Scale the value-end radius by the ratio of key side to bar thickness. Cap the result at a quarter of the side. A standalone legend applies the same cap to the style radius. Use one footprint for both solid and hatched bars. Center labels and values on that row.

### Why

The same series can share a legend across differently sized charts. The hatch, color and line style retain their meaning. Explicit legend entries keep their chosen symbols.

### Followups

None.

## D57 — Keep rounded bar keys legible at normal sizes

**Date** 2026-12-29 · **Context** dev, legend sizing · **Status** decided

### Issue

With 10px legend text, the software renderer drew an 8.5px bar key. Rounded bars could have square-looking keys.

### Investigation

At 73546d9, `src/chart/legend.rs` lines 87–103 scaled the corner by plotted thickness. A 40px bar with a 4px corner gave its 8.5px key a radius smaller than one pixel. A shared legend applied a different radius as it had no plot layout.

### Options

| | **A — Scale with text and clamp** | B — Scale with plot thickness | C — Fixed size |
|---|---|---|---|
| Default size | 12px | 8.5px | 14px |
| Rounded corner | Quarter of the side | Can fall below one pixel | Always the same |
| Shared legends | Consistent | May differ from chart | Consistent |

### Decision

**Adopt A**, superseding D56's radius calculation. Use 1.1 times the font size clamped to 12–16px for automatic bar keys. Square bars keep sharp corners. Give rounded bars a quarter-side corner radius. Measure, hit-test and clip hatches to the same key.

### Why

Hatching and rounded edges stay recognizable at ordinary sizes. One chart and a shared panel can render identical keys without inspecting a plot layout. Other marks and explicit legend entries retain their own dimensions.

### Followups

None.

## D58 — Track the nearest sample inside each continuous run

**Date** 2026-12-29 · **Context** dev, shared Cartesian guides · **Status** decided

### Issue

Moving across a weekly line chart made the shared guide vanish between weeks on a wide plot. The same values stayed reachable on a narrower plot.

### Investigation

At 5bd0772, `src/chart.rs` lines 735–742 rejected a sample beyond 30 logical pixels, leaving an unresponsive interval whenever neighboring samples were more than 60 pixels apart. A software-rendered line and area plot reproduced the miss at x=1.4 between samples 1 and 2. The chart already retains projected samples and explicit gaps in its layout state.

### Options

| | A — Fixed radius | B — Nearest sample anywhere | **C — Nearest within coverage** |
|---|---|---|---|
| Wide intervals | Dead zones | Covered | Covered |
| Gaps and padded domains | Can select nearby values | Bridges every gap | Stops at endpoints except for marker width |
| Cost | Scan samples | Scan samples | Scan samples with one previous x |

### Decision

**Adopt C.** Partition each finite run of visible line and area samples at the midpoints of their projected x coordinates. Ties favor the left sample. A missing observation breaks the run. Keep direct marker hits at endpoints and isolated samples. Preserve category bands and independent point picking.

### Why

The guide follows the same data across different display widths, without borrowing values from a different x coordinate or extending a series across empty space.

### Followups

None.

## D59 — Resolve callout leaders against the plot

**Date** 2026-12-29 · **Context** dev, annotation contrast · **Status** decided

### Issue

A white title on a blue badge had a white leader on a white chart. Only the dark appearance showed the connection to its observation.

### Investigation

In 409228b, `src/chart/plot_area/annotation.rs` lines 393–449 reused the title ink for the subject and connector. Recording a 108 × 20 px leader confirmed white on white. There is no separate connector or subject ink setting.

### Options

| | **A — Plot contrast fallback** | B — Independent ink fields | C — Inherit badge border |
|---|---|---|---|
| Authoring | Existing palette | Additional fields to discover | Existing palette |
| Visibility | Adapts to each plot | Requires a default | Translucent edge can disappear |

### Decision

**Adopt A.** Only for a filled note, adapt visible inherited subject and connector ink below 3:1 contrast using the point label resolver. Keep the original title, icon, border and background. Apply entrance animation after resolving contrast.

### Why

The subject and leader cross the plot. The label has its own surface. A readable stroke keeps its chosen color in either appearance.

### Followups

None.

## D60 — Share exact chart entries across linked views

**Date** 2026-12-29 · **Context** dev, linked chart highlights · **Status** decided

### Issue

A single table row can map to two grouped bars or to a donut slice. Hovering either view should identify the same row without changing the selected entry.

### Investigation

In 3726a2b, `src/chart/point.rs` lines 20–69 constrained peers to series zero and XY markers. Grouped bar guides also return neighboring readings over empty space. Clicks already resolve the exact bar rectangle and polar slice index.

### Options

| | A — Match the nearest category | **B — Reuse exact entry targets** | C — Add mark-specific callbacks |
|---|---|---|---|
| Identity | Ambiguous between bars | Same series and index as a click | Separate resolution per mark |
| Host integration | Requires fallback logic | Existing listener and single or grouped outlines | One event per mark type |

### Decision

**Adopt B.** Use the same bar and slice geometry for pointer events and clicks. Add `highlight_points` for multiple peers and keep `highlight_point` for single entries. Draw peers and the current selection in one pass. Waterfall steps use the same bar hit and outline paths with series zero in both orientations. Missing steps preserve their source index without publishing a hit.

### Why

A host can link by source row without duplicating chart geometry. A set of addresses preserves sparse indices, ignores duplicates and lets an empty hover leave the committed selection intact.

### Followups

None.

## D61 — Emphasize the category of a linked bar or waterfall step

**Date** 2026-12-29 · **Context** dev, linked chart highlights · **Status** decided

### Issue

A small grouped bar can be hard to find after hovering the corresponding table row. A zero change in a waterfall leaves no area to outline.

### Investigation

In fb97209, `src/chart/plot_area/bars.rs` line 25 outlined each rectangle, while `src/chart.rs` line 3651 projected categories only for the tooltip band. The projection already knows the position and width of a category in either orientation.

### Options

| | A — Heavier outline | **B — Emphasize category** | C — Fade unrelated marks |
|---|---|---|---|
| Small and zero values | Can hide the bar or disappear | A band and axis label stay visible | Zero steps remain hard to find |
| Comparison | Thick outlines change apparent extent | Preserves other marks and explicit styling | Reduces contrast across the plot |

### Decision

**Adopt B.** Project each visible linked category once. Accent the matching axis label while respecting explicit colors and weights. Keep individual outlines and mark zero steps at their true position. Preserve an authored tooltip band.

### Why

The projected category ties a related group together without changing the values. A missing or hidden mark produces no accent.

### Followups

None.

## D62 — Float built-in chart readings above host controls

**Date** 2026-12-29 · **Context** dev, hover composition · **Status** decided

### Issue

A dashboard footer can cover a tooltip near the lower edge of a chart. Compact cards need their full plot area and the source link must remain clickable.

### Investigation

In 91c7b23, `src/chart.rs` lines 2810–2840 painted built-in readings with the chart. Custom annotations already used the window overlay at line 2891. The default iced overlay handlers pass pointer events through to underlying widgets.

### Options

| | A — Reserve footer space | **B — Float and exclude** | C — Change paint order alone |
|---|---|---|---|
| Layout | Shortens the plot | Preserves plot dimensions | Preserves plot dimensions |
| Collision | No space for tall readings | Move within the window clear of controls | Can cover the source |

### Decision

**Adopt B.** An opt-in `tooltip_overlay(bottom)` keeps guides on the plot and paints the built-in reading in a draw-only overlay. The measured box stays near its anchor and can move beyond the chart to clear the excluded bottom strip. Custom annotation handlers retain precedence.

### Why

Host controls and chart marks retain their original hit areas. The same formatting and positioning logic serves the inline and floating readings.

### Followups

None.

## D63 — Align horizontal bar values in a measured column

**Date** 2026-12-29 · **Context** dev, horizontal bar labels · **Status** decided

### Issue

Signed bar labels at opposite ends of a plot are hard to scan together.

### Investigation

At 6cb148c, the bar renderer already shaped the formatted label for every point and measured outside insets. Labels at the tip of negative bars moved to the left, while positive labels moved to the right. The existing label rectangles also supplied hit targets.

### Options

| | **A — Add Column** | B — Move existing labels | C — Use a separate table |
|---|---|---|---|
| Alignment | One measured edge across signs | Changes signed tip semantics | Independent row layout |
| Existing charts | Unchanged | Different labels on reopen | Requires another view |

### Decision

**Adopt A.** A single series or a group of horizontal bars can share a right-aligned column. Reserve the widest visible formatted label with its padding and gap. Retain at least that much space for the plot. Omit the column when there is insufficient width or when occupied rows would collide, and expose that condition through the recording.

### Why

Formatting, hit targets, and painting use the same measured geometry. Stacked and overlaid series lack a separate row per bar. A per-segment label cannot supply a row total.

### Followups

None.

## D64 — Keep crowded strip statistics close to their tick

**Date** 2026-12-29 · **Context** [Regression test](../src/record/tests/category.rs)

### Issue

Ten equal observations at a scale endpoint blocked every candidate for a median label. The reading still had free space next to a tick end.

| | **A — Search around each tip** | B — Add leader lines | C — Omit the caption |
|---|---|---|---|
| Placement | Local, bounded and checked against ink | Distant positions, extra collision rules | Leaves the statistic implicit |
| Existing charts | Preserves successful placements | New visible marks | No change |

### Decision

**Adopt A.** Try offsets inside the same category and one short side extension after the existing probes fail. Drop the caption if these positions also collide. Keep the original hit targets and the tick.

### Why

The label must remain visibly attached to its statistic without covering observations.

## D65 — Select a final point together with both extrema

**Date** 2026-12-29 · **Context** [Line selector](../src/chart/plot_area/line.rs) · **Status** decided

### Issue

The endpoint can carry a different reading from the peak and trough. A series could label either the last point or the extrema.

### Investigation

The selector reads finite points in source order. An endpoint may also be an extremum. A missing endpoint should stay missing.

### Options

| | **A — One combined choice** | B — General set of selectors | C — Individual annotations |
|---|---|---|---|
| Authorship | One label or marker choice | More combinations and validation | Each point needs a target |
| Duplicate points | One pass by source index | Needs a union rule | Needs coordination across annotations |

### Decision

**Adopt A.** Select the first minimum, the first maximum and the final point, once per index. Keep existing defaults.

### Why

Labels and explicit marker outlines use the same selection. Area labels use original series values, including in a stack.

### Followups

None.

## D66 — Explain several fills on one bar series

**Date** 2026-12-29 · **Context** [Bar series](../src/data/mark/bar/series.rs) · **Status** decided

### Issue

One series can have several meaningful colors. Its name identifies the measure but cannot explain both gains and declines.

### Investigation

At 9933694, [bar entries](../src/data/mark.rs) map one name to one swatch. The [legend](../src/chart/legend.rs) uses the entry position to find an automatic color and the entry name to toggle a series. Adding extra names alone would shift other colors and create false toggles.

### Options

| | **A — Named fill keys on a series** | B — One series per color | C — Separate static key |
|---|---|---|---|
| Data | Original values and series | Repartition points and interactions | Original values |
| Rendering | Share placement, palette and hatch | Changes bar layout | Duplicate styling and layout |
| Interaction | Only real series toggle | Toggles individual subsets | Requires separate wiring |

### Decision

**Adopt A.** Accept ordered names and resolved colors. The keys explain a series without changing its identity. Keep palette slots and hit targets tied to real series.

### Why

The same key works inside and outside the plot. Its labels remain available when a filter removes every mark of one color.

### Followups

None.

## D67 — Project an annotation onto one axis edge

**Date** 2026-12-29 · **Context** [Annotation placement](../src/chart/plot_area/annotation.rs) · **Status** decided

### Issue

A badge near a data point can be hard to associate with a category label across a dense plot.

### Investigation

At `6e559ae`, [annotation targets](../src/chart/plot_area/annotation.rs#L340) resolve the point after mark layout. A crosshair spans both dimensions. An independent rule needs a second coordinate and spans the entire plot.

### Options

| | **A — Guide on the subject** | B — Separate rule | C — Crosshair |
|---|---|---|---|
| Target | Existing resolved point | Second coordinate to maintain | Existing point |
| Extent | Point to one edge | Entire dimension | Both dimensions |

### Decision

**Adopt A.** Use the existing axis orientation to choose the edge. Draw a dashed guide in the subject ink independently of the note connector.

### Why

The anchor moves with the rendered datum while the edge stays fixed. Missing and clipped anchors share the annotation’s visibility.

### Followups

None.

## D68 — Let a reference line explain itself in the legend

**Date** 2026-12-29 · **Context** [Rule](../src/data/mark/rule.rs) · **Status** decided

### Issue

Putting a threshold caption inside a dense plot can compete with data labels. A separate series to represent that threshold would introduce another data binding and another toggle.

### Investigation

At `0502d86`, [rule marks](../src/data/mark.rs#L225) have no legend entry. [Display-only keys](../src/chart/scene.rs#L52) can already explain marks without palette slots or interactive hit targets.

### Options

| | **A — A legend label on the rule** | B — Synthetic series | C — Inline only |
|---|---|---|---|
| Stroke | Inherit color and dash | Duplicate style | Existing stroke |
| Interaction | Display only | Additional toggle | No key |
| Space | Existing legend flow | Existing legend flow | Plot area |

### Decision

**Adopt A.** Keep inline labels independent and opt into a legend key with the formatted text.

### Why

The rule continues to own its coordinate and style. Callers can update the text when the bound value changes. Other series keep their palette positions and interaction targets.

### Followups

None.

## D69 — Keep names and formatted values separate in chart readings

**Date** 2026-12-30 · **Context** [Chart tooltip](../src/chart/tooltip/card.rs) · **Status** decided

### Issue

A shared hover needs comparable values and the same thresholds as the underlying plot. Names and number formats can both contain punctuation.

### Investigation

At `51a135f`, [the scene](../src/chart/scene.rs) combined names and values into strings. The renderer estimated width from byte counts. Labeled rules already had coordinates and a resolved stroke in the plot.

### Options

| | A — Inline text | **B — Measured rows** | C — Per-chart layouts |
|---|---|---|---|
| Alignment | Variable value starts | Common right edge | Depends on chart |
| Narrow space | Truncates content | Wraps names, then stacks | Repeated fit logic |
| Authoring | Existing templates | Existing templates and value formats | Separate controls |

### Decision

**Adopt B.** Keep custom templates intact. For default readings, carry the formatted value separately and append visible labeled references after the data rows.

### Why

The renderer can measure text in the chosen typeface and keep values together. Reference rows reuse the chart's axis, color and displayed amount without affecting hover targets or data bindings.

### Followups

None.

## D70 — Resolve chart surface ink at paint time

**Date** 2026-12-30 · **Context** [Color resolution](../src/color.rs) · **Status** decided

### Issue

A hollow marker filled with the document’s paper color showed a white center on a dark chart. The same problem affected a contrasting outline.

### Investigation

At `a0efbc2`, [lines](../src/chart/plot_area/line.rs#L964), [points](../src/chart/plot_area/xy.rs#L381) and [legend keys](../src/chart/legend/key.rs#L93) passed the surface to the same resolver. A fixed color retained its original value, and a themed pair could approximate only two surfaces.

### Options

| | A — Supply a themed pair | **B — Resolve the current surface** |
|---|---|---|
| Authoring | Provide two colors | Choose one role |
| Custom card fills | Need separate overrides | Use the same surface as the chart |
| Cost | Existing API | One color variant |

### Decision

**Adopt B.** Resolve `Color::Surface` using the supplied background. In a seed-only context use the seed background. Preserve explicit colors and defaults.

### Why

The same marker definition follows its plot across appearances and in the legend. An explicit white fill stays white.

### Followups

None.

## D71 — Let designs style primary tick labels independently

**Date** 2026-12-30 · **Context** [Axis guides](../src/chart/guide.rs) · **Status** decided

### Issue

Authors wanting the same tick labels on several plots had to edit individual axes. Changing the shared axis style affected titles and category subtitles too.

### Investigation

At `2d51eb8`, [guide layout](../src/chart/guide.rs#L1417) and [title layout](../src/chart/guide.rs#L1484) both used `axis_text`. [Secondary lines](../src/chart/guide/subtitle.rs#L18) used the resolved tick font and size. Lines, ticks and summaries already had distinct ink paths.

### Options

| | A — Change shared axis defaults | **B — Add tick label defaults** |
|---|---|---|
| Scope | Also changes titles and subtitles | Only the primary tick labels |
| Cost | Existing hooks | Two default methods on Design |
| Existing plots | Must restore unrelated styles | Inherit their current readings |

### Decision

**Adopt B.** Resolve tick label text and color from the design during guide layout and drawing. Explicit axis choices retain precedence. Category subtitles use their existing axis style.

### Why

The chart measures the actual tick labels before allocating space. Authors can change typography once without changing the axis rules or other text.

### Followups

None.

## D72 — Style markers at visible line labels

**Date** 2026-12-30 · **Context** [Line markers](../src/data/mark/line.rs) · **Status** decided

### Issue

A line with hollow markers at every observation also needs solid, outlined markers at its labeled extrema. Three compact chart comparisons favored that distinction.

### Investigation

At `01e5a9d`, setting [ordinary markers](../src/data/mark/line.rs#L368) disabled inferred label anchors. The [placement pass](../src/chart/plot_area/line.rs#L229) already keeps the source indices of visible labels. Formatting can blank a label and clipping can drop it, so selecting extrema alone cannot identify every anchor.

### Options

| | A — Boolean accent | **B — Typed marker override** | C — Another series |
|---|---|---|---|
| Appearance | One preset | Existing shape, fill and stroke controls | Full series options |
| Placement | Follows visible labels | Follows visible labels and marker selection | Needs coordination across series |
| Data | Same series | Same series | Repeats bindings and legend handling |

### Decision

**Adopt B.** Resolve `Line::label_markers` during layout. Use the existing marker selection on the original samples and retain only points with a placed label. Each of those points gets one marker. Clearing the override restores ordinary styling or automatic inference.

### Why

This keeps label selection and marker sizing together. The [recording test](../src/record/tests/endpoints.rs#L205) checks blank and clipped labels, a selected endpoint, clearance and clearing the override.

### Followups

None.

## D73 — Fit horizontal tick labels by their alignment

**Date** 2026-12-30 · **Context** [Horizontal axis layout](../src/chart/guide.rs#L1852) · **Status** decided

### Issue

Left-aligned horizontal tick labels can run past the right edge. Right-aligned labels can run past the left edge.

### Investigation

At `6fd5763`, a [340 px chart](../src/record/tests/plot.rs#L29) recorded a glyph at x = 347.48 for the final left-aligned label. The guide reserved half the label width on each side even when the whole label extended from the tick in one direction.

### Options

| | A — Extra chart padding | **B — Use the measured overhang** | C — Force centered labels |
|---|---|---|---|
| Outer edges | Depends on the font and label length | Follows the selected alignment | Fits existing centered placement |
| Effect on authors | Needs manual adjustment | Keeps the chosen anchor | Loses left and right anchors |

### Decision

**Adopt B.** Reserve the measured outer width where a label extends away from its tick. Keep the existing space credit for ticks inside the plot and the existing measurement for rotated labels.

### Why

The guide already locates the outer ticks after reversal. Its measured widths include category subtitles. The same calculation covers both directions, while centered labels keep the default half-width allowance.

### Followups

None.

## D74 — Select a single low or high for labels and markers

**Date** 2026-12-30 · **Context** [Point selection](../src/chart/plot_area/line.rs#L1112) · **Status** decided

### Issue

Highlighting a series low also labeled the peak, even when an unrelated annotation already occupied that space. Picking a fixed week or value breaks as soon as the low moves.

### Investigation

At `0c77dc2`, [selected](../src/chart/plot_area/line.rs#L1112) tracked both source indices for `MinMaxFirst`. Markers already used the same selection through [marker_selection](../src/chart/plot_area/line.rs#L971).

### Options

| | A — Filter in the caller | **B — Select one existing index** |
|---|---|---|
| Data changes | Recompute extrema and ties in every caller | Use the existing scan |
| Marker alignment | Requires separate coordination | Labels and markers share the selection |

### Decision

**Adopt B.** `MinOnly` and `MaxOnly` select the first occurrence of the requested extreme in source order among points with finite coordinates.

### Why

This preserves the tie rule of `MinMaxFirst` and follows the data across gaps, axis reversals and changes in sign. Existing defaults stay intact.

### Followups

None.

## D75 — Size text on an anchored chart callout

**Date** 2026-12-31 · **Context** D148/279/280/302/504/1108/1206–07, Hyozu b078f97. [Question](../../eval-logs/decks-1231/annotation-question.md). Oracle note_scale_a B 0.93, note_scale_b B 0.94, note_scale_c B 0.93. **Status** active

### Issue

In the [pine draft](../../eval-logs/decks-1231/frames/pine-opus-live/011-1-729049fa48be.png) 12 px callout titles sit beside 22 px axes. The [delivered labels](../../eval-logs/decks-1231/pine-opus-live/render/800/deck-1-slide-2.png) are separate textboxes. The author warns that labels stay put as leaders move. Iris independently lost anchored lettering in a similar repair.

| | A — Inherit data-label size | **B — One size per callout** | C — Chart-wide setting |
|---|---|---|---|
| Readability | The deck default is 12 px | **Choose exact type for each purpose** | Uniform adjustment |
| Existing work | Other hosts can reflow | **Omission preserves bytes and appearance** | Needs new precedence |

### Decision

**Adopt B.** Add one optional validated positive finite size_pt in points to a callout. Convert once before shaping. Set the title including live amount and the note to this size. Keep the title bold. Omission or reset restores exactly 12/11 logical pixels. Keep the design face, independent icons, geometry, guides and offsets. Never infer size from the axes, screen or export scale.

Veere D1239 owns point conversion and persistence. Hyozu owns the resolved logical sizes, placement and connector measurements. Check scatter and category fit without silently shrinking. Report proven overflow or an obscured anchor with an action. Preserve earlier fit behavior on omission.

### Why

The reviewers independently identified the same constant in Hyozu. Two traced both dashboard fit paths. One emphasized keeping implicit sizing stable across hosts. None found an editable inherited title size. Prefer per-callout edits until repeated bulk changes dominate. [Keynote](https://support.apple.com/en-asia/guide/keynote/tance6106262/mac) offers type controls from chart labels and [think-cell](https://www.think-cell.com/en/resources/manual/textlabels) documents how detached text bypasses placement.

Compare 1280 and 800 reopenings, 2× output, source movement, keyed live values, controller and tool equality, undo, reset, malformed inputs, compact dashboard fit and old file stability.

## D76 — Exact readings beneath a measured chart

**Date** 2026-12-31 · **Context** Veere D1241 and D148/151/273/279/280/302/324/325/327/829/1089/1181/1198/1233–35/1239 and Hyozu D67/75. [Docket](../../eval-logs/decks-1231/rows-question.md). Oracle axis_one A 0.89, axis_two A 0.90, axis_three A 0.91. **Status** active

### Issue

[Detached values](../../eval-logs/decks-1231/source-change/canopy-opus-live-reflow-narrow/after/800/deck-1-slide-2.png) stay put when the chart shrinks. The [second-axis repair](../../eval-logs/decks-1231/source-change/pine-astra-align-reflow-square/after/800/deck-1-slide-2.png) displays a lead near the wrong visit, with no finding. A real author independently tried axis/x/data_rows. Both blinded Opus readers preferred coordinated symbols and exact comparisons in the independent version. Both examples use one measured line layer and the same data.

| | **A — Horizontal guide rows** | B — Scales across objects | C — Outside callouts |
|---|---|---|---|
| Author | **One field per row** | Arbitrary figures and intervals | Individual emphasis |
| Layout | **One mapping and measured gutter** | Layout across objects | Independent placement |

### Decision

**Adopt A.** Start with a single measured line layer on a bottom linear axis, single panel. Bind an ordered group to its layer ID and expose axis/<id>/data_rows. Store it on the Spec so replacement axes do not silently erase it. Use stable row IDs and named chart fields, including the X values themselves. Support optional heading, number format, size in points, weight and linked ink. Plain theme text by default. No rows means unchanged bytes and appearance. Preserve and explain dormant settings on incompatible switches. Row membership never determines automatic Y membership. Keep D1234–35. Use listed series where extra supporting columns must stay out of the plot.

Read typed cells and source formats from the actual filtered, sorted frame rows of finite plotted pairs. One entry per observation across series. No inference of leaders. Keep blanks empty, refuse ambiguity, never connect by ordinal tick index or rounded values. If different visible observations share an X, diagnose and withhold the group. Keep the line. No changes to authored tick intervals, data, geometry or type.

Hyozu reserves heading width, endpoint overhang and row height outside the plot between tick labels and title, using shaped text and the final projection. Measure density at actual sizes. Withhold an unreadable group together with an actionable diagnostic in available checks. Do not shrink, displace or silently discard readings. Share editable operations and disclosure between people and Chat. Include cold reopen, history, stale edit, bound ink and old document tests.

### Why

All three reviewers found repeated per-observation values the most direct need. One proposed a broader multi-layer case, another proposed series-keyed symbols. Establish identity and fit on one layer first. Interval comparisons and keyed decoration deserve independent evidence. [think-cell](https://www.think-cell.com/en/resources/manual/charts-with-data-tables) lets authors move a series between plot and table. [Vega-Lite](https://vega.github.io/vega-lite/docs/resolve.html) distinguishes shared and independent scales. Sharing a numeric scale does not establish shared observations.

Check alignment within one logical pixel for every shown value in the 1080×275 and square cases, at 1280, 800 and 2×, after X changes, ties, sorting, growth, gaps and duplicates. No unreported collisions or wrong pairings. Compare fresh authors on other data with the separate table for reading accuracy, presentation preference, success, time and tokens. Revisit B for independent panels and ranges and C for sparse comments.

## D77 — Select bar labels before measuring

**Date** 2026-12-31 · **Context** D74 and Veere D1246. Oracle subset_a C 0.93, subset_b C 0.94, subset_c C 0.94. **Status** active

### Issue

The same series lost all selected labels on a switch to columns. At mark level every label could appear. A zero added to keep a stack complete could take the minimum from a real observation.

| | A — Report the restriction | B — Filter outside Hyozu | **C — Share selection** |
|---|---|---|---|
| Rendering | No selective bar labels | Still needs per-slot visibility | **One endpoint and tie rule before shaping** |
| Input | No change | Positions alone | Exclude slots missing from the source |

### Decision

**Adopt C.** Use the same source-order selector on line points and individual signed bar segments, before formatting. Callers can exclude positions introduced by forced zero fill. Keep real zeroes, ties and original slots independent of orientation and stacking. Clear stale paragraphs on refresh. Suppressed labels contribute no hit target, obstacle, inset or column width.

### Why

All three reviewers identified the need to distinguish synthetic zeroes and retain stable indices. The recorded scene checks reversed stacks on both axes, extrema, endpoints, column picks, rules and reused state. Revisit filtering outside the renderer if it ever requires duplicating the series.

## D78 — Let a bar show the reading for its observation

**Date** 2026-12-31 · **Context** D77 and Veere D1248. Oracle independent_one A 0.92, independent_two A 0.92, independent_three A 0.93. **Status** active

### Issue

Two equal bars can have different labels. A formatter receiving only the amount cannot distinguish them.

| | **A — Text by slot** | B — Separate layer | C — Format the amount |
|---|---|---|---|
| Alignment | **Reuses selection and placement** | Another layout pass | Ambiguous for repeated amounts |
| Cost | One optional buffer | New geometry and hit tests | No API change |

### Decision

**Adopt A.** Accept optional comparable text by original bar slot, independent of the amount formatter. Retain the original numeric amount for geometry, selection and hover. An absent or empty slot with this source skips that label and hit. Avoid clipping adjacent segments on stacks. Preserve old behavior without this option.

### Why

All three traced the need to carry paired values into the same layout. Verify refresh and equality, repeated amounts, missing slots, stack fit and hits. Revisit B for multiple simultaneous readings on a mark.

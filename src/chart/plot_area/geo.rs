//! Chart-level geo projection plane: caches projected polygons for
//! all geo-aware marks. Constructed once per layout pass; reprojection
//! short-circuits on `Arc::ptr_eq` + `prev_size` + `prev_scope` +
//! `prev_projection`.
//!
//! Per-mark consumers (Choropleth, geo-Xy) read the cached polygons
//! and point projections via [`Plane::project_polygon`] and
//! [`Plane::project_point`].

use std::sync::Arc;

use crate::core::{Point, Rectangle};
use crate::feature;
use crate::geo::{GeoData, MapScope, Projection, ProjectionKind, Tiles};

/// Caches the per-frame projection state for geo-aware marks. One
/// instance lives on [`super::State::geo_plane`] when a geo mark is
/// present; `ensure` reprojects only when an input has changed.
pub struct Plane {
    /// Local-pixel bounds the projection was fitted into.
    pub bounds: Rectangle,
    /// The active geo dataset, if any. `None` produces an empty plane.
    pub geo: Option<Arc<GeoData>>,
    /// The active scope (filters features and supplies the fit bounds).
    pub scope: MapScope,
    /// The active projection algorithm.
    pub projection: ProjectionKind,
    /// Filtered features projected to pixel-space rings.
    /// `[feature_idx][ring_idx][point_idx] -> (x, y)`.
    pub projected_polygons: Vec<Vec<Vec<(f32, f32)>>>,
    /// Feature ids aligned 1:1 with [`Self::projected_polygons`].
    pub filtered_ids: Vec<feature::Id>,
    /// Axis-aligned `(min_x, min_y, max_x, max_y)` bounding box per
    /// filtered feature, aligned 1:1 with [`Self::projected_polygons`].
    pub feature_bboxes: Vec<(f32, f32, f32, f32)>,
    /// Cached fitted projection used by [`Self::project_point`]. `None`
    /// when [`Self::geo`] is `None`.
    pub(super) fitted: Option<Projection>,
    pub(super) tiles: Option<Tiles>,
    prev_size: (f32, f32),
    prev_geo: Option<Arc<GeoData>>,
    prev_scope: MapScope,
    prev_projection: ProjectionKind,
}

impl Plane {
    /// Empty plane: no geo, no projected polygons. The first
    /// [`Self::ensure`] call populates everything.
    pub fn new() -> Self {
        Self {
            bounds: Rectangle {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            geo: None,
            scope: MapScope::World,
            projection: ProjectionKind::default(),
            projected_polygons: Vec::new(),
            filtered_ids: Vec::new(),
            feature_bboxes: Vec::new(),
            fitted: None,
            tiles: None,
            prev_size: (0.0, 0.0),
            prev_geo: None,
            prev_scope: MapScope::World,
            prev_projection: ProjectionKind::default(),
        }
    }

    /// Reproject when any of `(bounds.size, geo, scope, projection)`
    /// changed; otherwise short-circuit. Geo equality is `Arc::ptr_eq`
    /// — caller is responsible for bumping the `Arc` only when the
    /// payload actually changes.
    pub fn ensure(
        &mut self,
        bounds: Rectangle,
        geo: &Option<Arc<GeoData>>,
        scope: MapScope,
        projection: ProjectionKind,
    ) {
        self.ensure_layout(bounds, geo, scope, projection, None);
    }

    pub(super) fn ensure_layout(
        &mut self,
        bounds: Rectangle,
        geo: &Option<Arc<GeoData>>,
        scope: MapScope,
        projection: ProjectionKind,
        tiles: Option<&Tiles>,
    ) {
        let current_size = (bounds.width, bounds.height);
        let geo_same = match (&self.prev_geo, geo) {
            (Some(prev), Some(cur)) => Arc::ptr_eq(prev, cur),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        let clean = geo_same
            && self.tiles.as_ref() == tiles
            && self.prev_size == current_size
            && self.prev_scope == scope
            && self.prev_projection == projection;
        if clean {
            self.bounds = bounds;
            return;
        }

        self.tiles = tiles.cloned();
        self.prev_size = current_size;
        self.prev_geo = geo.clone();
        self.prev_scope = scope;
        self.prev_projection = projection;

        self.bounds = bounds;
        self.geo = geo.clone();
        self.scope = scope;
        self.projection = projection;

        let Some(data) = geo else {
            self.projected_polygons.clear();
            self.filtered_ids.clear();
            self.feature_bboxes.clear();
            self.fitted = None;
            return;
        };
        if let Some(grid) = tiles {
            self.fitted = None;
            (self.filtered_ids, self.projected_polygons) = grid
                .layout(data, bounds.size())
                .map(|(id, outline)| (id, vec![outline]))
                .unzip();
        } else {
            let fitted = Projection::new(projection).fit_scope(bounds.width, bounds.height, scope);
            (self.filtered_ids, self.projected_polygons) = data
                .features
                .iter()
                .filter_map(|feature| {
                    let mut rings = scope.rings(feature).into_owned();
                    if rings.is_empty() {
                        return None;
                    }
                    for (lon, lat) in rings.iter_mut().flatten() {
                        (*lon, *lat) = fitted.project(*lon, *lat);
                    }
                    Some((feature.id.clone(), rings))
                })
                .unzip();
            self.fitted = Some(fitted);
        }
        self.feature_bboxes = self
            .projected_polygons
            .iter()
            .map(|rings| {
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for ring in rings {
                    for &(x, y) in ring {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
                (min_x, min_y, max_x, max_y)
            })
            .collect();
    }

    /// Returns the projected rings for `feat_idx`, or `None` when the
    /// index is out of range.
    pub fn project_polygon(&self, feat_idx: usize) -> Option<&[Vec<(f32, f32)>]> {
        self.projected_polygons.get(feat_idx).map(|v| v.as_slice())
    }

    /// Projects a single `(lon, lat)` through the cached fitted
    /// projection. Returns plane-local `(0, 0)` when no geo is loaded
    /// — call sites that opt into geo coordinates are expected to
    /// gate on `state.geo_plane.is_some()` so the no-geo fallback
    /// only fires on a misconfiguration.
    pub fn project_point(&self, lon: f32, lat: f32) -> Point {
        match &self.fitted {
            Some(p) => {
                let (x, y) = p.project(lon, lat);
                Point::new(x, y)
            }
            None => Point::ORIGIN,
        }
    }
}

impl Default for Plane {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns the index of the topmost feature whose projected polygon
/// contains `point`, or `None` if no feature does.
///
/// Two-stage test: bbox prefilter against
/// [`Plane::feature_bboxes`], then even-odd ray-cast point-in-polygon
/// across each ring of the surviving features (so polygons with holes
/// are handled — a point inside the outer ring but inside a hole ring
/// has even crossings and reads as outside).
///
/// "Topmost" means the *last* matching feature in
/// [`Plane::projected_polygons`], matching draw order.
pub fn hit_test(plane: &Plane, point: Point) -> Option<usize> {
    let (px, py) = (point.x, point.y);
    let mut hit: Option<usize> = None;

    for (idx, &(min_x, min_y, max_x, max_y)) in plane.feature_bboxes.iter().enumerate() {
        if px < min_x || px > max_x || py < min_y || py > max_y {
            continue;
        }
        let rings = &plane.projected_polygons[idx];
        let mut inside = false;
        for ring in rings {
            if ring_contains(ring, px, py) {
                inside = !inside;
            }
        }
        if inside {
            hit = Some(idx);
        }
    }

    hit
}

/// Even-odd ray cast: counts edge crossings of a horizontal ray cast
/// to the right from `(px, py)`. Caller xors the result across all
/// rings of a feature to handle holes.
fn ring_contains(ring: &[(f32, f32)], px: f32, py: f32) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[j];
        let crosses = (yi > py) != (yj > py) && {
            let t = (py - yi) / (yj - yi);
            let x_cross = xi + t * (xj - xi);
            px < x_cross
        };
        if crosses {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(width: f32, height: f32) -> Rectangle {
        Rectangle {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    }

    #[test]
    fn date_line_crops_reproject_land_and_hits_on_the_same_seam_as_points() {
        use crate::geo::{GeoBounds, GeoFeature};

        let box_at = |id: &str, west, east| GeoFeature {
            id: id.into(),
            name: id.into(),
            polygons: vec![vec![(west, -19.), (east, -19.), (east, -17.), (west, -17.)]],
            properties: Default::default(),
        };
        let atlas = Arc::new(GeoData::new(vec![
            box_at("island", -173., -171.),
            box_at("strait", 179., -179.),
            box_at("opposite", -5., 5.),
        ]));
        let data = Some(atlas.clone());
        let mut plane = Plane::new();
        let kind = ProjectionKind::NaturalEarth;
        for view in [rect(300., 440.), rect(620., 250.)] {
            for west in [164., -196.] {
                let scope = MapScope::Custom(GeoBounds::new(west, -40., west + 26., -8.));
                plane.ensure(view, &data, scope, kind);
                assert_eq!(atlas.filter_by_scope(scope).len(), 2);
                assert_eq!(plane.filtered_ids.len(), 2);
                for (index, lon) in [188., 180.].into_iter().enumerate() {
                    let point = plane.project_point(lon, -18.);
                    assert!(view.contains(point));
                    assert_eq!(point, plane.project_point(lon - 360., -18.));
                    assert_eq!(hit_test(&plane, point), Some(index));
                }
            }
            plane.ensure(view, &data, MapScope::World, kind);
            assert_eq!(plane.projected_polygons[1].len(), 2);
            assert_eq!(plane.project_point(188., -18.), plane.project_point(-172., -18.));
            for lon in [179.5, -179.5] {
                assert_eq!(hit_test(&plane, plane.project_point(lon, -18.)), Some(1));
            }
            assert_eq!(hit_test(&plane, plane.project_point(0., -18.)), Some(2));
        }
    }

    #[test]
    fn us_insets_align_polygons_hit_targets_and_points_only_for_the_preset() {
        let feature = |id: &str, x: f32, y: f32| crate::geo::GeoFeature {
            id: id.into(),
            name: id.into(),
            polygons: vec![vec![(x - 0.1, y - 0.1), (x + 0.1, y - 0.1), (x, y + 0.1)]],
            properties: Default::default(),
        };
        let cities = [("CA", -118.24, 34.05), ("AK", -149.90, 61.22), ("HI", -157.86, 21.31)];
        let mut features: Vec<_> = cities.map(|(id, x, y)| feature(id, x, y)).into();
        features.push(feature("GB", 0., 51.));
        let data = Some(Arc::new(GeoData::new(features)));
        let mut plane = Plane::new();
        let scope = MapScope::UnitedStates;
        for kind in [
            ProjectionKind::Mercator,
            ProjectionKind::Equirectangular,
            ProjectionKind::EqualArea,
            ProjectionKind::NaturalEarth,
        ] {
            for view in [rect(480., 220.), rect(250., 320.)] {
                plane.ensure(view, &data, scope, kind);
                assert_eq!(plane.filtered_ids.len(), 3);
                for (index, (id, lon, lat)) in cities.into_iter().enumerate() {
                    let point = plane.project_point(lon, lat);
                    assert!(view.contains(point), "{kind:?} {id} {point:?}");
                    assert_eq!(hit_test(&plane, point), Some(index));
                    assert_eq!(plane.filtered_ids[index].as_str(), id);
                }
                let mainland = plane.project_point(-118.24, 34.05);
                assert!(mainland.y < plane.project_point(-149.90, 61.22).y);
                assert!(plane.project_point(-149.90, 61.22).x < plane.project_point(-157.86, 21.31).x);

                plane.ensure(view, &data, MapScope::Custom(scope.bounds()), kind);
                assert_eq!(plane.filtered_ids.len(), 1);
                assert_eq!(plane.project_point(-118.24, 34.05), mainland);
            }
        }
    }

    #[test]
    fn tiles_resize_and_hit_by_original_id_then_return_to_geography() {
        let data = Some(Arc::new(GeoData::new(
            ["AK", "RI", "CA"]
                .map(|id| crate::geo::GeoFeature {
                    id: id.into(),
                    name: id.to_owned(),
                    polygons: vec![vec![(-120., 35.), (-119., 35.), (-120., 34.)]],
                    properties: Default::default(),
                })
                .into(),
        )));
        let mut plane = Plane::new();
        let scope = MapScope::UnitedStates;
        let kind = ProjectionKind::Mercator;
        for view in [rect(240., 300.), rect(600., 200.)] {
            plane.ensure_layout(view, &data, scope, kind, Some(&Tiles::us_states()));
            assert_eq!(plane.filtered_ids.len(), 3);
            let pitch = (view.width / 11.).min(view.height / 8.);
            let left = (view.width - 11. * pitch) / 2.;
            let top = (view.height - 8. * pitch) / 2.;
            for (id, x, y) in [("AK", 0., 0.), ("RI", 10., 2.), ("CA", 0., 4.)] {
                let point = Point::new(left + (x + 0.5) * pitch, top + (y + 0.5) * pitch);
                let index = hit_test(&plane, point).expect("tile");
                assert_eq!(plane.filtered_ids[index].as_str(), id);
            }
            assert_eq!(hit_test(&plane, Point::new(left + pitch, top + pitch / 2.)), None);
            plane.ensure(view, &data, scope, kind);
            assert_eq!(plane.projected_polygons[0][0].len(), 3);
        }
    }

    #[test]
    fn rounded_tiles_exclude_cut_corners_and_fit_even_oversized_radii() {
        let atlas = Some(Arc::new(GeoData::new(vec![crate::geo::GeoFeature {
            id: "AK".into(),
            name: "Alaska".into(),
            polygons: Vec::new(),
            properties: Default::default(),
        }])));
        let mut plane = Plane::new();
        let mut layout = |tiles: Tiles| {
            // A 100 px pitch leaves a 92 px Alaska tile beginning at (4, 4).
            plane.ensure_layout(
                rect(1100., 800.),
                &atlas,
                MapScope::UnitedStates,
                ProjectionKind::Mercator,
                Some(&tiles),
            );
            assert_eq!(hit_test(&plane, Point::new(50., 50.)), Some(0));
            [4.5, 6., 16., 18.].map(|p| hit_test(&plane, Point::new(p, p)).is_some())
        };
        let states = Tiles::us_states();
        assert_eq!(layout(states.clone()), [false, true, true, true]);
        assert_eq!(layout(states.clone().radius(0.)), [true; 4]);
        assert_eq!(layout(states.clone().radius(46.)), [false, false, false, true]);
        assert_eq!(layout(states.radius(100.)), [false, false, false, true]);
    }

    #[test]
    fn new_starts_empty() {
        let plane = Plane::new();
        assert!(plane.geo.is_none());
        assert!(plane.projected_polygons.is_empty());
        assert!(plane.filtered_ids.is_empty());
        assert!(plane.feature_bboxes.is_empty());
        assert_eq!(plane.scope, MapScope::World);
        assert_eq!(plane.projection, ProjectionKind::default());
    }

    #[test]
    fn ensure_with_no_geo_leaves_polygons_empty() {
        let mut plane = Plane::new();
        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::Mercator);
        assert!(plane.projected_polygons.is_empty());
        assert!(plane.filtered_ids.is_empty());
        assert_eq!(plane.bounds.width, 800.0);
        assert_eq!(plane.bounds.height, 600.0);
        assert_eq!(plane.prev_size, (800.0, 600.0));
        assert_eq!(plane.prev_scope, MapScope::World);
        assert_eq!(plane.prev_projection, ProjectionKind::Mercator);
    }

    #[test]
    fn ensure_short_circuits_on_unchanged_inputs() {
        // Stash a sentinel polygon after the first call; a true
        // short-circuit on the second call leaves it in place, while
        // a reproject (with `geo: None`) would clear the vector.
        let mut plane = Plane::new();
        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::Mercator);
        plane.projected_polygons.push(vec![vec![(7.0, 7.0)]]);

        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::Mercator);
        assert_eq!(plane.projected_polygons.len(), 1);
        assert_eq!(plane.projected_polygons[0][0][0], (7.0, 7.0));
    }

    #[test]
    fn ensure_repopulates_when_size_changes() {
        let mut plane = Plane::new();
        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::Mercator);
        plane.ensure(rect(400.0, 300.0), &None, MapScope::World, ProjectionKind::Mercator);
        assert_eq!(plane.prev_size, (400.0, 300.0));
        assert_eq!(plane.bounds.width, 400.0);
        assert_eq!(plane.bounds.height, 300.0);
    }

    #[test]
    fn ensure_repopulates_when_projection_changes() {
        // Projection swap is part of the dirty key.
        let mut plane = Plane::new();
        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::Mercator);
        plane.ensure(rect(800.0, 600.0), &None, MapScope::World, ProjectionKind::EqualArea);
        assert_eq!(plane.prev_projection, ProjectionKind::EqualArea);
        assert_eq!(plane.projection, ProjectionKind::EqualArea);
    }

    #[test]
    fn project_point_with_no_fit_returns_origin() {
        let plane = Plane::new();
        let p = plane.project_point(0.0, 0.0);
        assert_eq!(p, Point::ORIGIN);
    }

    #[test]
    fn project_polygon_out_of_range_returns_none() {
        let plane = Plane::new();
        assert!(plane.project_polygon(0).is_none());
    }

    /// Builds a Plane with the given polygons (already projected) and
    /// matching bboxes. Bypasses `ensure` so tests don't need real
    /// GeoJSON.
    fn plane_with(polygons: Vec<Vec<Vec<(f32, f32)>>>) -> Plane {
        let bboxes: Vec<(f32, f32, f32, f32)> = polygons
            .iter()
            .map(|rings| {
                let mut min_x = f32::INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for ring in rings {
                    for &(x, y) in ring {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                }
                (min_x, min_y, max_x, max_y)
            })
            .collect();
        let mut plane = Plane::new();
        plane.projected_polygons = polygons;
        plane.feature_bboxes = bboxes;
        plane
    }

    #[test]
    fn hit_test_simple_square_hits_inside() {
        let square = vec![vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]];
        let plane = plane_with(square);
        assert_eq!(hit_test(&plane, Point::new(5.0, 5.0)), Some(0));
    }

    #[test]
    fn hit_test_misses_outside_bbox() {
        let square = vec![vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]];
        let plane = plane_with(square);
        assert_eq!(hit_test(&plane, Point::new(20.0, 5.0)), None);
        assert_eq!(hit_test(&plane, Point::new(-1.0, 5.0)), None);
    }

    #[test]
    fn hit_test_misses_inside_bbox_but_outside_polygon() {
        // L-shaped polygon: bbox is the bounding 10×10 square but the
        // top-right quadrant is outside the polygon.
        let l_shape = vec![vec![vec![
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 5.0),
            (5.0, 5.0),
            (5.0, 10.0),
            (0.0, 10.0),
        ]]];
        let plane = plane_with(l_shape);
        // Inside the L:
        assert_eq!(hit_test(&plane, Point::new(2.5, 2.5)), Some(0));
        // Inside bbox but outside L (top-right quadrant):
        assert_eq!(hit_test(&plane, Point::new(7.5, 7.5)), None);
    }

    #[test]
    fn hit_test_hole_reads_as_outside() {
        // 10×10 outer ring, 4×4 hole centered at (5, 5).
        let with_hole = vec![vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], vec![
            (3.0, 3.0),
            (7.0, 3.0),
            (7.0, 7.0),
            (3.0, 7.0),
        ]]];
        let plane = plane_with(with_hole);
        // Inside outer, outside hole — hits.
        assert_eq!(hit_test(&plane, Point::new(1.0, 1.0)), Some(0));
        // Inside hole — even crossings, misses.
        assert_eq!(hit_test(&plane, Point::new(5.0, 5.0)), None);
    }

    #[test]
    fn hit_test_topmost_feature_wins_when_overlapping() {
        // Two squares overlap; later index draws on top, so it wins.
        let polygons = vec![vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]], vec![
            vec![(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)],
        ]];
        let plane = plane_with(polygons);
        // In overlap region:
        assert_eq!(hit_test(&plane, Point::new(7.0, 7.0)), Some(1));
        // Only in first:
        assert_eq!(hit_test(&plane, Point::new(2.0, 2.0)), Some(0));
        // Only in second:
        assert_eq!(hit_test(&plane, Point::new(12.0, 12.0)), Some(1));
    }

    #[test]
    fn hit_test_empty_plane_returns_none() {
        let plane = Plane::new();
        assert_eq!(hit_test(&plane, Point::new(5.0, 5.0)), None);
    }
}

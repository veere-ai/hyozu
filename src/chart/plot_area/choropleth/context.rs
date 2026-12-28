//! Optional cartographic furniture. Use the plot's fitted projection and
//! reserve priority for actual data marks and their labels.

use crate::core::text::Paragraph as _;
use crate::core::{Color, Point, Rectangle, Size, alignment, text};
use crate::geo::Projection;
use crate::widget::canvas::{Frame, Path, Stroke, Text};
use crate::widget::renderer::geometry;

use super::super::obstacles::Field;
use super::geo::Plane;

#[derive(Default)]
pub(super) struct Context {
    grid: Option<Path>,
    candidates: Vec<Caption>,
    #[cfg(feature = "raster")]
    pub(super) density: Option<crate::geo::density::Grid>,
    #[cfg(feature = "raster")]
    pub(super) raster: Option<crate::geo::relief::Raster>,
}

struct Caption {
    text: String,
    bounds: Rectangle,
    ruler: bool,
    shown: bool,
}

const FONT: f32 = 10.;

impl Context {
    pub(super) fn has_relief(&self) -> bool {
        #[cfg(feature = "raster")]
        return self.raster.is_some();
        #[cfg(not(feature = "raster"))]
        false
    }

    pub(super) fn empty(&self) -> bool {
        #[cfg(feature = "raster")]
        if self.density.is_some() {
            return false;
        }
        !self.has_relief() && self.grid.is_none() && self.candidates.is_empty()
    }

    pub(super) fn layout<R: text::Renderer>(
        &mut self,
        renderer: &R,
        map: &crate::mark::choropleth::Choropleth,
        plane: &Plane,
    ) {
        let Some(fit) = &plane.fitted else {
            *self = Self::default();
            return;
        };
        let size = plane.bounds.size();
        #[cfg(feature = "raster")]
        crate::geo::density::Grid::layout(
            &mut self.density,
            map.density.as_ref(),
            plane.scope,
            plane.projection,
            fit,
            size,
        );
        #[cfg(feature = "raster")]
        if let Some(atlas) = &map.relief {
            let density = renderer.scale().map_or(2., |s| s.total());
            crate::geo::relief::Raster::layout(
                &mut self.raster,
                atlas,
                plane.scope,
                plane.projection,
                fit,
                size,
                density,
            );
        } else {
            self.raster = None;
        }

        self.grid = map.graticule.then(|| grid(fit, size)).flatten();
        self.candidates.clear();
        if map.scale_bar && size.width >= 96. && size.height >= 50. {
            for y in [size.height - 10., 32., size.height * 0.85] {
                let Some(row) = fit.parallel(y) else { continue };
                // Local horizontal distance along this parallel (mean Earth radius).
                let metres =
                    6_371_008.8_f32 * 1_f32.to_radians() * row.latitude.to_radians().cos() / row.pixels_per_degree;
                let goal = (size.width * 0.3).min(90.) * metres;
                if !goal.is_finite() || goal < 1. {
                    continue;
                }
                let unit = 10f32.powf(goal.log10().floor());
                let length = unit
                    * if goal >= 5. * unit {
                        5.
                    } else if goal >= 2. * unit {
                        2.
                    } else {
                        1.
                    };
                let width = length / metres;
                let label = if length >= 1000. {
                    format!("{:.0} km", length / 1000.)
                } else {
                    format!("{length:.0} m")
                };
                for x in [10., size.width - width - 10.] {
                    self.candidates.push(Caption {
                        text: label.clone(),
                        bounds: Rectangle {
                            x,
                            y: y - 20.,
                            width,
                            height: 20.,
                        },
                        ruler: true,
                        shown: false,
                    });
                }
            }
        }
        for place in map.places.as_deref().unwrap_or_default() {
            let p = plane.project_point(place.lon, place.lat);
            if place.name.is_empty() || !plane.bounds.contains(p) {
                continue;
            }
            let size = R::Paragraph::with_text(text::Text {
                content: &place.name,
                bounds: Size::INFINITE,
                size: FONT.into(),
                font: renderer.font(),
                line_height: text::LineHeight::default(),
                align_x: text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
                ellipsis: text::Ellipsis::default(),
                hint_factor: renderer.hint_factor(),
                font_features: Vec::new(),
                font_variations: Vec::new(),
                letter_spacing: Default::default(),
                weight: None,
            })
            .min_bounds();
            self.candidates.push(Caption {
                text: place.name.clone(),
                bounds: Rectangle {
                    x: p.x - size.width / 2.,
                    y: p.y - size.height / 2.,
                    width: size.width,
                    height: size.height,
                },
                ruler: false,
                shown: false,
            });
        }
    }

    pub(super) fn place(&mut self, field: &mut Field) {
        let mut ruler = false;
        for label in &mut self.candidates {
            let mut bounds = label.bounds;
            if label.ruler && bounds.width < 52. {
                bounds.x -= (52. - bounds.width) / 2.;
                bounds.width = 52.;
            }
            let bounds = bounds.expand(3.);
            label.shown = !(label.ruler && ruler)
                && field
                    .clip(bounds.center())
                    .is_some_and(|clip| field.available(bounds, clip));
            if label.shown {
                field.reserve(bounds);
                ruler |= label.ruler;
            }
        }
    }

    pub(super) fn draw<R: geometry::Renderer>(&self, frame: &mut Frame<R>, ink: Color, font: crate::core::Font) {
        if let Some(grid) = &self.grid {
            frame.stroke(
                grid,
                Stroke::default().with_width(0.7).with_color(Color { a: 0.19, ..ink }),
            );
        }
        for label in self.candidates.iter().filter(|label| label.shown) {
            let b = label.bounds;
            let mut position = b.center();
            if label.ruler {
                let y = b.y + b.height;
                let path = Path::new(|builder| {
                    builder.move_to(Point::new(b.x, y - 4.));
                    builder.line_to(Point::new(b.x, y));
                    builder.line_to(Point::new(b.x + b.width, y));
                    builder.line_to(Point::new(b.x + b.width, y - 4.));
                });
                frame.stroke(&path, Stroke::default().with_width(1.1).with_color(ink));
                position.y -= 3.;
            }
            frame.fill_text(Text {
                content: label.text.clone(),
                position,
                color: Color { a: 0.82, ..ink },
                font,
                size: FONT.into(),
                align_x: text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                shaping: text::Shaping::Advanced,
                ..Default::default()
            });
        }
    }
}

fn grid(fit: &Projection, size: Size) -> Option<Path> {
    let middle = fit.parallel(size.height / 2.)?;
    let step = [
        0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 15., 30., 45., 90.,
    ]
    .into_iter()
    .find(|s| *s * middle.pixels_per_degree >= 64.)
    .unwrap_or(90.);
    let north = fit.parallel(0.).map_or(90., |p| p.latitude);
    let south = fit.parallel(size.height).map_or(-90., |p| p.latitude);
    let (left, right) = middle.extent(size.width);
    let meridian = middle.meridian();
    let range = |lo: f32, hi: f32| (lo / step).ceil() as i32..=(hi / step).floor() as i32;
    Some(Path::new(|builder| {
        for lat in range(south, north).take(128).map(|n| n as f32 * step) {
            let (x, y) = fit.project(meridian - 180., lat);
            let (end, _) = fit.project(meridian + 180., lat);
            builder.move_to(Point::new(x.max(0.), y));
            builder.line_to(Point::new(end.min(size.width), y));
        }
        for lon in range(left, right).take(128).map(|n| n as f32 * step) {
            for i in 0..=64 {
                let (x, y) = fit.project(lon, south + (north - south) * (i as f32 / 64.));
                if i == 0 {
                    builder.move_to(Point::new(x, y));
                } else {
                    builder.line_to(Point::new(x, y));
                }
            }
        }
    }))
}

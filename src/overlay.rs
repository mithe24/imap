use std::collections::BTreeMap;

use bytemuck::{Pod, Zeroable};

use crate::geo::{LatLon, Projection};
use crate::routing::Route;

type Rgba = [u8; 4];

const LOCATION_COLOR: Rgba = [66, 133, 244, 255];
const ROUTE_COLOR: Rgba = [255, 196, 0, 255];
const START_COLOR: Rgba = [52, 168, 83, 255];
const END_COLOR: Rgba = [234, 67, 53, 255];

const LOCATION_RADIUS_PX: f32 = 9.0;
const ENDPOINT_RADIUS_PX: f32 = 8.0;
const ROUTE_WIDTH_PX: f32 = 6.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Marker {
    pub position: [f32; 2],
    pub color: Rgba,
    pub radius: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Segment {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub color: Rgba,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub id: Box<str>,
    pub position: LatLon,
    pub ordinal: i32,
}

#[derive(Debug, Default)]
pub struct LevelOverlay {
    pub ordinal: i32,
    pub markers: Box<[Marker]>,
    pub segments: Box<[Segment]>,
}

pub fn build(
    locations: &[Location],
    route: Option<&Route>,
    projection: &Projection,
    levels: &[i32],
) -> Box<[LevelOverlay]> {
    let mut per_level: BTreeMap<i32, (Vec<Marker>, Vec<Segment>)> =
        BTreeMap::new();

    for location in locations {
        if !levels.contains(&location.ordinal) {
            log::warn!(
                "location `{}` is on unknown level {}; not drawn",
                location.id,
                location.ordinal
            );
            continue;
        }
        per_level
            .entry(location.ordinal)
            .or_default()
            .0
            .push(Marker {
                position: projection.project(location.position),
                color: LOCATION_COLOR,
                radius: LOCATION_RADIUS_PX,
            });
    }

    if let Some(route) = route {
        for leg in route.legs.iter() {
            let (_, segments) = per_level.entry(leg.ordinal).or_default();
            segments.extend(leg.points.windows(2).map(|pair| Segment {
                a: pair[0],
                b: pair[1],
                color: ROUTE_COLOR,
                width: ROUTE_WIDTH_PX,
            }));
        }

        let ends = [
            (
                route
                    .legs
                    .first()
                    .and_then(|l| Some((l.ordinal, *l.points.first()?))),
                START_COLOR,
            ),
            (
                route
                    .legs
                    .last()
                    .and_then(|l| Some((l.ordinal, *l.points.last()?))),
                END_COLOR,
            ),
        ];
        for (end, color) in ends {
            if let Some((ordinal, position)) = end {
                per_level.entry(ordinal).or_default().0.push(Marker {
                    position,
                    color,
                    radius: ENDPOINT_RADIUS_PX,
                });
            }
        }
    }

    per_level
        .into_iter()
        .map(|(ordinal, (markers, segments))| LevelOverlay {
            ordinal,
            markers: markers.into_boxed_slice(),
            segments: segments.into_boxed_slice(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::Leg;

    fn projection() -> Projection {
        Projection::centered_on(LatLon { lat: 0.0, lon: 0.0 })
    }

    fn location(id: &str, ordinal: i32) -> Location {
        Location {
            id: id.into(),
            position: LatLon { lat: 0.0, lon: 0.0 },
            ordinal,
        }
    }

    fn leg(ordinal: i32, points: &[[f32; 2]]) -> Leg {
        Leg {
            ordinal,
            points: points.into(),
        }
    }

    fn route(legs: Vec<Leg>) -> Route {
        Route {
            legs: legs.into(),
            length: 0.0,
        }
    }

    #[test]
    fn nothing_to_show_gives_an_empty_overlay() {
        assert!(build(&[], None, &projection(), &[0]).is_empty());
    }

    #[test]
    fn instance_layouts_match_the_vertex_attributes() {
        assert_eq!(std::mem::size_of::<Marker>(), 16);
        assert_eq!(std::mem::size_of::<Segment>(), 24);
    }

    #[test]
    fn locations_are_grouped_by_level_and_unknown_levels_are_skipped() {
        let locations = [
            location("a", 0),
            location("b", 1),
            location("c", 0),
            location("lost", 7),
        ];
        let overlay = build(&locations, None, &projection(), &[0, 1]);

        let counts: Vec<_> = overlay
            .iter()
            .map(|l| (l.ordinal, l.markers.len()))
            .collect();
        assert_eq!(counts, [(0, 2), (1, 1)]);
        assert!(overlay.iter().all(|l| l.segments.is_empty()));
    }

    #[test]
    fn a_route_becomes_one_segment_per_hop_on_each_level() {
        let route = route(vec![
            leg(0, &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]),
            leg(1, &[[2.0, 0.0], [3.0, 0.0]]),
        ]);
        let overlay = build(&[], Some(&route), &projection(), &[0, 1]);

        assert_eq!(overlay[0].segments.len(), 2);
        assert_eq!(overlay[1].segments.len(), 1);
        assert_eq!(overlay[0].segments[1].a, [1.0, 0.0]);
        assert_eq!(overlay[0].segments[1].b, [2.0, 0.0]);
    }

    #[test]
    fn start_and_end_markers_sit_on_the_first_and_last_leg() {
        let route = route(vec![
            leg(0, &[[0.0, 0.0], [1.0, 0.0]]),
            leg(1, &[[5.0, 5.0], [6.0, 6.0]]),
        ]);
        let overlay = build(&[], Some(&route), &projection(), &[0, 1]);

        assert_eq!(overlay[0].markers.len(), 1);
        assert_eq!(overlay[0].markers[0].color, START_COLOR);
        assert_eq!(overlay[0].markers[0].position, [0.0, 0.0]);
        assert_eq!(overlay[1].markers.len(), 1);
        assert_eq!(overlay[1].markers[0].color, END_COLOR);
        assert_eq!(overlay[1].markers[0].position, [6.0, 6.0]);
    }

    #[test]
    fn route_markers_draw_after_location_markers() {
        let route = route(vec![leg(0, &[[0.0, 0.0], [1.0, 0.0]])]);
        let overlay =
            build(&[location("me", 0)], Some(&route), &projection(), &[0]);
        let colors: Vec<_> =
            overlay[0].markers.iter().map(|m| m.color).collect();
        assert_eq!(colors, [LOCATION_COLOR, START_COLOR, END_COLOR]);
    }

    #[test]
    fn a_route_on_a_single_point_has_markers_but_no_segments() {
        let route = route(vec![leg(0, &[[1.0, 1.0]])]);
        let overlay = build(&[], Some(&route), &projection(), &[0]);
        assert!(overlay[0].segments.is_empty());
        assert_eq!(overlay[0].markers.len(), 2);
    }
}

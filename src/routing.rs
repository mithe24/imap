use std::{cmp::Reverse, collections::BinaryHeap};

use crate::error::{Error, Result};
use crate::geo::Projection;
use crate::imdf::{Indoor, Polygon, UnitKind};
use crate::mesh::open_ring;

pub type Point = [f32; 2];

const DOOR_TOLERANCE_M: f32 = 0.5;

fn level_change_cost(kind: UnitKind) -> Option<f32> {
    match kind {
        UnitKind::Stairs => Some(12.0),
        UnitKind::Escalator => Some(10.0),
        UnitKind::Elevator => Some(8.0),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct Leg {
    pub ordinal: i32,
    pub points: Box<[Point]>,
}

#[derive(Debug, Clone)]
pub struct Route {
    pub legs: Box<[Leg]>,
    pub length: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum Endpoint<'a> {
    Room(&'a str),
    Point { ordinal: i32, position: Point },
}

type Ring = Box<[Point]>;

struct Shape {
    rings: Box<[Ring]>,
}

struct RoutedUnit {
    id: Option<Box<str>>,
    kind: UnitKind,
    level: usize,
    ordinal: i32,
    shape: Box<[Shape]>,
    area: f32,
    center: Point,
}

struct NodeData {
    position: Point,
    ordinal: i32,
    edges: Box<[(usize, f32)]>,
}

pub struct Graph {
    units: Box<[RoutedUnit]>,
    nodes: Box<[NodeData]>,
    unit_members: Box<[Box<[usize]>]>,
}

struct Resolved {
    unit: usize,
    position: Point,
    ordinal: i32,
}

impl Graph {
    pub fn build(indoor: &Indoor, projection: &Projection) -> Self {
        let mut units: Vec<RoutedUnit> = Vec::new();
        for (level_index, level) in indoor.levels.iter().enumerate() {
            for unit in level.units.iter() {
                let shape: Box<[Shape]> = unit
                    .shape
                    .iter()
                    .map(|polygon| project(polygon, projection))
                    .filter(|shape| !shape.rings.is_empty())
                    .collect();
                if shape.is_empty() {
                    continue;
                }
                units.push(RoutedUnit {
                    id: unit.id.clone(),
                    kind: unit.kind,
                    level: level_index,
                    ordinal: level.ordinal,
                    area: shape.iter().map(shape_area).sum(),
                    center: center_of(&shape),
                    shape,
                });
            }
        }

        for (index, unit) in units.iter().enumerate() {
            let duplicate = unit.id.as_deref().is_some_and(|id| {
                units[..index].iter().any(|u| u.id.as_deref() == Some(id))
            });
            if duplicate {
                log::warn!(
                    "unit id `{}` is used more than once; routes to it use the first match",
                    unit.id.as_deref().unwrap_or_default()
                );
            }
        }

        let mut nodes: Vec<NodeData> = Vec::new();
        let mut unit_members: Vec<Vec<usize>> = vec![Vec::new(); units.len()];

        let mut vertical: Vec<usize> = Vec::new();
        for (index, unit) in units.iter().enumerate() {
            if level_change_cost(unit.kind).is_some() {
                unit_members[index].push(nodes.len());
                nodes.push(NodeData {
                    position: unit.center,
                    ordinal: unit.ordinal,
                    edges: Box::default(),
                });
                vertical.push(index);
            }
        }

        for (level_index, level) in indoor.levels.iter().enumerate() {
            for opening in level.openings.iter() {
                let (Some(first), Some(last)) =
                    (opening.first(), opening.last())
                else {
                    continue;
                };
                if opening.len() < 2 {
                    continue;
                }
                let (a, b) =
                    (projection.project(*first), projection.project(*last));
                let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];

                let touching: Vec<usize> = (0..units.len())
                    .filter(|&u| {
                        units[u].level == level_index
                            && units[u].shape.iter().any(|s| {
                                boundary_distance(s, middle) <= DOOR_TOLERANCE_M
                            })
                    })
                    .collect();
                if touching.len() < 2 {
                    log::trace!(
                        "route: opening at {middle:?} joins fewer than two units"
                    );
                    continue;
                }

                for &unit in &touching {
                    unit_members[unit].push(nodes.len());
                }

                nodes.push(NodeData {
                    position: middle,
                    ordinal: level.ordinal,
                    edges: Box::default(),
                });
            }
        }

        let mut edges: Vec<Vec<(usize, f32)>> = vec![Vec::new(); nodes.len()];
        for members in &unit_members {
            for (i, &a) in members.iter().enumerate() {
                for &b in &members[i + 1..] {
                    let cost = distance(nodes[a].position, nodes[b].position);
                    edges[a].push((b, cost));
                    edges[b].push((a, cost));
                }
            }
        }

        let node_of = |unit: usize| unit_members[unit][0];
        for (i, &a) in vertical.iter().enumerate() {
            for &b in &vertical[i + 1..] {
                let (ua, ub) = (&units[a], &units[b]);
                let neighbours = ua.level.abs_diff(ub.level) == 1;
                let overlap = contains_any(&ua.shape, ub.center)
                    || contains_any(&ub.shape, ua.center);
                if ua.kind == ub.kind && neighbours && overlap {
                    let cost = level_change_cost(ua.kind).unwrap_or_default();

                    let (a, b) = (node_of(a), node_of(b));

                    edges[a].push((b, cost));
                    edges[b].push((a, cost));
                }
            }
        }

        for (node, edges) in nodes.iter_mut().zip(edges) {
            node.edges = edges.into_boxed_slice();
        }
        log::debug!(
            "route graph: {} unit(s), {} node(s), {} level link(s)",
            units.len(),
            nodes.len(),
            vertical.len()
        );

        Self {
            units: units.into(),
            nodes: nodes.into(),
            unit_members: unit_members
                .into_iter()
                .map(Vec::into_boxed_slice)
                .collect(),
        }
    }

    pub fn route(&self, from: Endpoint, to: Endpoint) -> Result<Route> {
        let start = self.resolve(from)?;
        let end = self.resolve(to)?;

        let node_count = self.nodes.len();
        let (start_id, end_id) = (node_count, node_count + 1);

        let mut end_link: Vec<Option<f32>> = vec![None; node_count];
        for &node in self.unit_members[end.unit].iter() {
            end_link[node] =
                Some(distance(self.nodes[node].position, end.position));
        }

        let mut cost = vec![f32::INFINITY; node_count + 2];
        let mut previous = vec![usize::MAX; node_count + 2];
        let mut queue = BinaryHeap::new();
        cost[start_id] = 0.0;
        queue.push(Reverse((0.0_f32.to_bits(), start_id)));

        while let Some(Reverse((bits, node))) = queue.pop() {
            let here = f32::from_bits(bits);
            if here > cost[node] {
                continue;
            }
            if node == end_id {
                break;
            }

            let mut relax = |to: usize, step: f32| {
                let total = here + step;
                if total < cost[to] {
                    cost[to] = total;
                    previous[to] = node;
                    queue.push(Reverse((total.to_bits(), to)));
                }
            };

            if node == start_id {
                for &member in self.unit_members[start.unit].iter() {
                    relax(
                        member,
                        distance(start.position, self.nodes[member].position),
                    );
                }
                if start.unit == end.unit {
                    relax(end_id, distance(start.position, end.position));
                }
            } else {
                for &(next, step) in self.nodes[node].edges.iter() {
                    relax(next, step);
                }
                if let Some(step) = end_link[node] {
                    relax(end_id, step);
                }
            }
        }

        if cost[end_id].is_infinite() {
            return Err(Error::NoRoute);
        }

        let mut chain = vec![end_id];
        while *chain.last().unwrap_or(&start_id) != start_id {
            chain.push(previous[chain[chain.len() - 1]]);
        }
        chain.reverse();

        let stops = chain.into_iter().map(|id| {
            if id == start_id {
                (start.ordinal, start.position)
            } else if id == end_id {
                (end.ordinal, end.position)
            } else {
                (self.nodes[id].ordinal, self.nodes[id].position)
            }
        });
        Ok(into_route(stops))
    }

    fn resolve(&self, endpoint: Endpoint) -> Result<Resolved> {
        match endpoint {
            Endpoint::Room(id) => self
                .units
                .iter()
                .position(|u| u.id.as_deref() == Some(id))
                .map(|unit| Resolved {
                    unit,
                    position: self.units[unit].center,
                    ordinal: self.units[unit].ordinal,
                })
                .ok_or_else(|| Error::UnknownRoom(id.into())),
            Endpoint::Point { ordinal, position } => self
                .units
                .iter()
                .enumerate()
                .filter(|(_, u)| {
                    u.ordinal == ordinal && contains_any(&u.shape, position)
                })
                .min_by(|a, b| a.1.area.total_cmp(&b.1.area))
                .map(|(unit, _)| Resolved {
                    unit,
                    position,
                    ordinal,
                })
                .ok_or(Error::NotInsideAnyUnit { ordinal }),
        }
    }
}

fn into_route(stops: impl Iterator<Item = (i32, Point)>) -> Route {
    let mut legs: Vec<(i32, Vec<Point>)> = Vec::new();
    let mut length = 0.0;
    let mut last: Option<(i32, Point)> = None;

    for (ordinal, point) in stops {
        if let Some((previous_ordinal, previous)) = last
            && previous_ordinal == ordinal
        {
            length += distance(previous, point);
        }
        if let Some(leg) = legs.last_mut().filter(|leg| leg.0 == ordinal) {
            leg.1.push(point);
        } else {
            legs.push((ordinal, vec![point]));
        }
        last = Some((ordinal, point));
    }

    Route {
        legs: legs
            .into_iter()
            .map(|(ordinal, points)| Leg {
                ordinal,
                points: points.into(),
            })
            .collect(),
        length,
    }
}

fn project(polygon: &Polygon, projection: &Projection) -> Shape {
    let usable = polygon
        .rings
        .first()
        .is_some_and(|r| open_ring(r).len() >= 3);
    if !usable {
        return Shape {
            rings: Box::default(),
        };
    }
    Shape {
        rings: polygon
            .rings
            .iter()
            .map(|ring| {
                open_ring(ring)
                    .iter()
                    .map(|&p| projection.project(p))
                    .collect::<Ring>()
            })
            .filter(|ring| ring.len() >= 3)
            .collect(),
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn cross_sum(ring: &[Point]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(p, q)| {
            f64::from(p[0]) * f64::from(q[1])
                - f64::from(q[0]) * f64::from(p[1])
        })
        .sum()
}

fn shape_area(shape: &Shape) -> f32 {
    let mut rings = shape.rings.iter().map(|r| (cross_sum(r) / 2.0).abs());
    let exterior = rings.next().unwrap_or(0.0);
    (exterior - rings.sum::<f64>()).max(0.0) as f32
}

fn center_of(shapes: &[Shape]) -> Point {
    let largest = shapes
        .iter()
        .max_by(|a, b| shape_area(a).total_cmp(&shape_area(b)))
        .and_then(|s| s.rings.first());
    largest.map_or([0.0, 0.0], |ring| ring_centroid(ring))
}

fn ring_centroid(ring: &[Point]) -> Point {
    let area = cross_sum(ring) / 2.0;
    if area.abs() < 1e-9 {
        let n = ring.len().max(1) as f32;
        return [
            ring.iter().map(|p| p[0]).sum::<f32>() / n,
            ring.iter().map(|p| p[1]).sum::<f32>() / n,
        ];
    }
    let (mut cx, mut cy) = (0.0_f64, 0.0_f64);
    for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let cross = f64::from(p[0]) * f64::from(q[1])
            - f64::from(q[0]) * f64::from(p[1]);
        cx += (f64::from(p[0]) + f64::from(q[0])) * cross;
        cy += (f64::from(p[1]) + f64::from(q[1])) * cross;
    }
    [(cx / (6.0 * area)) as f32, (cy / (6.0 * area)) as f32]
}

fn ring_contains(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

fn contains(shape: &Shape, p: Point) -> bool {
    shape
        .rings
        .iter()
        .filter(|ring| ring_contains(ring, p))
        .count()
        % 2
        == 1
}

fn contains_any(shapes: &[Shape], p: Point) -> bool {
    shapes.iter().any(|s| contains(s, p))
}

fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);

    let length_sq = dx * dx + dy * dy;

    if length_sq == 0.0 {
        return distance(p, a);
    }

    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_sq).clamp(0.0, 1.0);

    distance(p, [a[0] + t * dx, a[1] + t * dy])
}

fn boundary_distance(shape: &Shape, p: Point) -> f32 {
    shape
        .rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
        .map(|(a, b)| segment_distance(p, *a, *b))
        .fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::LatLon;
    use crate::imdf::{Level, Unit};

    const CELL: f64 = 0.0001;

    fn origin() -> Projection {
        Projection::centered_on(LatLon { lat: 0.0, lon: 0.0 })
    }

    fn at(x: f64, y: f64) -> LatLon {
        LatLon {
            lat: y * CELL,
            lon: x * CELL,
        }
    }

    fn unit(
        id: &str,
        kind: UnitKind,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> Unit {
        let ring: Box<[LatLon]> =
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
                .iter()
                .map(|&(x, y)| at(x, y))
                .collect();
        Unit {
            id: Some(id.into()),
            kind,
            shape: Box::new([Polygon {
                rings: Box::new([ring]),
            }]),
        }
    }

    fn door(x0: f64, y0: f64, x1: f64, y1: f64) -> Box<[LatLon]> {
        Box::new([at(x0, y0), at(x1, y1)])
    }

    fn level(
        ordinal: i32,
        units: Vec<Unit>,
        openings: Vec<Box<[LatLon]>>,
    ) -> Level {
        Level {
            ordinal,
            outline: Box::default(),
            units: units.into(),
            openings: openings.into(),
        }
    }

    fn graph(levels: Vec<Level>) -> Graph {
        crate::logging::init_test();
        let indoor = Indoor {
            levels: levels.into(),
            footprints: Box::default(),
        };
        Graph::build(&indoor, &origin())
    }

    fn meters(cells: f64) -> f32 {
        origin().project(at(cells, 0.0))[0]
    }

    fn room(id: &str) -> Endpoint<'_> {
        Endpoint::Room(id)
    }

    fn row() -> Vec<Level> {
        vec![level(
            0,
            vec![
                unit("a", UnitKind::Room, 0.0, 0.0, 1.0, 1.0),
                unit("hall", UnitKind::Walkway, 1.0, 0.0, 2.0, 1.0),
                unit("b", UnitKind::Room, 2.0, 0.0, 3.0, 1.0),
            ],
            vec![door(1.0, 0.4, 1.0, 0.6), door(2.0, 0.4, 2.0, 0.6)],
        )]
    }

    #[test]
    fn a_route_runs_room_door_door_room() {
        let route = graph(row()).route(room("a"), room("b")).unwrap();
        assert_eq!(route.legs.len(), 1);
        assert_eq!(route.legs[0].ordinal, 0);
        assert_eq!(route.legs[0].points.len(), 4);
        assert!(
            (route.length - meters(2.0)).abs() < 0.01,
            "{}",
            route.length
        );
    }

    #[test]
    fn routes_work_in_both_directions() {
        let g = graph(row());
        let forward = g.route(room("a"), room("b")).unwrap();
        let back = g.route(room("b"), room("a")).unwrap();
        assert!((forward.length - back.length).abs() < 1e-3);
    }

    #[test]
    fn rooms_without_a_connecting_door_have_no_route() {
        let mut levels = row();
        levels[0].openings = Box::new([door(1.0, 0.4, 1.0, 0.6)]);
        assert!(matches!(
            graph(levels).route(room("a"), room("b")),
            Err(Error::NoRoute)
        ));
    }

    #[test]
    fn an_opening_that_touches_only_one_unit_joins_nothing() {
        let mut levels = row();
        levels[0].openings =
            Box::new([door(0.0, 0.4, 0.0, 0.6), door(2.0, 0.4, 2.0, 0.6)]);
        assert!(matches!(
            graph(levels).route(room("a"), room("b")),
            Err(Error::NoRoute)
        ));
    }

    #[test]
    fn unknown_rooms_are_reported_by_id() {
        let g = graph(row());
        match g.route(room("a"), room("nope")) {
            Err(Error::UnknownRoom(id)) => assert_eq!(&*id, "nope"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            g.route(room("nope"), room("a")),
            Err(Error::UnknownRoom(_))
        ));
    }

    #[test]
    fn routing_to_the_same_room_is_a_zero_length_route() {
        let route = graph(row()).route(room("a"), room("a")).unwrap();
        assert_eq!(route.length, 0.0);
        assert_eq!(route.legs[0].points.len(), 2);
    }

    #[test]
    fn it_takes_the_shorter_of_two_halls() {
        let levels = vec![level(
            0,
            vec![
                unit("a", UnitKind::Room, 0.0, 0.0, 1.0, 2.0),
                unit("b", UnitKind::Room, 3.0, 0.0, 4.0, 2.0),
                unit("upper", UnitKind::Walkway, 1.0, 1.0, 3.0, 2.0),
                unit("lower", UnitKind::Walkway, 1.0, 0.0, 3.0, 1.0),
            ],
            vec![
                door(1.0, 1.1, 1.0, 1.3),
                door(3.0, 1.1, 3.0, 1.3),
                door(1.0, 0.1, 1.0, 0.3),
                door(3.0, 0.1, 3.0, 0.3),
            ],
        )];
        let route = graph(levels).route(room("a"), room("b")).unwrap();
        let inner = &route.legs[0].points[1..route.legs[0].points.len() - 1];
        assert!(inner.iter().all(|p| p[1] > meters(1.0)), "{inner:?}");
    }

    fn two_floors(upper_kind: UnitKind) -> Vec<Level> {
        let floor = |ordinal, room_id: &str, stairs_id: &str, kind| {
            level(
                ordinal,
                vec![
                    unit(room_id, UnitKind::Room, 0.0, 0.0, 1.0, 1.0),
                    unit(stairs_id, kind, 1.0, 0.0, 2.0, 1.0),
                ],
                vec![door(1.0, 0.4, 1.0, 0.6)],
            )
        };
        vec![
            floor(0, "low", "stairs-low", UnitKind::Stairs),
            floor(1, "high", "stairs-high", upper_kind),
        ]
    }

    #[test]
    fn stairs_join_levels_and_the_route_splits_into_legs() {
        let route = graph(two_floors(UnitKind::Stairs))
            .route(room("low"), room("high"))
            .unwrap();
        let ordinals: Vec<_> = route.legs.iter().map(|l| l.ordinal).collect();
        assert_eq!(ordinals, [0, 1]);
        assert_eq!(route.legs[0].points.len(), 3); // room, door, stairs
        assert_eq!(route.legs[1].points.len(), 3); // stairs, door, room
        // Changing level costs extra but is not walking distance.
        assert!(
            (route.length - 2.0 * meters(1.0)).abs() < 0.01,
            "{}",
            route.length
        );
    }

    #[test]
    fn different_kinds_of_vertical_unit_do_not_link() {
        let result = graph(two_floors(UnitKind::Elevator))
            .route(room("low"), room("high"));
        assert!(matches!(result, Err(Error::NoRoute)));
    }

    #[test]
    fn vertical_units_only_link_neighbouring_levels() {
        let mut floors = two_floors(UnitKind::Stairs);
        let top = floors.pop().unwrap();
        // Stairs on levels 0 and 2 line up, but level 1 has none: nothing joins them.
        let middle = level(
            1,
            vec![unit("middle", UnitKind::Room, 0.0, 0.0, 1.0, 1.0)],
            vec![],
        );
        floors.push(middle);
        floors.push(Level { ordinal: 2, ..top });
        assert!(matches!(
            graph(floors).route(room("low"), room("high")),
            Err(Error::NoRoute)
        ));
    }

    #[test]
    fn stairs_that_do_not_overlap_do_not_link() {
        let mut levels = two_floors(UnitKind::Stairs);
        levels[1].units = Box::new([
            unit("high", UnitKind::Room, 0.0, 0.0, 1.0, 1.0),
            unit("stairs-high", UnitKind::Stairs, 5.0, 5.0, 6.0, 6.0),
        ]);
        assert!(matches!(
            graph(levels).route(room("low"), room("high")),
            Err(Error::NoRoute)
        ));
    }

    #[test]
    fn a_point_resolves_to_the_unit_that_contains_it() {
        let g = graph(row());
        let inside_a = [meters(0.5), origin().project(at(0.0, 0.5))[1]];
        let route = g
            .route(
                Endpoint::Point {
                    ordinal: 0,
                    position: inside_a,
                },
                room("b"),
            )
            .unwrap();
        assert_eq!(route.legs[0].points[0], inside_a);
    }

    #[test]
    fn a_point_outside_every_unit_is_rejected() {
        let g = graph(row());
        let outside = Endpoint::Point {
            ordinal: 0,
            position: [meters(10.0), 0.0],
        };
        assert!(matches!(
            g.route(outside, room("a")),
            Err(Error::NotInsideAnyUnit { ordinal: 0 })
        ));
        let wrong_level = Endpoint::Point {
            ordinal: 5,
            position: [meters(0.5), 0.0],
        };
        assert!(matches!(
            g.route(wrong_level, room("a")),
            Err(Error::NotInsideAnyUnit { ordinal: 5 })
        ));
    }

    #[test]
    fn overlapping_units_resolve_to_the_smallest() {
        let g = graph(vec![level(
            0,
            vec![
                unit("big", UnitKind::Room, 0.0, 0.0, 4.0, 4.0),
                unit("small", UnitKind::Room, 1.0, 1.0, 2.0, 2.0),
            ],
            vec![],
        )]);
        let spot = origin().project(at(1.5, 1.5));
        let resolved = g
            .resolve(Endpoint::Point {
                ordinal: 0,
                position: spot,
            })
            .unwrap();
        assert_eq!(g.units[resolved.unit].id.as_deref(), Some("small"));
    }

    #[test]
    fn units_without_a_shape_or_id_are_skipped_not_fatal() {
        let mut levels = row();
        levels[0].units = [
            Unit {
                id: Some("empty".into()),
                kind: UnitKind::Room,
                shape: Box::default(),
            },
            Unit {
                id: None,
                ..unit("anon", UnitKind::Room, 5.0, 5.0, 6.0, 6.0)
            },
        ]
        .into_iter()
        .chain(levels[0].units.iter().cloned())
        .collect();
        let g = graph(levels);
        assert!(matches!(
            g.route(room("empty"), room("a")),
            Err(Error::UnknownRoom(_))
        ));
        assert!(g.route(room("a"), room("b")).is_ok());
    }

    fn shape(points: &[(f32, f32)]) -> Shape {
        Shape {
            rings: Box::new([points.iter().map(|&(x, y)| [x, y]).collect()]),
        }
    }

    #[test]
    fn point_in_shape_respects_holes() {
        let outer: Ring =
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
        let hole: Ring =
            [[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]].into();
        let holed = Shape {
            rings: Box::new([outer, hole]),
        };
        assert!(contains(&holed, [1.0, 1.0]));
        assert!(!contains(&holed, [5.0, 5.0]));
        assert!(!contains(&holed, [11.0, 5.0]));
        assert_eq!(shape_area(&holed), 96.0);
    }

    #[test]
    fn centroid_of_a_rectangle_and_of_a_degenerate_ring() {
        let rectangle =
            shape(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
        assert_eq!(center_of(std::slice::from_ref(&rectangle)), [2.0, 1.0]);

        let line = shape(&[(0.0, 0.0), (2.0, 0.0), (4.0, 0.0)]);
        let center = center_of(std::slice::from_ref(&line));
        assert!(center[0].is_finite() && center[1].is_finite());
        assert_eq!(center, [2.0, 0.0]);
    }

    #[test]
    fn distance_to_a_wall_is_measured_to_the_nearest_point_of_the_segment() {
        let square =
            shape(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        assert_eq!(boundary_distance(&square, [5.0, 0.0]), 0.0);
        assert_eq!(boundary_distance(&square, [5.0, 3.0]), 3.0);
        assert_eq!(boundary_distance(&square, [13.0, 14.0]), 5.0); // past the corner
        let to_point = segment_distance([1.0, 1.0], [2.0, 2.0], [2.0, 2.0]);
        assert!((to_point - 2.0_f32.sqrt()).abs() < 1e-6);
    }

    fn graph_from(files: &[&str]) -> (Indoor, Graph) {
        crate::logging::init_test();
        let indoor = crate::imdf::parse(files).unwrap();
        let center = crate::geo::center_of(indoor.points()).unwrap();
        let graph = Graph::build(&indoor, &Projection::centered_on(center));
        (indoor, graph)
    }

    #[test]
    fn the_single_file_dust2_map_is_fully_routable() {
        let (indoor, g) =
            graph_from(&[include_str!("../examples/de_dust2/map.geojson")]);

        // Every walkable unit can be reached from T Spawn; nonpublic areas are left out on purpose.
        for unit in indoor.levels.iter().flat_map(|l| l.units.iter()) {
            let id = unit.id.as_deref().unwrap();
            if unit.kind == UnitKind::Other {
                continue;
            }
            assert!(
                g.route(room("unit-1"), room(id)).is_ok(),
                "T Spawn -> {id}"
            );
        }

        let a_site = g.route(room("unit-1"), room("unit-3")).unwrap();
        assert_eq!(a_site.legs.len(), 1);
        let platform = g.route(room("unit-1"), room("unit-30")).unwrap();
        let ordinals: Vec<_> =
            platform.legs.iter().map(|l| l.ordinal).collect();
        assert_eq!(ordinals, [0, 1]);
    }
}

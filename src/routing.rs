use std::cmp::Ordering;
use std::{cmp::Reverse, collections::BinaryHeap, rc::Rc};

use crate::error::{Error, Result};
use crate::geo::Projection;
use crate::imdf::{Indoor, Polygon, UnitKind};
use crate::mesh::open_ring;

pub type Point = [f32; 2];

const DOOR_TOLERANCE_M: f32 = 0.5;

// Must be finite and nonnegative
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
type Via = Rc<[Point]>;

struct Shape {
    rings: Box<[Ring]>,
}

type Link = (usize, f32);
type Links = Box<[Box<[Link]>]>;

struct Nav {
    corners: Box<[Point]>,
    links: Links,
}

struct RoutedUnit {
    id: Option<Box<str>>,
    kind: UnitKind,
    level: usize,
    ordinal: i32,
    shape: Box<[Shape]>,
    area: f32,
    center: Point,
    nav: Nav,
}

struct Node {
    position: Point,
    ordinal: i32,
}

struct Edge {
    to: usize,
    cost: f32,
    via: Via,
}

pub struct Graph {
    units: Box<[RoutedUnit]>,
    nodes: Box<[Node]>,
    members: Box<[Box<[usize]>]>,
    edges: Box<[Box<[Edge]>]>,
}

struct Resolved {
    unit: usize,
    position: Point,
    ordinal: i32,
}

#[derive(Clone, Copy)]
struct Cell {
    center: Point,
    half_size: f32,
    distance: f32,
    max: f32,
}

fn signed_distance(shapes: &[Shape], p: Point) -> f32 {
    let distance = edges_of(shapes)
        .map(|(a, b)| segment_distance(p, a, b))
        .fold(f32::INFINITY, f32::min);

    if contains_any(shapes, p) {
        distance
    } else {
        -distance
    }
}

impl Cell {
    fn new(center: Point, half_size: f32, shapes: &[Shape]) -> Self {
        let distance = signed_distance(shapes, center);
        Self {
            center,
            half_size,
            distance,
            max: distance + half_size * std::f32::consts::SQRT_2,
        }
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.max == other.max
    }
}

impl Eq for Cell {}

impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        self.max.total_cmp(&other.max)
    }
}
fn cost_bits(cost: f32) -> u32 {
    assert!(
        cost.is_finite() && cost >= 0.0,
        "routing cost must be finite and nonnegative, got {cost}"
    );
    cost.to_bits()
}

fn polylabel(shapes: &[Shape], precision: f32) -> Point {
    assert!(!shapes.is_empty());
    assert!(precision.is_finite() && precision > 0.0);

    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);

    for (a, b) in edges_of(shapes) {
        for p in [a, b] {
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
            max_x = max_x.max(p[0]);
            max_y = max_y.max(p[1]);
        }
    }

    let width = max_x - min_x;
    let height = max_y - min_y;

    assert!(
        width.is_finite() && height.is_finite(),
        "invalid polygon bounds"
    );

    let size = width.min(height);

    if size <= 0.0 {
        return shapes
            .iter()
            .find_map(|s| s.rings.first())
            .map_or([min_x, min_y], |ring| ring[0]);
    }

    let half = size / 2.0;
    let mut queue = BinaryHeap::new();

    let mut x = min_x;
    while x < max_x {
        let mut y = min_y;
        while y < max_y {
            queue.push(Cell::new([x + half, y + half], half, shapes));
            y += size;
        }
        x += size;
    }

    let mut best = Cell::new(center_of(shapes), 0.0, shapes);

    if best.distance < 0.0 {
        if let Some(cell) = queue
            .iter()
            .filter(|cell| cell.distance >= 0.0)
            .max_by(|a, b| a.distance.total_cmp(&b.distance))
        {
            best = *cell;
        }
    }

    while let Some(cell) = queue.pop() {
        if cell.distance > best.distance {
            best = cell;
        }
        if cell.max - best.distance <= precision {
            continue;
        }

        let half = cell.half_size / 2.0;
        for dx in [-half, half] {
            for dy in [-half, half] {
                queue.push(Cell::new(
                    [cell.center[0] + dx, cell.center[1] + dy],
                    half,
                    shapes,
                ));
            }
        }
    }

    best.center
}

impl RoutedUnit {
    fn snap(&self, p: Point) -> Point {
        if walkable(&self.shape, p) {
            p
        } else {
            closest_boundary_point(&self.shape, p)
        }
    }

    fn walk(&self, from: Point, to: Point) -> Option<(f32, Via)> {
        let (a, b) = (self.snap(from), self.snap(to));

        let corners = if visible(&self.shape, a, b) {
            Vec::new()
        } else {
            self.detour(a, b)?
        };

        let stops = std::iter::once(a)
            .chain(corners.iter().copied())
            .chain(std::iter::once(b));

        let length = distance(from, a)
            + stops
                .clone()
                .zip(stops.skip(1))
                .map(|(p, q)| distance(p, q))
                .sum::<f32>()
            + distance(b, to);

        Some((length, corners.into()))
    }

    fn detour(&self, a: Point, b: Point) -> Option<Vec<Point>> {
        let corners = &self.nav.corners;
        let seen_by = |p: Point| -> Vec<bool> {
            corners
                .iter()
                .map(|&c| visible(&self.shape, p, c))
                .collect()
        };
        let (from_a, to_b) = (seen_by(a), seen_by(b));

        let count = corners.len();
        let mut cost: Vec<f32> = (0..count)
            .map(|i| {
                if from_a[i] {
                    distance(a, corners[i])
                } else {
                    f32::INFINITY
                }
            })
            .collect();
        let mut previous = vec![usize::MAX; count];
        let mut settled = vec![false; count];

        while let Some(i) = (0..count)
            .filter(|&i| !settled[i] && cost[i].is_finite())
            .min_by(|&x, &y| cost[x].total_cmp(&cost[y]))
        {
            settled[i] = true;
            for &(j, step) in self.nav.links[i].iter() {
                if cost[i] + step < cost[j] {
                    cost[j] = cost[i] + step;
                    previous[j] = i;
                }
            }
        }

        let total = |i: usize| cost[i] + distance(corners[i], b);
        let last = (0..count)
            .filter(|&i| to_b[i] && cost[i].is_finite())
            .min_by(|&x, &y| total(x).total_cmp(&total(y)))?;

        let mut path = vec![corners[last]];
        let mut at = last;
        while previous[at] != usize::MAX {
            at = previous[at];
            path.push(corners[at]);
        }
        path.reverse();
        Some(path)
    }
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
                    center: interior_point(&shape),
                    nav: build_nav(&shape),
                    shape,
                });
            }
        }

        let mut nodes: Vec<Node> = Vec::new();
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); units.len()];

        let mut vertical: Vec<usize> = Vec::new();
        for (index, unit) in units.iter().enumerate() {
            if level_change_cost(unit.kind).is_some() {
                members[index].push(nodes.len());
                nodes.push(Node {
                    position: unit.center,
                    ordinal: unit.ordinal,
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
                for &u in &touching {
                    members[u].push(nodes.len());
                }
                nodes.push(Node {
                    position: middle,
                    ordinal: level.ordinal,
                });
            }
        }

        let mut edges: Vec<Vec<Edge>> =
            (0..nodes.len()).map(|_| Vec::new()).collect();
        for (unit, unit_members) in members.iter().enumerate() {
            for (i, &a) in unit_members.iter().enumerate() {
                for &b in &unit_members[i + 1..] {
                    let Some((cost, via)) =
                        units[unit].walk(nodes[a].position, nodes[b].position)
                    else {
                        log::debug!(
                            "route: no walk inside unit {:?} between two nodes",
                            units[unit].id
                        );
                        continue;
                    };
                    assert!(cost.is_finite() && cost >= 0.0);
                    let back: Via = via.iter().rev().copied().collect();
                    edges[a].push(Edge { to: b, cost, via });
                    edges[b].push(Edge {
                        to: a,
                        cost,
                        via: back,
                    });
                }
            }
        }

        let no_corners: Via = Rc::from(Vec::<Point>::new());
        let node_of = |unit: usize| members[unit][0];
        for (i, &a) in vertical.iter().enumerate() {
            for &b in &vertical[i + 1..] {
                let (ua, ub) = (&units[a], &units[b]);
                let neighbours = ua.level.abs_diff(ub.level) == 1;
                if ua.kind == ub.kind && neighbours && overlap(ua, ub) {
                    let cost = level_change_cost(ua.kind).unwrap_or_default();
                    let (na, nb) = (node_of(a), node_of(b));
                    edges[na].push(Edge {
                        to: nb,
                        cost,
                        via: no_corners.clone(),
                    });
                    edges[nb].push(Edge {
                        to: na,
                        cost,
                        via: no_corners.clone(),
                    });
                }
            }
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
            members: members.into_iter().map(Vec::into_boxed_slice).collect(),
            edges: edges.into_iter().map(Vec::into_boxed_slice).collect(),
        }
    }

    pub fn route(&self, from: Endpoint, to: Endpoint) -> Result<Route> {
        let start = self.resolve(from)?;
        let end = self.resolve(to)?;

        let node_count = self.nodes.len();
        let (start_id, end_id) = (node_count, node_count + 1);

        let mut end_link: Vec<Option<(f32, Via)>> = vec![None; node_count];
        for &node in self.members[end.unit].iter() {
            end_link[node] = self.units[end.unit]
                .walk(self.nodes[node].position, end.position);
        }

        let mut cost = vec![f32::INFINITY; node_count + 2];
        let mut previous: Vec<Option<(usize, Via)>> =
            vec![None; node_count + 2];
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

            let mut relax = |to: usize, step: f32, via: &Via| {
                let total = here + step;
                if total < cost[to] {
                    cost[to] = total;
                    previous[to] = Some((node, via.clone()));
                    queue.push(Reverse((total.to_bits(), to)));
                }
            };

            if node == start_id {
                let unit = &self.units[start.unit];
                for &member in self.members[start.unit].iter() {
                    if let Some((step, via)) =
                        unit.walk(start.position, self.nodes[member].position)
                    {
                        relax(member, step, &via);
                    }
                }
                if start.unit == end.unit
                    && let Some((step, via)) =
                        unit.walk(start.position, end.position)
                {
                    relax(end_id, step, &via);
                }
            } else {
                for edge in self.edges[node].iter() {
                    relax(edge.to, edge.cost, &edge.via);
                }
                if let Some((step, via)) = &end_link[node] {
                    relax(end_id, *step, via);
                }
            }
        }

        if cost[end_id].is_infinite() {
            return Err(Error::NoRoute);
        }

        let mut chain = vec![end_id];
        while let Some((before, _)) = &previous[chain[chain.len() - 1]] {
            chain.push(*before);
        }
        chain.reverse();

        let mut stops: Vec<(i32, Point)> =
            vec![(start.ordinal, start.position)];
        let mut ordinal = start.ordinal;
        for &id in &chain[1..] {
            if let Some((_, via)) = &previous[id] {
                stops.extend(via.iter().map(|&corner| (ordinal, corner)));
            }
            let (next_ordinal, position) = if id == end_id {
                (end.ordinal, end.position)
            } else {
                (self.nodes[id].ordinal, self.nodes[id].position)
            };
            stops.push((next_ordinal, position));
            ordinal = next_ordinal;
        }
        Ok(into_route(stops.into_iter()))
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

fn wide(p: Point) -> [f64; 2] {
    [f64::from(p[0]), f64::from(p[1])]
}

fn edges_of(shapes: &[Shape]) -> impl Iterator<Item = (Point, Point)> + '_ {
    shapes.iter().flat_map(|s| s.rings.iter()).flat_map(|ring| {
        ring.iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| (*a, *b))
    })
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

fn interior_point(shapes: &[Shape]) -> Point {
    polylabel(shapes, 0.01)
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
    distance(p, closest_on_segment(p, a, b))
}

fn closest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length_sq = dx * dx + dy * dy;

    if length_sq == 0.0 {
        return a;
    }

    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_sq).clamp(0.0, 1.0);

    [a[0] + t * dx, a[1] + t * dy]
}

fn boundary_distance(shape: &Shape, p: Point) -> f32 {
    shape
        .rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
        .map(|(a, b)| segment_distance(p, *a, *b))
        .fold(f32::INFINITY, f32::min)
}

fn closest_boundary_point(shapes: &[Shape], p: Point) -> Point {
    edges_of(shapes)
        .map(|(a, b)| closest_on_segment(p, a, b))
        .min_by(|x, y| distance(p, *x).total_cmp(&distance(p, *y)))
        .unwrap_or(p)
}

fn walkable(shapes: &[Shape], p: Point) -> bool {
    contains_any(shapes, p)
        || shapes
            .iter()
            .any(|s| f64::from(boundary_distance(s, p)) <= f64::EPSILON)
}

fn side(from: Point, to: Point, x: Point) -> f64 {
    let (f, t, x) = (wide(from), wide(to), wide(x));
    let length = (t[0] - f[0]).hypot(t[1] - f[1]);
    ((t[0] - f[0]) * (x[1] - f[1]) - (t[1] - f[1]) * (x[0] - f[0]))
        / length.max(f64::MIN_POSITIVE)
}

fn crosses(p: Point, q: Point, a: Point, b: Point) -> bool {
    let apart = |x: f64, y: f64| {
        (x > f64::EPSILON && y < -f64::EPSILON)
            || (x < -f64::EPSILON && y > f64::EPSILON)
    };
    apart(side(p, q, a), side(p, q, b)) && apart(side(a, b, p), side(a, b, q))
}

fn along(p: Point, q: Point, v: Point) -> Option<f32> {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let t = ((v[0] - p[0]) * dx + (v[1] - p[1]) * dy) / (dx * dx + dy * dy);
    let on_line = f64::from(segment_distance(v, p, q)) <= f64::EPSILON;
    (on_line && t > 0.0 && t < 1.0).then_some(t)
}

fn visible(shapes: &[Shape], p: Point, q: Point) -> bool {
    if f64::from(distance(p, q)) <= f64::EPSILON {
        return true;
    }
    let mut cuts = vec![0.0_f32, 1.0];
    for (a, b) in edges_of(shapes) {
        if crosses(p, q, a, b) {
            return false;
        }
        cuts.extend([a, b].into_iter().filter_map(|v| along(p, q, v)));
    }
    cuts.sort_by(f32::total_cmp);

    let length = f64::from(distance(p, q));
    cuts.windows(2)
        .filter(|w| f64::from(w[1] - w[0]) * length > f64::EPSILON)
        .all(|w| {
            let t = (w[0] + w[1]) / 2.0;
            walkable(
                shapes,
                [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t],
            )
        })
}

fn reflex_corners(shape: &Shape) -> impl Iterator<Item = Point> + '_ {
    shape
        .rings
        .iter()
        .enumerate()
        .flat_map(|(ring_index, ring)| {
            let orientation = cross_sum(ring).signum();
            let count = ring.len();
            (0..count).filter_map(move |i| {
                let (before, here, after) = (
                    wide(ring[(i + count - 1) % count]),
                    wide(ring[i]),
                    wide(ring[(i + 1) % count]),
                );
                let turn = ((here[0] - before[0]) * (after[1] - here[1])
                    - (here[1] - before[1]) * (after[0] - here[0]))
                    * orientation;
                let bends = if ring_index == 0 {
                    turn < -1e-6
                } else {
                    turn > 1e-6
                };
                bends.then_some(ring[i])
            })
        })
}

fn build_nav(shapes: &[Shape]) -> Nav {
    let corners: Box<[Point]> =
        shapes.iter().flat_map(reflex_corners).collect();
    let links = (0..corners.len())
        .map(|i| {
            (0..corners.len())
                .filter(|&j| j != i && visible(shapes, corners[i], corners[j]))
                .map(|j| (j, distance(corners[i], corners[j])))
                .collect::<Box<[_]>>()
        })
        .collect();
    Nav { corners, links }
}

fn overlap(a: &RoutedUnit, b: &RoutedUnit) -> bool {
    contains_any(&a.shape, b.center) || contains_any(&b.shape, a.center)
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

    fn routing_sample() -> Graph {
        graph_from(&[include_str!("../examples/routing/map.geojson")]).1
    }

    #[test]
    fn the_routing_sample_routes_within_a_floor() {
        let route = routing_sample()
            .route(room("room-a"), room("room-d"))
            .unwrap();
        assert_eq!(route.legs.len(), 1);
        assert!(
            (route.length - (8.0 + 14.56)).abs() < 0.1,
            "{}",
            route.length
        );
        assert_eq!(route.legs[0].points.len(), 4);
    }

    #[test]
    fn the_routing_sample_prefers_the_lift_to_the_stairs() {
        let g = routing_sample();
        let route = g.route(room("room-a"), room("room-f")).unwrap();
        let ordinals: Vec<_> = route.legs.iter().map(|l| l.ordinal).collect();
        assert_eq!(ordinals, [0, 1]);
        assert!((route.length - 58.56).abs() < 0.1, "{}", route.length);
        let board = route.legs[0].points.last().unwrap();
        assert!(
            (board[1] + 6.0).abs() < 0.1,
            "should board the lift: {board:?}"
        );
    }

    #[test]
    fn the_routing_sample_has_one_room_nobody_can_reach() {
        let g = routing_sample();
        assert!(matches!(
            g.route(room("room-a"), room("closet")),
            Err(Error::NoRoute)
        ));
        assert!(g.route(room("room-a"), room("room-e")).is_ok());
        assert!(g.route(room("room-e"), room("room-a")).is_ok());
    }

    fn poly_unit(id: &str, kind: UnitKind, rings: &[&[(f64, f64)]]) -> Unit {
        let rings: Box<[Box<[LatLon]>]> = rings
            .iter()
            .map(|ring| ring.iter().map(|&(x, y)| at(x, y)).collect())
            .collect();
        Unit {
            id: Some(id.into()),
            kind,
            shape: Box::new([Polygon { rings }]),
        }
    }

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> [(f64, f64); 4] {
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    fn corner(x: f64, y: f64) -> Point {
        origin().project(at(x, y))
    }

    fn close(a: Point, b: Point) -> bool {
        distance(a, b) < 0.05
    }

    const L_SHAPE: [(f64, f64); 6] = [
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ];
    const U_SHAPE: [(f64, f64); 8] = [
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 6.0),
        (4.0, 6.0),
        (4.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ];

    fn shape_of(points: &[(f32, f32)]) -> Vec<Shape> {
        vec![shape(points)]
    }

    #[test]
    fn straight_lines_must_stay_inside_the_shape() {
        let l = shape_of(&[
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, 2.0),
            (2.0, 2.0),
            (2.0, 6.0),
            (0.0, 6.0),
        ]);
        assert!(visible(&l, [1.0, 5.0], [1.0, 1.0]));
        assert!(visible(&l, [0.5, 0.5], [5.5, 1.5]));
        assert!(!visible(&l, [1.0, 5.0], [5.0, 1.0]));
        assert!(!visible(&l, [1.0, 4.0], [4.0, 1.0]));
        assert!(visible(&l, [0.0, 0.0], [6.0, 0.0]));
        assert!(visible(&l, [1.0, 3.0], [3.0, 1.0]));
    }

    #[test]
    fn straight_lines_must_not_cross_a_hole() {
        let outer: Ring =
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
        let hole: Ring =
            [[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]].into();
        let plaza = [Shape {
            rings: Box::new([outer, hole]),
        }];
        assert!(!visible(&plaza, [1.0, 5.0], [9.0, 5.0]));
        assert!(visible(&plaza, [1.0, 1.0], [9.0, 1.0]));
        assert!(visible(&plaza, [3.0, 7.0], [7.0, 7.0]));
    }

    #[test]
    fn a_visibility_test_is_not_fooled_by_touching_walls() {
        // Sharing an endpoint, or one end resting on a wall, is not a crossing;
        // an X is.
        assert!(!crosses([0.0, 0.0], [2.0, 0.0], [2.0, 0.0], [2.0, 2.0]));
        assert!(!crosses([0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [1.0, 2.0]));
        assert!(crosses([0.0, 0.0], [2.0, 2.0], [0.0, 2.0], [2.0, 0.0]));
        // parallel
        assert!(!crosses([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]));
    }

    #[test]
    fn only_bending_corners_become_waypoints() {
        let count = |points: &[(f32, f32)]| {
            shape_of(points).iter().flat_map(reflex_corners).count()
        };
        assert_eq!(count(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]), 0);
        assert_eq!(
            count(&[
                (0.0, 0.0),
                (6.0, 0.0),
                (6.0, 2.0),
                (2.0, 2.0),
                (2.0, 6.0),
                (0.0, 6.0)
            ]),
            1
        );
        // Orientation must not matter.
        assert_eq!(
            count(&[
                (0.0, 6.0),
                (2.0, 6.0),
                (2.0, 2.0),
                (6.0, 2.0),
                (6.0, 0.0),
                (0.0, 0.0)
            ]),
            1
        );
        // A vertex in the middle of a straight wall is not a corner.
        assert_eq!(
            count(&[
                (0.0, 0.0),
                (2.0, 0.0),
                (4.0, 0.0),
                (4.0, 4.0),
                (0.0, 4.0)
            ]),
            0
        );
        // A hole contributes all four of its corners, a U two.
        let outer: Ring =
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
        let hole: Ring =
            [[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]].into();
        assert_eq!(
            [Shape {
                rings: Box::new([outer, hole])
            }]
            .iter()
            .flat_map(reflex_corners)
            .count(),
            4
        );
        let u = [
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, 6.0),
            (4.0, 6.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 6.0),
            (0.0, 6.0),
        ];
        assert_eq!(count(&u), 2);
    }

    #[test]
    fn a_concave_shape_gets_an_interior_point() {
        let u = shape_of(&[
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, 6.0),
            (4.0, 6.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 6.0),
            (0.0, 6.0),
        ]);
        let centroid = center_of(&u);
        assert!(
            !contains_any(&u, centroid),
            "the centroid of a U sits in its notch: {centroid:?}"
        );
        assert!(contains_any(&u, interior_point(&u)));

        let convex =
            shape_of(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
        assert_eq!(interior_point(&convex), [2.0, 1.0]);
    }

    #[test]
    fn a_point_beside_a_wall_snaps_onto_it() {
        let square =
            shape_of(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        assert_eq!(closest_boundary_point(&square, [12.0, 5.0]), [10.0, 5.0]);
        assert!(!walkable(&square, [10.2, 5.0]));
        assert!(walkable(&square, [10.0, 5.0]));
    }

    fn lone(unit: Unit) -> RoutedUnit {
        let g = graph(vec![level(0, vec![unit], vec![])]);
        g.units.into_vec().remove(0)
    }

    #[test]
    fn walking_in_a_convex_unit_needs_no_corners() {
        let hall = lone(poly_unit(
            "hall",
            UnitKind::Walkway,
            &[&square(0.0, 0.0, 4.0, 2.0)],
        ));
        let (cost, via) =
            hall.walk(corner(0.5, 1.0), corner(3.5, 1.0)).unwrap();
        assert!(via.is_empty());
        assert!((cost - meters(3.0)).abs() < 0.01);
    }

    #[test]
    fn walking_in_an_l_bends_around_the_corner() {
        let hall = lone(poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]));
        let (cost, via) =
            hall.walk(corner(1.0, 5.0), corner(5.0, 1.0)).unwrap();
        assert_eq!(via.len(), 1);
        assert!(close(via[0], corner(2.0, 2.0)), "{:?}", via[0]);
        // (1, 5) -> (2, 2) -> (5, 1): two legs of sqrt(1 + 9) cells each.
        assert!(
            (cost - meters(2.0 * 10.0_f64.sqrt())).abs() < 0.02,
            "{cost}"
        );
    }

    #[test]
    fn walking_in_a_u_follows_both_inner_corners() {
        let hall = lone(poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]));
        let (_, via) = hall.walk(corner(1.0, 5.0), corner(5.0, 5.0)).unwrap();
        assert_eq!(via.len(), 2);
        assert!(
            close(via[0], corner(2.0, 2.0)) && close(via[1], corner(4.0, 2.0))
        );
        // And back again, in reverse.
        let (_, back) = hall.walk(corner(5.0, 5.0), corner(1.0, 5.0)).unwrap();
        assert!(
            close(back[0], corner(4.0, 2.0))
                && close(back[1], corner(2.0, 2.0))
        );
    }

    #[test]
    fn walking_around_a_hole_uses_the_hole_corners() {
        let plaza = lone(poly_unit(
            "plaza",
            UnitKind::Room,
            &[&square(0.0, 0.0, 10.0, 10.0), &square(3.0, 3.0, 7.0, 7.0)],
        ));
        let (cost, via) =
            plaza.walk(corner(0.0, 5.0), corner(10.0, 5.0)).unwrap();
        assert_eq!(via.len(), 2);
        let expected = 2.0 * 13.0_f64.sqrt() + 4.0;
        assert!((cost - meters(expected)).abs() < 0.02, "{cost}");
    }

    #[test]
    fn separate_parts_of_one_unit_cannot_be_walked_between() {
        let parts = Unit {
            id: Some("split".into()),
            kind: UnitKind::Room,
            shape: Box::new([
                Polygon {
                    rings: Box::new([[
                        (0.0, 0.0),
                        (1.0, 0.0),
                        (1.0, 1.0),
                        (0.0, 1.0),
                    ]
                    .iter()
                    .map(|&(x, y)| at(x, y))
                    .collect()]),
                },
                Polygon {
                    rings: Box::new([[
                        (3.0, 0.0),
                        (4.0, 0.0),
                        (4.0, 1.0),
                        (3.0, 1.0),
                    ]
                    .iter()
                    .map(|&(x, y)| at(x, y))
                    .collect()]),
                },
            ]),
        };
        let split = lone(parts);
        assert!(split.walk(corner(0.5, 0.5), corner(3.5, 0.5)).is_none());
        assert!(split.walk(corner(0.2, 0.5), corner(0.8, 0.5)).is_some());
    }

    #[test]
    fn a_route_turns_the_corner_of_an_l_shaped_corridor() {
        let g = graph(vec![level(
            0,
            vec![
                poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]),
                unit("north", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
                unit("east", UnitKind::Room, 6.0, 0.0, 8.0, 2.0),
            ],
            vec![door(0.5, 6.0, 1.5, 6.0), door(6.0, 0.5, 6.0, 1.5)],
        )]);
        let route = g.route(room("north"), room("east")).unwrap();
        let points = &route.legs[0].points;
        assert_eq!(points.len(), 5); // centre, door, corner, door, centre
        assert!(close(points[2], corner(2.0, 2.0)), "{:?}", points[2]);
        assert!(
            (route.length - meters(2.0 + 2.0 * 17.0_f64.sqrt())).abs() < 0.03,
            "{}",
            route.length
        );
    }

    #[test]
    fn a_route_goes_round_both_inner_corners_of_a_u() {
        let g = graph(vec![level(
            0,
            vec![
                poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]),
                unit("left", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
                unit("right", UnitKind::Room, 4.0, 6.0, 6.0, 8.0),
            ],
            vec![door(0.5, 6.0, 1.5, 6.0), door(4.5, 6.0, 5.5, 6.0)],
        )]);
        let route = g.route(room("left"), room("right")).unwrap();
        assert_eq!(route.legs[0].points.len(), 6);
        assert!(
            (route.length - meters(2.0 + 2.0 * 17.0_f64.sqrt() + 2.0)).abs()
                < 0.03
        );
    }

    #[test]
    fn a_room_whose_centroid_is_outside_can_still_be_routed_to() {
        let g = graph(vec![level(
            0,
            vec![
                poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]),
                unit("left", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
            ],
            vec![door(0.5, 6.0, 1.5, 6.0)],
        )]);
        let route = g.route(room("left"), room("hall")).unwrap();
        let end = *route.legs[0].points.last().unwrap();
        assert!(contains_any(
            &g.units[g.resolve(room("hall")).unwrap().unit].shape,
            end
        ));
        // The walk from the door to that spot stays in the hall:
        // no stop is in the notch.
        assert!(
            route.legs[0]
                .points
                .iter()
                .all(|p| !(p[0] > corner(2.2, 0.0)[0]
                    && p[0] < corner(3.8, 0.0)[0]
                    && p[1] > corner(0.0, 2.2)[1]))
        );
    }

    #[test]
    fn a_location_inside_a_bend_routes_around_it() {
        let g = graph(vec![level(
            0,
            vec![
                poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]),
                unit("east", UnitKind::Room, 6.0, 0.0, 8.0, 2.0),
            ],
            vec![door(6.0, 0.5, 6.0, 1.5)],
        )]);
        let from = Endpoint::Point {
            ordinal: 0,
            position: corner(1.0, 5.0),
        };
        let route = g.route(from, room("east")).unwrap();
        assert!(close(route.legs[0].points[1], corner(2.0, 2.0)));
    }

    #[test]
    fn a_door_between_separate_parts_gives_no_route() {
        // Two parts of one unit, the east one bigger so
        // it holds the unit's centre.
        let parts = Unit {
            id: Some("split".into()),
            kind: UnitKind::Room,
            shape: Box::new([
                Polygon {
                    rings: Box::new([[
                        (0.0, 0.0),
                        (2.0, 0.0),
                        (2.0, 1.0),
                        (0.0, 1.0),
                    ]
                    .iter()
                    .map(|&(x, y)| at(x, y))
                    .collect()]),
                },
                Polygon {
                    rings: Box::new([[
                        (4.0, 0.0),
                        (8.0, 0.0),
                        (8.0, 1.0),
                        (4.0, 1.0),
                    ]
                    .iter()
                    .map(|&(x, y)| at(x, y))
                    .collect()]),
                },
            ]),
        };
        let g = graph(vec![level(
            0,
            vec![
                parts,
                unit("west", UnitKind::Room, -2.0, 0.0, 0.0, 1.0),
                unit("east", UnitKind::Room, 8.0, 0.0, 10.0, 1.0),
            ],
            vec![door(0.0, 0.4, 0.0, 0.6), door(8.0, 0.4, 8.0, 0.6)],
        )]);
        assert!(matches!(
            g.route(room("west"), room("east")),
            Err(Error::NoRoute)
        ));
        assert!(matches!(
            g.route(room("west"), room("split")),
            Err(Error::NoRoute)
        ));
        assert!(g.route(room("east"), room("split")).is_ok());
    }
}

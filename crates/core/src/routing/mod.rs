mod build;
mod geometry;
mod navigation;
mod path;
mod polylabel;
#[cfg(test)]
mod tests;
use geometry::*;
use navigation::*;
use polylabel::polylabel;
use std::cmp::Ordering;
use std::{cmp::Reverse, collections::BinaryHeap, rc::Rc};

use crate::error::{Error, Result};
use crate::geo::Projection;
use crate::geo::open_ring;
use crate::imdf::{Indoor, Polygon, UnitKind};

pub type Point = [f32; 2];

/// Finds an interior label position and its clearance from the polygon edges.
pub fn label_placement(
    polygon: &Polygon,
    projection: &Projection,
) -> Option<(Point, f32)> {
    let shape = project(polygon, projection);
    if shape.rings.is_empty() || shape_area(&shape) <= 0.0 {
        return None;
    }
    let center = interior_point(std::slice::from_ref(&shape));
    let clearance = boundary_distance(&shape, center);
    (clearance > 0.0 && clearance.is_finite() && contains(&shape, center))
        .then_some((center, clearance))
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

impl Graph {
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

        let chain =
            path::trace(&previous, start_id, end_id).ok_or(Error::NoRoute)?;

        let mut stops: Vec<(i32, Point)> =
            vec![(start.ordinal, start.position)];
        let mut ordinal = start.ordinal;
        for &id in chain.iter().rev().skip(1) {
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
                .map(|(unit, _)| Resolved { unit, position, ordinal })
                .ok_or(Error::NotInsideAnyUnit { ordinal }),
        }
    }

    pub fn room_center(&self, id: &str) -> Result<(i32, Point)> {
        let room = self.resolve(Endpoint::Room(id))?;
        Ok((room.ordinal, room.position))
    }

    pub fn room_at(&self, ordinal: i32, point: Point) -> Option<&str> {
        let unit = self.units.iter().rev().find(|unit| {
            unit.ordinal == ordinal && contains_any(&unit.shape, point)
        })?;
        (unit.kind == UnitKind::Room).then_some(unit.id.as_deref()).flatten()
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
            .map(|(ordinal, points)| Leg { ordinal, points: points.into() })
            .collect(),
        length,
    }
}

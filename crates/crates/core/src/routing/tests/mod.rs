use super::*;
use crate::geo::LatLon;
use crate::imdf::{Level, Unit};

const CELL: f64 = 0.0001;

fn origin() -> Projection {
    Projection::centered_on(LatLon { lat: 0.0, lon: 0.0 })
}

fn at(x: f64, y: f64) -> LatLon {
    LatLon { lat: y * CELL, lon: x * CELL }
}

fn unit(id: &str, kind: UnitKind, x0: f64, y0: f64, x1: f64, y1: f64) -> Unit {
    let ring: Box<[LatLon]> =
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
            .iter()
            .map(|&(x, y)| at(x, y))
            .collect();
    Unit {
        id: Some(id.into()),
        kind,
        shape: Box::new([Polygon { rings: Box::new([ring]) }]),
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
    crate::init_test();
    let indoor = Indoor { levels: levels.into(), footprints: Box::default() };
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

fn shape(points: &[(f32, f32)]) -> Shape {
    Shape {
        rings: Box::new([points.iter().map(|&(x, y)| [x, y]).collect()]),
    }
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

const L_SHAPE: [(f64, f64); 6] =
    [(0.0, 0.0), (6.0, 0.0), (6.0, 2.0), (2.0, 2.0), (2.0, 6.0), (0.0, 6.0)];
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

mod geometry;
mod navigation;
mod routes;

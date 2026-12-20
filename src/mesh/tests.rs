use super::*;
use crate::imdf::Unit;
use crate::imdf::UnitKind;

fn ll(x: f64, y: f64) -> LatLon {
    LatLon { lat: y, lon: x }
}

fn ring(points: &[(f64, f64)]) -> Box<[LatLon]> {
    points.iter().map(|&(x, y)| ll(x, y)).collect()
}

fn poly<R: AsRef<[(f64, f64)]>>(rings: &[R]) -> Polygon {
    Polygon {
        rings: rings.iter().map(|r| ring(r.as_ref())).collect(),
    }
}

fn origin() -> Projection {
    Projection::centered_on(ll(0.0, 0.0))
}

/// Unit square scaled to roughly 111 m: points are in degrees.
const S: f64 = 0.001;
fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(f64, f64)> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
}

fn filled(polygon: &Polygon) -> BatchBuilder {
    crate::logging::init_test();
    let mut batch = BatchBuilder::default();
    batch.fill(polygon, &origin(), Slot::Room);
    batch
}

fn pos(batch: &BatchBuilder, index: u32) -> [f32; 2] {
    batch.vertices[index as usize].position
}

fn triangle_area_sum(batch: &BatchBuilder) -> f32 {
    batch
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let (a, b, c) =
                (pos(batch, t[0]), pos(batch, t[1]), pos(batch, t[2]));
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
                .abs()
                / 2.0
        })
        .sum()
}

fn projected_area(points: &[(f64, f64)]) -> f32 {
    let p: Vec<[f32; 2]> =
        points.iter().map(|&(x, y)| origin().project(ll(x, y))).collect();
    let twice: f32 = p
        .iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}

fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() <= b.abs() * 1e-3, "{a} vs {b}");
}

#[test]
fn concave_shapes_keep_their_exact_area() {
    let l_shape = vec![
        (0.0, 0.0),
        (3.0 * S, 0.0),
        (3.0 * S, S),
        (S, S),
        (S, 3.0 * S),
        (0.0, 3.0 * S),
    ];
    let batch = filled(&poly(&[&l_shape]));
    assert_eq!(batch.indices.len(), 12);
    assert_close(triangle_area_sum(&batch), projected_area(&l_shape));
}

#[test]
fn degenerate_polygons_produce_nothing() {
    for rings in [
        vec![],
        vec![vec![]],
        vec![vec![(0.0, 0.0), (S, S)]],
        // closed, so only 2 distinct points
        vec![vec![(0.0, 0.0), (S, 0.0), (0.0, 0.0)]],
    ] {
        let batch = filled(&poly(&rings));
        assert!(
            batch.vertices.is_empty() && batch.indices.is_empty(),
            "{rings:?}"
        );
    }
}

#[test]
fn a_hole_with_too_few_points_is_ignored() {
    let outer = square(0.0, 0.0, S, S);
    let tiny = vec![(0.2 * S, 0.2 * S), (0.4 * S, 0.4 * S)];
    let batch = filled(&poly(&[&outer, &tiny]));
    assert_eq!(batch.vertices.len(), 4);
    assert_eq!(batch.indices.len(), 6);
}

fn level(
    ordinal: i32,
    outline: &[Polygon],
    units: Vec<Unit>,
    openings: Vec<Box<[LatLon]>>,
) -> Level {
    Level {
        ordinal,
        outline: outline.to_vec().into(),
        units: units.into(),
        openings: openings.into(),
    }
}

fn indoor(levels: Vec<Level>, footprints: Vec<Polygon>) -> Indoor {
    Indoor {
        levels: levels.into(),
        footprints: footprints.into(),
    }
}

fn sample() -> Indoor {
    let floor = poly(&[&square(-2.0 * S, -S, 2.0 * S, S)]);
    let room = Unit {
        id: None,
        kind: UnitKind::Stairs,
        shape: Box::new([poly(&[&square(0.0, 0.0, S, S)])]),
    };
    indoor(
        vec![
            level(
                0,
                std::slice::from_ref(&floor),
                vec![room],
                vec![ring(&[(0.0, 0.0), (S, 0.0)])],
            ),
            level(1, &[floor], vec![], vec![]),
        ],
        vec![poly(&[&square(-2.0 * S, -S, 2.0 * S, S)])],
    )
}

#[test]
fn each_floor_gets_its_outline_footprint_and_unit_colors() {
    let mesh = Mesh::build(&sample(), &origin()).unwrap();
    let [ground, upper] = mesh.levels.as_ref() else {
        panic!("expected two floors")
    };
    assert_eq!([ground.ordinal, upper.ordinal], [0, 1]);
    for floor in [ground, upper] {
        assert!(!floor.fills.indices.is_empty());
        assert!(
            floor
                .lines
                .vertices
                .iter()
                .any(|v| v.color == Slot::Footprint as u32)
        );
    }
    assert_eq!(ground.fills.vertices[0].color, Slot::Floor as u32);
    assert!(
        ground.fills.vertices.iter().any(|v| v.color == Slot::Stairs as u32)
    );
}

#[test]
fn a_map_without_drawable_geometry_is_rejected() {
    for floors in [
        vec![],
        vec![level(0, &[], vec![], vec![])],
        vec![level(0, &[], vec![], vec![ring(&[(0.0, 0.0)])])],
    ] {
        let map = indoor(floors, vec![]);
        assert!(matches!(Mesh::build(&map, &origin()), Err(Error::EmptyMap)));
    }
}

#[test]
fn bounds_use_only_vertices_referenced_by_indices_across_floors() {
    // Collinear outline vertices survive tessellation without any triangles.
    let flat = poly(&[[
        (100.0 * S, 100.0 * S),
        (101.0 * S, 100.0 * S),
        (102.0 * S, 100.0 * S),
    ]]);
    let map = indoor(
        vec![
            level(0, &[flat], vec![], vec![ring(&[(0.0, 0.0), (S, S)])]),
            level(1, &[], vec![], vec![ring(&[(-S, -S), (0.0, 0.0)])]),
        ],
        vec![],
    );
    let projection = origin();
    let mesh = Mesh::build(&map, &projection).unwrap();
    assert_eq!(mesh.levels[0].fills.vertices.len(), 3);
    assert!(mesh.levels[0].fills.indices.is_empty());
    assert_eq!(mesh.levels[1].lines.indices.len(), 2);
    assert_eq!(mesh.bounds.min, projection.project(ll(-S, -S)));
    assert_eq!(mesh.bounds.max, projection.project(ll(S, S)));
}

#[test]
fn facility_symbol_anchor_stays_out_of_the_hole() {
    let outer = square(0.0, 0.0, 6.0 * S, 6.0 * S);
    let hole = square(S, S, 5.0 * S, 5.0 * S);
    let mut batch = BatchBuilder::default();
    batch.fill(&poly(&[&outer, &hole]), &origin(), Slot::Restroom);
    let a = batch.vertices[0];
    let b = batch.vertices[1];
    let radius =
        (b.position[0] - a.position[0]) / (b.symbol_uv[0] - a.symbol_uv[0]);
    let center = std::array::from_fn::<_, 2, _>(|i| {
        a.position[i] - a.symbol_uv[i] * radius
    });
    let extent = origin().project(ll(6.0 * S, 6.0 * S));
    let near = origin().project(ll(S, S));
    let far = origin().project(ll(5.0 * S, 5.0 * S));
    assert!(center.iter().zip(extent).all(|(&c, max)| c > 0.0 && c < max));
    assert!(
        !(near[0]..=far[0]).contains(&center[0])
            || !(near[1]..=far[1]).contains(&center[1])
    );
}

#[test]
fn line_batches_handle_open_closed_and_short_paths() {
    let projection = origin();
    let (a, b, c) = (ll(0.0, 0.0), ll(S, 0.0), ll(S, S));
    let check = |points: &[LatLon],
                 closed,
                 vertices: &[LatLon],
                 indices: &[u32]| {
        let mut batch = BatchBuilder::default();
        batch.line(&[b, c], false, &projection, Slot::Wall);
        batch.line(points, closed, &projection, Slot::Opening);
        assert_eq!(&batch.indices[..2], &[0, 1]);
        assert_eq!(&batch.indices[2..], indices, "{points:?}, closed={closed}");
        let positions =
            batch.vertices[2..].iter().map(|vertex| vertex.position);
        assert!(positions.eq(vertices.iter().map(|&p| projection.project(p))));
    };
    check(&[a], false, &[], &[]);
    check(&[a, b, a], true, &[a, b], &[2, 3]);
    check(&[a, b, c, a], false, &[a, b, c, a], &[2, 3, 3, 4, 4, 5]);
    check(&[a, b, c, a], true, &[a, b, c], &[2, 3, 3, 4, 4, 2]);
}

#[test]
fn a_holed_fill_preserves_area_and_batch_offsets_in_either_winding() {
    let outer = square(0.0, 0.0, 4.0 * S, 5.0 * S);
    let hole = square(S, S, 3.0 * S, 4.0 * S);
    let prefix = poly(&[square(-2.0 * S, -2.0 * S, -S, -S)]);
    let area = projected_area(&outer) - projected_area(&hole);
    for reverse_outer in [false, true] {
        for reverse_hole in [false, true] {
            let (mut outer, mut hole) = (outer.clone(), hole.clone());
            if reverse_outer {
                outer.reverse();
            }
            if reverse_hole {
                hole.reverse();
            }
            let mut batch = filled(&prefix);
            let area_before = triangle_area_sum(&batch);
            let first_index = batch.indices.len();
            let base = batch.vertices.len() as u32;
            batch.fill(&poly(&[outer, hole]), &origin(), Slot::Room);
            assert_eq!(batch.vertices.len(), base as usize + 8);
            assert!(
                batch.indices[first_index..]
                    .iter()
                    .all(|i| (base..base + 8).contains(i))
            );
            assert_close(triangle_area_sum(&batch) - area_before, area);
        }
    }
}

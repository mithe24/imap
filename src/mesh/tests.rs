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
fn vertex_layout_matches_what_the_shader_expects() {
    assert_eq!(std::mem::size_of::<Vertex>(), 20);
}

#[test]
fn a_square_is_two_triangles_and_the_closing_point_is_dropped() {
    let batch = filled(&poly(&[&square(0.0, 0.0, S, S)]));
    assert_eq!(batch.vertices.len(), 4);
    assert_eq!(batch.indices.len(), 6);
    assert!(batch.indices.iter().all(|&i| i < 4));
}

#[test]
fn winding_direction_does_not_matter() {
    let mut reversed = square(0.0, 0.0, S, S);
    reversed.reverse();
    assert_eq!(filled(&poly(&[&reversed])).indices.len(), 6);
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
fn holes_are_cut_out() {
    let outer = square(0.0, 0.0, 4.0 * S, 4.0 * S);
    let hole = square(S, S, 3.0 * S, 3.0 * S);
    let batch = filled(&poly(&[&outer, &hole]));

    assert_eq!(batch.vertices.len(), 8);
    assert_eq!(batch.indices.len(), 24);
    assert_close(
        triangle_area_sum(&batch),
        projected_area(&outer) - projected_area(&hole),
    );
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

#[test]
fn closed_lines_loop_and_open_lines_do_not() {
    let mut batch = BatchBuilder::default();
    let points = ring(&square(0.0, 0.0, S, S));
    batch.line(&points, true, &origin(), Slot::Wall);
    assert_eq!(batch.vertices.len(), 4);
    assert_eq!(batch.indices.len(), 8);
    assert_eq!(&batch.indices[6..], &[3, 0]);

    let mut open = BatchBuilder::default();
    open.line(&points, false, &origin(), Slot::Wall);
    assert_eq!(open.vertices.len(), 5);
    assert_eq!(open.indices.len(), 8);
}

#[test]
fn lines_with_too_few_points_do_not_invent_segments() {
    let origin = origin();
    let mut batch = BatchBuilder::default();
    batch.line(&ring(&[]), false, &origin, Slot::Wall);
    batch.line(&ring(&[(0.0, 0.0)]), false, &origin, Slot::Wall);
    assert!(batch.indices.is_empty());

    batch.line(&ring(&[(0.0, 0.0), (S, 0.0)]), true, &origin, Slot::Wall);
    // one segment, no closing edge for a 2-point ring
    assert_eq!(batch.indices.len(), 2);
}

#[test]
fn open_ring_only_drops_a_real_closing_point() {
    let (a, b, c) = (ll(0.0, 0.0), ll(1.0, 0.0), ll(0.0, 1.0));
    assert_eq!(open_ring(&[a, b, c, a]).len(), 3);
    assert_eq!(open_ring(&[a, b, c]).len(), 3);
    assert_eq!(open_ring(&[a]).len(), 1);
    assert_eq!(open_ring(&[]).len(), 0);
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
fn every_index_points_at_a_real_vertex() {
    let mesh = Mesh::build(&sample(), &origin()).unwrap();
    for level in mesh.levels.iter() {
        for batch in [&level.fills, &level.lines] {
            let count = batch.vertices.len() as u32;
            assert!(batch.indices.iter().all(|&i| i < count));
        }
    }
}

#[test]
fn levels_keep_their_order_and_each_gets_the_footprint() {
    let mesh = Mesh::build(&sample(), &origin()).unwrap();
    let ordinals: Vec<_> = mesh.levels.iter().map(|l| l.ordinal).collect();
    assert_eq!(ordinals, [0, 1]);
    // Level 1 has no units or openings, yet still shows the
    // building outline.
    assert!(!mesh.levels[1].lines.indices.is_empty());
    assert!(!mesh.levels[1].fills.indices.is_empty());
}

#[test]
fn bounds_cover_all_levels_and_are_centered_on_the_origin() {
    let mesh = Mesh::build(&sample(), &origin()).unwrap();
    let [w, h] = mesh.bounds.size();
    assert_close(w, 2.0 * origin().project(ll(2.0 * S, 0.0))[0]);
    assert_close(h, 2.0 * origin().project(ll(0.0, S))[1]);
    let [cx, cy] = mesh.bounds.center();
    assert!(cx.abs() < 1e-3 && cy.abs() < 1e-3);
}

#[test]
fn units_are_colored_by_kind_over_a_floor_colored_base() {
    let mesh = Mesh::build(&sample(), &origin()).unwrap();
    let colors: Vec<_> =
        mesh.levels[0].fills.vertices.iter().map(|v| v.color).collect();
    assert!(colors.contains(&(Slot::Floor as u32)));
    assert!(colors.contains(&(Slot::Stairs as u32)));
}

#[test]
fn a_level_with_only_openings_has_lines_but_no_fills() {
    let only_door = indoor(
        vec![level(0, &[], vec![], vec![ring(&[(0.0, 0.0), (S, 0.0)])])],
        vec![],
    );
    let mesh = Mesh::build(&only_door, &origin()).unwrap();
    assert!(mesh.levels[0].fills.indices.is_empty());
    assert_eq!(mesh.levels[0].lines.indices.len(), 2);
}

#[test]
fn nothing_to_draw_is_an_error() {
    let empty = indoor(vec![level(0, &[], vec![], vec![])], vec![]);
    assert!(matches!(Mesh::build(&empty, &origin()), Err(Error::EmptyMap)));
    assert!(matches!(
        Mesh::build(&indoor(vec![], vec![]), &origin()),
        Err(Error::EmptyMap)
    ));
}

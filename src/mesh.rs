use bytemuck::{Pod, Zeroable};

use crate::error::{Error, Result};
use crate::geo::{LatLon, Projection};
use crate::imdf::{Indoor, Level, Polygon, UnitKind};

type Rgba = [u8; 4];

const FLOOR: Rgba = [38, 44, 54, 255];
const WALL: Rgba = [18, 21, 27, 255];
const FOOTPRINT: Rgba = [120, 130, 145, 255];
const OPENING: Rgba = [245, 245, 245, 255];

fn unit_color(kind: UnitKind) -> Rgba {
    match kind {
        UnitKind::Room => [74, 104, 150, 255],
        UnitKind::Walkway => [176, 184, 196, 255],
        UnitKind::Stairs => [226, 160, 64, 255],
        UnitKind::Elevator => [150, 110, 200, 255],
        UnitKind::Escalator => [200, 110, 150, 255],
        UnitKind::Restroom => [90, 160, 140, 255],
        UnitKind::Other => [90, 96, 108, 255],
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 2],
    pub color: Rgba,
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Bounds {
    pub fn size(&self) -> [f32; 2] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1]]
    }

    pub fn center(&self) -> [f32; 2] {
        [
            (self.min[0] + self.max[0]) / 2.0,
            (self.min[1] + self.max[1]) / 2.0,
        ]
    }
}

#[derive(Debug, Default)]
pub struct Batch {
    pub vertices: Box<[Vertex]>,
    pub indices: Box<[u32]>,
}

/// Everything drawn for one floor: triangles for filled shapes,
/// then line segments on top.
#[derive(Debug)]
pub struct LevelMesh {
    pub ordinal: i32,
    pub fills: Batch,
    pub lines: Batch,
}

#[derive(Debug)]
pub struct Mesh {
    pub levels: Box<[LevelMesh]>,
    pub bounds: Bounds,
}

impl Mesh {
    pub fn build(indoor: &Indoor, projection: &Projection) -> Result<Self> {
        let levels: Box<[LevelMesh]> = indoor
            .levels
            .iter()
            .map(|level| build_level(level, &indoor.footprints, projection))
            .collect();

        for level in levels.iter() {
            log::debug!(
                "mesh: level {} has {} triangle(s) and {} line segment(s)",
                level.ordinal,
                level.fills.vertices.len() / 3,
                level.lines.indices.len() / 2
            )
        }

        let mut vertices = levels
            .iter()
            .flat_map(|l| {
                l.fills.vertices.iter().chain(l.lines.vertices.iter())
            })
            .map(|v| v.position);
        let first = vertices.next().ok_or(Error::EmptyMap)?;
        let (min, max) = vertices.fold((first, first), |(min, max), p| {
            (
                [min[0].min(p[0]), min[1].min(p[1])],
                [max[0].max(p[0]), max[1].max(p[1])],
            )
        });

        log::debug!(
            "built {} level mesh(es), {} triangle index(es), {} line index(es)",
            levels.len(),
            levels.iter().map(|l| l.fills.indices.len()).sum::<usize>(),
            levels.iter().map(|l| l.lines.indices.len()).sum::<usize>()
        );

        Ok(Self {
            levels,
            bounds: Bounds { min, max },
        })
    }
}

fn build_level(
    level: &Level,
    footprints: &[Polygon],
    projection: &Projection,
) -> LevelMesh {
    let mut fills = BatchBuilder::default();
    let mut lines = BatchBuilder::default();

    for polygon in level.outline.iter() {
        fills.fill(polygon, projection, FLOOR);
    }
    for unit in level.units.iter() {
        let color = unit_color(unit.kind);
        for polygon in unit.shape.iter() {
            fills.fill(polygon, projection, color);
            for ring in polygon.rings.iter() {
                lines.line(ring, true, projection, WALL);
            }
        }
    }
    for ring in footprints.iter().flat_map(|p| p.rings.iter()) {
        lines.line(ring, true, projection, FOOTPRINT);
    }
    for opening in level.openings.iter() {
        lines.line(opening, false, projection, OPENING);
    }

    LevelMesh {
        ordinal: level.ordinal,
        fills: fills.finish(),
        lines: lines.finish(),
    }
}

#[derive(Default)]
struct BatchBuilder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl BatchBuilder {
    fn fill(
        &mut self,
        polygon: &Polygon,
        projection: &Projection,
        color: Rgba,
    ) {
        let has_exterior = polygon
            .rings
            .first()
            .is_some_and(|r| open_ring(r).len() >= 3);
        if !has_exterior {
            log::trace!("mesh: skipping polygon without usable exterior ring");
            return;
        }

        let base = self.vertices.len() as u32;
        let mut flat: Vec<f32> = Vec::new();
        let mut hole_starts: Vec<usize> = Vec::new();
        let mut count = 0;

        let rings = polygon
            .rings
            .iter()
            .map(|r| open_ring(r))
            .filter(|r| r.len() >= 3);
        for (i, ring) in rings.enumerate() {
            if i > 0 {
                hole_starts.push(count);
            }
            for &point in ring {
                let position = projection.project(point);
                flat.extend(position);
                self.vertices.push(Vertex { position, color });
                count += 1;
            }
        }

        match earcutr::earcut(&flat, &hole_starts, 2) {
            Ok(triangles) => self
                .indices
                .extend(triangles.into_iter().map(|i| base + i as u32)),
            Err(e) => log::warn!(
                "triangulation failed for a polygon with {} ring(s): {e:?}",
                hole_starts.len() + 1
            ),
        }
    }

    fn line(
        &mut self,
        points: &[LatLon],
        closed: bool,
        projection: &Projection,
        color: Rgba,
    ) {
        let points = if closed { open_ring(points) } else { points };
        let base = self.vertices.len() as u32;
        let count = points.len() as u32;

        self.vertices.extend(points.iter().map(|&p| Vertex {
            position: projection.project(p),
            color,
        }));
        self.indices
            .extend((1..count).flat_map(|i| [base + i - 1, base + i]));
        if closed && count >= 3 {
            self.indices.extend([base + count - 1, base]);
        }
    }

    fn finish(self) -> Batch {
        Batch {
            vertices: self.vertices.into_boxed_slice(),
            indices: self.indices.into_boxed_slice(),
        }
    }
}

/// GeoJSON rings repeat their first point at the end; drop that duplicate.
pub fn open_ring(ring: &[LatLon]) -> &[LatLon] {
    match (ring.first(), ring.last()) {
        (Some(first), Some(last)) if ring.len() > 1 && first == last => {
            &ring[..ring.len() - 1]
        }
        _ => ring,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imdf::Unit;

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
        batch.fill(polygon, &origin(), [1, 2, 3, 255]);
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
        let p: Vec<[f32; 2]> = points
            .iter()
            .map(|&(x, y)| origin().project(ll(x, y)))
            .collect();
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
        assert_eq!(std::mem::size_of::<Vertex>(), 12);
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
        batch.line(&points, true, &origin(), [0; 4]);
        assert_eq!(batch.vertices.len(), 4);
        assert_eq!(batch.indices.len(), 8);
        assert_eq!(&batch.indices[6..], &[3, 0]);

        let mut open = BatchBuilder::default();
        open.line(&points, false, &origin(), [0; 4]);
        assert_eq!(open.vertices.len(), 5);
        assert_eq!(open.indices.len(), 8);
    }

    #[test]
    fn lines_with_too_few_points_do_not_invent_segments() {
        let origin = origin();
        let mut batch = BatchBuilder::default();
        batch.line(&ring(&[]), false, &origin, [0; 4]);
        batch.line(&ring(&[(0.0, 0.0)]), false, &origin, [0; 4]);
        assert!(batch.indices.is_empty());

        batch.line(&ring(&[(0.0, 0.0), (S, 0.0)]), true, &origin, [0; 4]);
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
        let colors: Vec<_> = mesh.levels[0]
            .fills
            .vertices
            .iter()
            .map(|v| v.color)
            .collect();
        assert!(colors.contains(&FLOOR));
        assert!(colors.contains(&unit_color(UnitKind::Stairs)));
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
        assert!(matches!(
            Mesh::build(&empty, &origin()),
            Err(Error::EmptyMap)
        ));
        assert!(matches!(
            Mesh::build(&indoor(vec![], vec![]), &origin()),
            Err(Error::EmptyMap)
        ));
    }
}

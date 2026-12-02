mod batch;
use batch::BatchBuilder;
#[cfg(test)]
mod tests;
use bytemuck::{Pod, Zeroable};

use crate::error::{Error, Result};
use crate::geo::{LatLon, Projection, open_ring};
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
        [(self.min[0] + self.max[0]) / 2.0, (self.min[1] + self.max[1]) / 2.0]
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

        Ok(Self { levels, bounds: Bounds { min, max } })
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

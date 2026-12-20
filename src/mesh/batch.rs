use super::*;
#[derive(Default)]
pub(super) struct BatchBuilder {
    pub(super) vertices: Vec<Vertex>,
    pub(super) indices: Vec<u32>,
}

impl BatchBuilder {
    pub(super) fn fill(
        &mut self,
        polygon: &Polygon,
        projection: &Projection,
        color: Slot,
    ) {
        let has_exterior =
            polygon.rings.first().is_some_and(|r| open_ring(r).len() >= 3);
        if !has_exterior {
            log::trace!("mesh: skipping polygon without usable exterior ring");
            return;
        }

        let base = self.vertices.len() as u32;
        let mut flat: Vec<f32> = Vec::new();
        let mut hole_starts: Vec<usize> = Vec::new();
        let mut count = 0;

        let rings =
            polygon.rings.iter().map(|r| open_ring(r)).filter(|r| r.len() >= 3);
        for (i, ring) in rings.enumerate() {
            if i > 0 {
                hole_starts.push(count);
            }
            for &point in ring {
                let position = projection.project(point);
                flat.extend(position);
                self.vertices.push(Vertex {
                    position,
                    color: color as u32,
                    symbol_uv: [0.; 2],
                });
                count += 1;
            }
        }

        if matches!(color, Slot::Restroom | Slot::Elevator | Slot::Escalator) {
            let placement =
                crate::routing::label_placement(polygon, projection)
                    .filter(|&(_, clearance)| clearance >= 0.001);
            for vertex in &mut self.vertices[base as usize..] {
                vertex.symbol_uv =
                    placement.map_or([2.0; 2], |(center, clearance)| {
                        let radius = (0.72 * clearance).min(2.0);
                        std::array::from_fn(|i| {
                            (vertex.position[i] - center[i]) / radius
                        })
                    });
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

    pub(super) fn line(
        &mut self,
        points: &[LatLon],
        closed: bool,
        projection: &Projection,
        color: Slot,
    ) {
        let points = if closed { open_ring(points) } else { points };
        if points.len() < 2 {
            return;
        }
        let Ok(end) =
            u32::try_from(self.vertices.len().saturating_add(points.len()))
        else {
            log::warn!("mesh: skipping line that would exceed the index range");
            return;
        };
        let base = self.vertices.len() as u32;
        let count = end - base;

        self.vertices.extend(points.iter().map(|&p| Vertex {
            position: projection.project(p),
            color: color as u32,
            symbol_uv: [0.; 2],
        }));
        line_indices::append(&mut self.indices, base, count, closed);
    }

    pub(super) fn finish(self) -> Batch {
        Batch {
            vertices: self.vertices.into_boxed_slice(),
            indices: self.indices.into_boxed_slice(),
        }
    }
}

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
            let vertices = &mut self.vertices[base as usize..];
            let mut min = vertices[0].position;
            let mut max = min;
            for vertex in vertices.iter() {
                for axis in 0..2 {
                    min[axis] = min[axis].min(vertex.position[axis]);
                    max[axis] = max[axis].max(vertex.position[axis]);
                }
            }
            let bounds = Bounds { min, max };
            let [w, h] = bounds.size();
            let radius = (0.36 * w.min(h)).clamp(0.001, 2.0);
            let center = bounds.center();
            for vertex in vertices {
                vertex.symbol_uv = std::array::from_fn(|i| {
                    (vertex.position[i] - center[i]) / radius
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
        let base = self.vertices.len() as u32;
        let count = points.len() as u32;

        self.vertices.extend(points.iter().map(|&p| Vertex {
            position: projection.project(p),
            color: color as u32,
            symbol_uv: [0.; 2],
        }));
        self.indices.extend((1..count).flat_map(|i| [base + i - 1, base + i]));
        if closed && count >= 3 {
            self.indices.extend([base + count - 1, base]);
        }
    }

    pub(super) fn finish(self) -> Batch {
        Batch {
            vertices: self.vertices.into_boxed_slice(),
            indices: self.indices.into_boxed_slice(),
        }
    }
}

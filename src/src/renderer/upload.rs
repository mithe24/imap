use super::*;
impl Renderer {
    pub fn set_mesh(&mut self, mesh: &Mesh) {
        self.levels = mesh
            .levels
            .iter()
            .map(|level| GpuLevel {
                ordinal: level.ordinal,
                fills: self.upload(&level.fills),
                lines: self.upload(&level.lines),
            })
            .collect();
    }

    pub fn set_overlay(&mut self, overlay: &[LevelOverlay]) {
        log::debug!("uploading overlay for {} level(s)", overlay.len());
        self.overlay = overlay
            .iter()
            .map(|level| GpuOverlay {
                ordinal: level.ordinal,
                segments: self.upload_instances(&level.segments),
                markers: self.upload_instances(&level.markers),
            })
            .collect();
    }

    fn upload_instances<T: bytemuck::Pod>(
        &self,
        instances: &[T],
    ) -> Option<GpuInstances> {
        if instances.is_empty() {
            return None;
        }
        Some(GpuInstances {
            buffer: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("instances"),
                contents: bytemuck::cast_slice(instances),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            count: instances.len() as u32,
        })
    }

    fn upload(&self, batch: &Batch) -> Option<GpuBatch> {
        if batch.indices.is_empty() {
            return None;
        }
        Some(GpuBatch {
            vertices: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("vertices"),
                contents: bytemuck::cast_slice(&batch.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: self.device.create_buffer_init(&BufferInitDescriptor {
                label: Some("indices"),
                contents: bytemuck::cast_slice(&batch.indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            index_count: batch.indices.len() as u32,
        })
    }
}

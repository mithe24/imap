use bytemuck::{Pod, Zeroable};

use crate::mesh::Bounds;

const MIN_ZOOM: f32 = 0.005;
const MAX_ZOOM: f32 = 50.0;
const FIT_MARGIN: f32 = 0.9;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ViewUniform {
    center: [f32; 2],
    scale: [f32; 2],
}

/// `zoom` is CSS pixels per world unit (meters);
/// the viewport is in CSS pixels.
#[derive(Debug, Clone)]
pub struct Camera {
    center: [f32; 2],
    zoom: f32,
    viewport: [f32; 2],
}

impl Camera {
    pub fn new(viewport: [f32; 2]) -> Self {
        Self {
            center: [0.0, 0.0],
            zoom: 1.0,
            viewport,
        }
    }

    pub fn fit(&mut self, bounds: Bounds) {
        let [w, h] = bounds.size();
        let zoom = (self.viewport[0] / w.max(f32::EPSILON))
            .min(self.viewport[1] / h.max(f32::EPSILON))
            * FIT_MARGIN;
        self.center = bounds.center();
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Centers on `center`; `visible_width` (meters across the viewport)
    /// keeps the zoom when `None`.
    pub fn look_at(&mut self, center: [f32; 2], visible_width: Option<f32>) {
        self.center = center;
        if let Some(width) = visible_width.filter(|w| *w > 0.0) {
            self.zoom = (self.viewport[0] / width).clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn resize(&mut self, viewport: [f32; 2]) {
        self.viewport = viewport;
    }

    pub fn pan(&mut self, dx_px: f32, dy_px: f32) {
        self.center[0] -= dx_px / self.zoom;
        self.center[1] += dy_px / self.zoom;
    }

    pub fn zoom_at(&mut self, cursor_px: [f32; 2], factor: f32) {
        let before = self.screen_to_world(cursor_px);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.screen_to_world(cursor_px);
        self.center[0] += before[0] - after[0];
        self.center[1] += before[1] - after[1];
    }

    pub fn uniform(&self) -> ViewUniform {
        ViewUniform {
            center: self.center,
            scale: [
                2.0 * self.zoom / self.viewport[0],
                2.0 * self.zoom / self.viewport[1],
            ],
        }
    }

    fn screen_to_world(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.center[0] + (p[0] - self.viewport[0] / 2.0) / self.zoom,
            self.center[1] - (p[1] - self.viewport[1] / 2.0) / self.zoom,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_cursor_anchored() {
        let mut cam = Camera::new([800.0, 600.0]);
        cam.look_at([10.0, 20.0], Some(400.0));
        let cursor = [123.0, 456.0];
        let before = cam.screen_to_world(cursor);
        cam.zoom_at(cursor, 1.7);
        let after = cam.screen_to_world(cursor);
        assert!((before[0] - after[0]).abs() < 1e-3);
        assert!((before[1] - after[1]).abs() < 1e-3);
    }

    #[test]
    fn look_at_sets_visible_width() {
        let mut cam = Camera::new([800.0, 600.0]);
        cam.look_at([0.0, 0.0], Some(400.0));
        assert!((cam.zoom - 2.0).abs() < 1e-6);
    }
}

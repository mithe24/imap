use bytemuck::{Pod, Zeroable};

use crate::mesh::Bounds;

const MIN_ZOOM: f32 = 0.005;
const MAX_ZOOM: f32 = 50.0;
const FIT_MARGIN: f32 = 0.9;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ViewUniform {
    pub center: [f32; 2],
    pub scale: [f32; 2],
    pub pixel: [f32; 2],
    pub pad: [f32; 2],
}

/// `zoom` is CSS pixels per world unit (meters);
/// the viewport is in CSS pixels.
#[derive(Debug, Clone)]
pub struct Camera {
    pub center: [f32; 2],
    pub zoom: f32,
    pub viewport: [f32; 2],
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

    pub fn zoom(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    pub fn uniform(&self) -> ViewUniform {
        ViewUniform {
            center: self.center,
            scale: [
                2.0 * self.zoom / self.viewport[0],
                2.0 * self.zoom / self.viewport[1],
            ],
            pixel: [2.0 / self.viewport[0], 2.0 / self.viewport[1]],
            pad: [0.0; 2],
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

    fn camera() -> Camera {
        Camera::new([800.0, 600.0])
    }

    fn bounds(min: [f32; 2], max: [f32; 2]) -> Bounds {
        Bounds { min, max }
    }

    #[test]
    fn dragging_moves_the_map_with_the_pointer() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(800.0)); // 1 px per meter
        cam.pan(10.0, 20.0);
        assert_eq!(cam.center, [-10.0, 20.0]);
    }

    #[test]
    fn pan_distance_shrinks_as_you_zoom_in() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(400.0)); // 2 px per meter
        cam.pan(10.0, 0.0);
        assert_eq!(cam.center[0], -5.0);
    }

    #[test]
    fn zoom_keeps_the_cursor_anchored() {
        let mut cam = camera();
        cam.look_at([10.0, 20.0], Some(400.0));
        let cursor = [123.0, 456.0];
        let before = cam.screen_to_world(cursor);
        cam.zoom_at(cursor, 1.7);
        let after = cam.screen_to_world(cursor);
        assert!((before[0] - after[0]).abs() < 1e-3);
        assert!((before[1] - after[1]).abs() < 1e-3);
    }

    #[test]
    fn zoom_is_clamped_and_stops_moving_the_view_at_the_limits() {
        let mut cam = camera();
        cam.zoom_at([100.0, 100.0], 1e9);
        assert_eq!(cam.zoom, MAX_ZOOM);
        let center = cam.center;
        cam.zoom_at([100.0, 100.0], 2.0);
        assert_eq!(cam.center, center);

        cam.zoom_at([100.0, 100.0], 1e-12);
        assert_eq!(cam.zoom, MIN_ZOOM);
    }

    #[test]
    fn look_at_without_a_width_keeps_the_zoom() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(400.0));
        cam.look_at([5.0, -5.0], None);
        assert_eq!(cam.center, [5.0, -5.0]);
        assert_eq!(cam.zoom, 2.0);
    }

    #[test]
    fn look_at_ignores_widths_that_make_no_sense() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(400.0));
        for bad in [0.0, -10.0, f32::NAN] {
            cam.look_at([1.0, 1.0], Some(bad));
            assert_eq!(cam.zoom, 2.0, "{bad}");
        }
    }

    #[test]
    fn look_at_clamps_extreme_widths() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(1e-9));
        assert_eq!(cam.zoom, MAX_ZOOM);
        cam.look_at([0.0, 0.0], Some(1e12));
        assert_eq!(cam.zoom, MIN_ZOOM);
    }

    #[test]
    fn fit_centers_and_leaves_a_margin() {
        let mut cam = camera();
        // 100 x 50 around (10, 25)
        cam.fit(bounds([-40.0, 0.0], [60.0, 50.0]));
        assert_eq!(cam.center, [10.0, 25.0]);
        // width limits: 800/100
        assert!((cam.zoom - 8.0 * FIT_MARGIN).abs() < 1e-5);
    }

    #[test]
    fn fit_is_limited_by_the_tighter_axis() {
        let mut cam = camera();
        // tall: 600/100 < 800/10
        cam.fit(bounds([0.0, 0.0], [10.0, 100.0]));
        assert!((cam.zoom - 6.0 * FIT_MARGIN).abs() < 1e-5);
    }

    #[test]
    fn fit_survives_zero_sized_bounds() {
        let mut cam = camera();
        cam.fit(bounds([3.0, 4.0], [3.0, 4.0]));
        assert!(cam.zoom.is_finite());
        assert_eq!(cam.zoom, MAX_ZOOM);
        assert_eq!(cam.center, [3.0, 4.0]);
    }

    #[test]
    fn uniform_maps_world_units_to_clip_space() {
        let mut cam = camera();
        cam.look_at([10.0, 20.0], Some(400.0)); // zoom 2
        let uniform = cam.uniform();
        assert_eq!(uniform.center, [10.0, 20.0]);
        assert_eq!(uniform.scale, [4.0 / 800.0, 4.0 / 600.0]);
    }

    #[test]
    fn resizing_changes_the_scale_but_not_the_view_center() {
        let mut cam = camera();
        cam.look_at([7.0, 8.0], Some(400.0));
        let before = cam.uniform().scale;
        cam.resize([400.0, 300.0]);
        let after = cam.uniform();
        assert_eq!(after.center, [7.0, 8.0]);
        assert_eq!(after.scale, [before[0] * 2.0, before[1] * 2.0]);
    }
}

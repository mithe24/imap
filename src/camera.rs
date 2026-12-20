use bytemuck::{Pod, Zeroable};

use crate::mesh::Bounds;

mod zoom;
use zoom::bounded_zoom;
#[cfg(test)]
use zoom::{MAX_ZOOM, MIN_ZOOM};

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
        Self { center: [0.0, 0.0], zoom: 1.0, viewport }
    }

    pub fn fit(&mut self, bounds: Bounds) {
        let [w, h] = bounds.size();
        let zoom = (self.viewport[0] / w.max(f32::EPSILON))
            .min(self.viewport[1] / h.max(f32::EPSILON))
            * FIT_MARGIN;
        self.center = bounds.center();
        self.zoom = bounded_zoom(zoom, self.zoom);
    }

    /// Centers on `center`; `visible_width` (meters across the viewport)
    /// keeps the zoom when `None`.
    pub fn look_at(&mut self, center: [f32; 2], visible_width: Option<f32>) {
        self.center = center;
        if let Some(width) = visible_width.filter(|w| *w > 0.0) {
            self.zoom = bounded_zoom(self.viewport[0] / width, self.zoom);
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
        self.zoom(factor);
        let after = self.screen_to_world(cursor_px);
        self.center[0] += before[0] - after[0];
        self.center[1] += before[1] - after[1];
    }

    pub fn zoom(&mut self, factor: f32) {
        self.zoom = bounded_zoom(self.zoom * factor, self.zoom);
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

    pub fn screen_to_world(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.center[0] + (p[0] - self.viewport[0] / 2.0) / self.zoom,
            self.center[1] - (p[1] - self.viewport[1] / 2.0) / self.zoom,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn camera() -> Camera {
        Camera::new([800.0, 600.0])
    }

    fn bounds(min: [f32; 2], max: [f32; 2]) -> Bounds {
        Bounds { min, max }
    }

    #[test]
    fn zoom_keeps_the_cursor_anchored_at_each_zoom_limit() {
        let cursor = [123.0, 456.0];
        for (factor, expected) in
            [(1e-12, MIN_ZOOM), (2.0, 4.0), (1e9, MAX_ZOOM)]
        {
            let mut cam = camera();
            cam.look_at([10.0, 20.0], Some(400.0));
            let before = cam.screen_to_world(cursor);
            cam.zoom_at(cursor, factor);
            assert_eq!(cam.zoom, expected);
            let after = cam.screen_to_world(cursor);
            for (a, b) in before.into_iter().zip(after) {
                assert!((a - b).abs() < 0.01, "{a} vs {b}");
            }
        }
    }

    #[test]
    fn look_at_keeps_zoom_when_no_positive_width_is_given() {
        let mut cam = camera();
        cam.look_at([0.0, 0.0], Some(400.0));
        for width in [None, Some(0.0), Some(-1.0), Some(f32::NAN)] {
            cam.look_at([5.0, -5.0], width);
            assert_eq!(cam.center, [5.0, -5.0]);
            assert_eq!(cam.zoom, 2.0);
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
    fn fit_survives_zero_sized_bounds() {
        let mut cam = camera();
        cam.fit(bounds([3.0, 4.0], [3.0, 4.0]));
        assert_eq!(cam.zoom, MAX_ZOOM);
        assert_eq!(cam.center, [3.0, 4.0]);
    }

    #[test]
    fn view_scale_tracks_viewport_size() {
        let mut cam = camera();
        cam.look_at([7.0, 8.0], Some(400.0));
        assert_eq!(cam.uniform().scale, [4.0 / 800.0, 4.0 / 600.0]);
        cam.resize([400.0, 300.0]);
        let uniform = cam.uniform();
        assert_eq!(uniform.center, [7.0, 8.0]);
        assert_eq!(uniform.scale, [4.0 / 400.0, 4.0 / 300.0]);
    }

    #[test]
    fn fit_uses_the_tighter_axis_and_leaves_a_margin() {
        for (max, expected_zoom) in [([100.0, 50.0], 8.0), ([50.0, 100.0], 6.0)]
        {
            let mut cam = camera();
            cam.fit(bounds([0.0, 0.0], max));
            assert_eq!(cam.center, max.map(|v| v / 2.0));
            assert_eq!(cam.zoom, expected_zoom * FIT_MARGIN);
        }
    }

    proptest! {
        #[test]
        fn dragging_keeps_the_grabbed_point_under_the_pointer(
            viewport in prop::array::uniform2(200.0_f32..2000.0),
            cursor in prop::array::uniform2(0.0_f32..1000.0),
            delta in prop::array::uniform2(-200.0_f32..200.0),
            width in 50.0_f32..2000.0,
        ) {
            let mut cam = Camera::new(viewport);
            cam.look_at([20.0, -30.0], Some(width));
            let before = cam.screen_to_world(cursor);
            cam.pan(delta[0], delta[1]);
            let after = cam.screen_to_world([
                cursor[0] + delta[0],
                cursor[1] + delta[1]
            ]);
            for axis in 0..2 {
                prop_assert!((before[axis] - after[axis]).abs() < 0.002);
            }
        }
    }
}

use wasm_bindgen::JsValue;
use web_sys::HtmlCanvasElement;

use crate::camera::Camera;
use crate::error::{Error, Result};
use crate::geo::{self, LatLon, Projection};
use crate::imdf::Indoor;
use crate::mesh::{Bounds, Mesh};
use crate::renderer::Renderer;

pub struct State {
    pub renderer: Renderer,
    pub camera: Camera,
    pub canvas: HtmlCanvasElement,
    projection: Option<Projection>,
    levels: Box<[i32]>,
    level: i32,
}

impl State {
    pub fn new(
        renderer: Renderer,
        camera: Camera,
        canvas: HtmlCanvasElement,
    ) -> Self {
        Self {
            renderer,
            camera,
            canvas,
            projection: None,
            levels: Box::default(),
            level: 0,
        }
    }

    pub fn redraw(&self) {
        if let Err(e) = self.renderer.render(&self.camera, self.level) {
            web_sys::console::error_1(&JsValue::from(e));
        }
    }

    pub fn resize(&mut self) {
        let viewport = sync_canvas_size(&self.canvas);
        log::debug!("resize to {}x{} css px", viewport[0], viewport[1]);
        self.renderer
            .resize(self.canvas.width(), self.canvas.height());
        self.camera.resize(viewport);
        self.redraw();
    }

    pub fn levels(&self) -> &[i32] {
        &self.levels
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    pub fn set_indoor(&mut self, indoor: &Indoor) -> Result<()> {
        let origin = geo::center_of(indoor.points()).ok_or(Error::EmptyMap)?;
        let projection = Projection::centered_on(origin);
        let mesh = Mesh::build(indoor, &projection)?;

        self.levels = indoor.levels.iter().map(|l| l.ordinal).collect();
        self.level = if self.levels.contains(&0) {
            0
        } else {
            self.levels[0]
        };
        self.renderer.set_mesh(&mesh);
        self.camera.fit(mesh.bounds);
        self.projection = Some(projection);
        self.redraw();
        Ok(())
    }

    pub fn set_level(&mut self, ordinal: i32) -> Result<()> {
        if !self.levels.contains(&ordinal) {
            return Err(Error::UnknownLevel(ordinal));
        }
        self.level = ordinal;
        self.redraw();
        Ok(())
    }

    pub fn center_on(
        &mut self,
        at: LatLon,
        visible_width: Option<f32>,
    ) -> Result<()> {
        let projection = self.projection.ok_or(Error::NoMapData)?;
        self.camera.look_at(projection.project(at), visible_width);
        self.redraw();
        Ok(())
    }

    pub fn fit_bounds(
        &mut self,
        south_west: LatLon,
        north_east: LatLon,
    ) -> Result<()> {
        let projection = self.projection.ok_or(Error::NoMapData)?;
        self.camera.fit(Bounds {
            min: projection.project(south_west),
            max: projection.project(north_east),
        });
        self.redraw();
        Ok(())
    }
}

/// Matches the canvas backing store to its CSS size times the device pixel
/// ratio. Returns the CSS size, which is the camera's coordinate space.
pub fn sync_canvas_size(canvas: &HtmlCanvasElement) -> [f32; 2] {
    let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
    let (w, h) = (canvas.client_width().max(1), canvas.client_height().max(1));
    canvas.set_width((w as f64 * dpr) as u32);
    canvas.set_height((h as f64 * dpr) as u32);
    [w as f32, h as f32]
}

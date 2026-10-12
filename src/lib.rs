mod camera;
mod error;
mod geo;
mod imdf;
mod input;
mod mesh;
mod renderer;
mod state;

use std::{cell::RefCell, rc::Rc};

use wasm_bindgen::{JsValue, prelude::wasm_bindgen};
use web_sys::HtmlCanvasElement;

use camera::Camera;
use error::{Error, Result};
use geo::LatLon;
use input::Listener;
use renderer::Renderer;
use state::State;

/// A pannable, zoomable map drawn with wgpu onto a canvas.
/// Call `free()` to detach its event listeners.
#[wasm_bindgen]
pub struct MapView {
    state: Rc<RefCell<State>>,
    _listeners: Box<[Listener]>,
}

impl MapView {
    async fn init(canvas: HtmlCanvasElement) -> Result<Self> {
        let window = web_sys::window().ok_or(Error::Dom("window"))?;
        let viewport = state::sync_canvas_size(&canvas);
        let renderer = Renderer::new(canvas.clone()).await?;

        let state = Rc::new(RefCell::new(State::new(
            renderer,
            Camera::new(viewport),
            canvas.clone(),
        )));
        let listeners = input::attach(&canvas, &window, &state)?;
        state.borrow().redraw();

        Ok(Self {
            state,
            _listeners: listeners,
        })
    }
}

#[wasm_bindgen]
impl MapView {
    pub async fn create(
        canvas: HtmlCanvasElement,
    ) -> std::result::Result<MapView, JsValue> {
        Self::init(canvas).await.map_err(JsValue::from)
    }

    /// Loads IMDF GeoJSON files (level, unit, opening, building) and fits the
    /// view to them. Pass every file's text in one array; a single combined
    /// collection also works.
    #[wasm_bindgen(js_name = setImdf)]
    pub fn set_imdf(
        &self,
        files: Vec<String>,
    ) -> std::result::Result<(), JsValue> {
        let indoor = imdf::parse(&files)?;
        Ok(self.state.borrow_mut().set_indoor(&indoor)?)
    }

    /// Level ordinals present in the loaded data, ascending.
    pub fn levels(&self) -> Vec<i32> {
        self.state.borrow().levels().to_vec()
    }

    /// The ordinal currently drawn.
    pub fn level(&self) -> i32 {
        self.state.borrow().level()
    }

    #[wasm_bindgen(js_name = setLevel)]
    pub fn set_level(&self, ordinal: i32) -> std::result::Result<(), JsValue> {
        Ok(self.state.borrow_mut().set_level(ordinal)?)
    }

    /// Centers on a location; `visibleWidthMeters` also sets the zoom when
    /// given.
    #[wasm_bindgen(js_name = centerOn)]
    pub fn center_on(
        &self,
        lat: f64,
        lon: f64,
        visible_width_meters: Option<f64>,
    ) -> std::result::Result<(), JsValue> {
        let width = visible_width_meters.map(|w| w as f32);
        Ok(self
            .state
            .borrow_mut()
            .center_on(LatLon { lat, lon }, width)?)
    }

    #[wasm_bindgen(js_name = fitBounds)]
    pub fn fit_bounds(
        &self,
        south: f64,
        west: f64,
        north: f64,
        east: f64,
    ) -> std::result::Result<(), JsValue> {
        let sw = LatLon {
            lat: south,
            lon: west,
        };
        let ne = LatLon {
            lat: north,
            lon: east,
        };
        Ok(self.state.borrow_mut().fit_bounds(sw, ne)?)
    }

    /// Re-syncs with the canvas size; needed when the canvas resizes without
    /// the window resizing.
    pub fn resize(&self) {
        self.state.borrow_mut().resize();
    }
}

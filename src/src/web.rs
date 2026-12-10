use std::{cell::RefCell, rc::Rc};

use wasm_bindgen::{JsValue, prelude::wasm_bindgen};
use web_sys::HtmlCanvasElement;

use crate::camera::Camera;
use crate::error::{Error, Result};
use crate::geo::LatLon;
use crate::input::Listener;
use crate::overlay::Location;
use crate::renderer::Renderer;
use crate::state::State;
use crate::{imdf, input, logging, state};

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
    logging::install();
}

/// Sets log verbosity: `off`, `error`, `warn`, `info`, `debug` or `trace`.
/// `app` applies to this library; `dependencies` (wgpu, naga, ...) is left
/// unchanged when omitted.
/// Defaults are `info` and `warn`.
#[wasm_bindgen(js_name = setLogLevel)]
pub fn set_log_level(
    app: &str,
    dependencies: Option<String>,
) -> std::result::Result<(), JsValue> {
    let app = logging::parse_level(app)?;
    let dependencies =
        dependencies.as_deref().map(logging::parse_level).transpose()?;
    logging::set_levels(app, dependencies);
    Ok(())
}

/// A pannable, zoomable map drawn with wgpu onto a canvas.
/// Call `free()` to detach its event listeners.
#[wasm_bindgen]
pub struct MapView {
    state: Rc<RefCell<State>>,
    hooks: Rc<RefCell<input::RoomHooks>>,
    _listeners: Box<[Listener]>,
}

impl MapView {
    async fn init(canvas: HtmlCanvasElement) -> Result<Self> {
        let window = web_sys::window().ok_or(Error::Dom("window"))?;
        let viewport = state::sync_canvas_size(&canvas);
        log::debug!(
            "creating map on a {}x{} css px canvas",
            viewport[0],
            viewport[1]
        );
        let renderer = Renderer::new(canvas.clone()).await?;

        let state = Rc::new(RefCell::new(State::new(
            renderer,
            Camera::new(viewport),
            canvas.clone(),
        )));
        let hooks = Rc::default();
        let listeners = input::attach(&canvas, &window, &state, &hooks)?;
        state.borrow_mut().redraw();

        Ok(Self { state, hooks, _listeners: listeners })
    }
}

#[wasm_bindgen]
impl MapView {
    pub async fn create(
        canvas: HtmlCanvasElement,
    ) -> std::result::Result<MapView, JsValue> {
        Self::init(canvas).await.map_err(JsValue::from)
    }

    /// Calls callback({ roomId, ordinal }) on a room click or tap.
    #[wasm_bindgen(js_name = onRoomClick)]
    pub fn on_room_click(&self, callback: js_sys::Function) -> u32 {
        self.hooks.borrow_mut().register(callback)
    }

    /// Removes the registration returned by onRoomClick.
    #[wasm_bindgen(js_name = offRoomClick)]
    pub fn off_room_click(&self, handle: u32) -> bool {
        self.hooks.borrow_mut().callbacks.remove(&handle).is_some()
    }

    /// Loads IMDF GeoJSON files (level, unit, opening, building) and fits
    /// the view to them. Pass every file's text in one array;
    /// a single combined collection also works.
    #[wasm_bindgen(js_name = setImdf)]
    pub fn set_imdf(
        &self,
        files: Vec<String>,
    ) -> std::result::Result<(), JsValue> {
        let indoor = imdf::parse(&files).map_err(Error::from)?;
        Ok(self.state.borrow_mut().set_indoor(&indoor)?)
    }

    #[wasm_bindgen(js_name = setColorScheme)]
    pub fn set_color_scheme(&self, scheme: JsValue) -> Result<(), JsValue> {
        if !scheme.is_object() || js_sys::Array::is_array(&scheme) {
            return Err("expected a color scheme object".into());
        }
        let object = js_sys::Object::from(scheme);
        let mut palette = crate::palette::Palette::default();
        for key in js_sys::Object::keys(&object) {
            let name = key.as_string().unwrap();
            let value = js_sys::Reflect::get(&object, &key)?
                .as_string()
                .ok_or_else(|| format!("expected #RRGGBB for '{name}'"))?;
            palette.set(&name, &value)?;
        }
        let mut state = self.state.borrow_mut();
        state.renderer.set_palette(&palette);
        state.redraw();
        Ok(())
    }

    #[wasm_bindgen(js_name = setRoomAttention)]
    pub fn set_room_attention(
        &self,
        id: &str,
        level: Option<String>,
    ) -> Result<(), JsValue> {
        let slot = attention_slot(level.as_deref())?;
        Ok(self.state.borrow_mut().set_attention([(id.to_owned(), slot)])?)
    }

    #[wasm_bindgen(js_name = setRoomAttentionBatch)]
    pub fn set_room_attention_batch(
        &self,
        #[wasm_bindgen(
            unchecked_param_type = "ReadonlyArray<readonly [string, 'low' | 'med' | 'high' | null]>"
        )]
        entries: JsValue,
    ) -> Result<(), JsValue> {
        use wasm_bindgen::JsCast;
        let entries = entries
            .dyn_into::<js_sys::Array>()
            .map_err(|_| "expected a list of room attention pairs")?;
        let mut updates = Vec::with_capacity(entries.length() as usize);
        for entry in entries {
            let pair = entry
                .dyn_into::<js_sys::Array>()
                .map_err(|_| "expected [roomId, level]")?;
            if pair.length() != 2 {
                return Err("expected [roomId, level]".into());
            }
            let id =
                pair.get(0).as_string().ok_or("expected a room ID string")?;
            let value = pair.get(1);
            let slot = if value.is_null() {
                None
            } else {
                let level = value
                    .as_string()
                    .ok_or("expected low, med, high, or null")?;
                attention_slot(Some(&level))?
            };
            updates.push((id, slot));
        }
        Ok(self.state.borrow_mut().set_attention(updates)?)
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

    /// Centers on a location; `visibleWidthMeters` also sets the zoom
    /// when given.
    #[wasm_bindgen(js_name = centerOn)]
    pub fn center_on(
        &self,
        lat: f64,
        lon: f64,
        visible_width_meters: Option<f64>,
    ) -> std::result::Result<(), JsValue> {
        let width = visible_width_meters.map(|w| w as f32);
        Ok(self.state.borrow_mut().center_on(LatLon { lat, lon }, width)?)
    }

    #[wasm_bindgen(js_name = fitBounds)]
    pub fn fit_bounds(
        &self,
        south: f64,
        west: f64,
        north: f64,
        east: f64,
    ) -> std::result::Result<(), JsValue> {
        let sw = LatLon { lat: south, lon: west };
        let ne = LatLon { lat: north, lon: east };
        Ok(self.state.borrow_mut().fit_bounds(sw, ne)?)
    }

    /// Shows (or moves) a location marker, such as the users' current
    /// position.
    /// `ordinal` is the level it is on; `id` is yours to choose and reuse when
    /// it moves.
    #[wasm_bindgen(js_name = setLocation)]
    pub fn set_location(&self, id: &str, lat: f64, lon: f64, ordinal: i32) {
        let location = Location {
            id: id.into(),
            position: LatLon { lat, lon },
            ordinal,
        };
        self.state.borrow_mut().set_location(location);
    }

    // Returns whether a location with that id existed.
    #[wasm_bindgen(js_name = removeLocation)]
    pub fn remove_location(&self, id: &str) -> bool {
        self.state.borrow_mut().remove_location(id)
    }

    #[wasm_bindgen(js_name = clearLocations)]
    pub fn clear_locations(&self) {
        self.state.borrow_mut().clear_locations();
    }

    /// Draws the route between two rooms (by unit id) and returns its length
    /// in meters.
    /// Also switches to the level the route starts on.
    #[wasm_bindgen(js_name = routeBetweenRooms)]
    pub fn route_between_rooms(
        &self,
        from: &str,
        to: &str,
    ) -> std::result::Result<f64, JsValue> {
        let length = self.state.borrow_mut().route_between_rooms(from, to)?;
        Ok(f64::from(length))
    }

    /// Draws the route between from a location added with `setLocation` and
    /// a room (by unit id).
    /// Returns distance in meters.
    /// Also switches to the level the route starts on.
    #[wasm_bindgen(js_name = routeFromLocation)]
    pub fn route_from_location(
        &self,
        location_id: &str,
        to: &str,
    ) -> std::result::Result<f64, JsValue> {
        let length =
            self.state.borrow_mut().route_from_location(location_id, to)?;
        Ok(f64::from(length))
    }

    /// Clears any routes currently being drawn.
    #[wasm_bindgen(js_name = clearRoute)]
    pub fn clear_route(&self) {
        self.state.borrow_mut().clear_route();
    }

    /// Re-syncs with the canvas size; needed when the canvas resizes
    /// without the window resizing.
    pub fn resize(&self) {
        self.state.borrow_mut().resize();
    }

    /// Sets the camera zoom level by multiplying the current zoom by `factor`.
    ///
    /// Zooming is performed relative to the center of the viewport.
    /// The resulting zoom is clamped to the camera's
    /// minimum and maximum limits.
    #[wasm_bindgen(js_name = setZoom)]
    pub fn set_zoom(&self, factor: f32) -> Result<(), JsValue> {
        if !factor.is_finite() {
            return Err("zoom factor must be finite".into());
        }
        self.state.borrow_mut().set_zoom(factor);
        Ok(())
    }
}

fn attention_slot(
    level: Option<&str>,
) -> Result<Option<crate::palette::Slot>, JsValue> {
    use crate::palette::Slot;
    match level {
        None => Ok(None),
        Some("low") => Ok(Some(Slot::Low)),
        Some("med") => Ok(Some(Slot::Med)),
        Some("high") => Ok(Some(Slot::High)),
        _ => Err("expected low, med, high, or null".into()),
    }
}

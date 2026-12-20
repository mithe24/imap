use crate::overlay::Marker;
use crate::palette::Slot;
use std::collections::BTreeMap;
use web_sys::HtmlCanvasElement;

use crate::camera::Camera;
use crate::error::{Error, Result};
use crate::geo::{self, LatLon, Projection};
use crate::imdf::Indoor;
use crate::mesh::{Bounds, Mesh};
use crate::overlay::{self, Location};
use crate::renderer::Renderer;
use crate::routing::{Endpoint, Graph, Route};

pub struct State {
    pub renderer: Renderer,
    pub camera: Camera,
    pub canvas: HtmlCanvasElement,
    projection: Option<Projection>,
    levels: Box<[i32]>,
    level: i32,
    graph: Option<Graph>,
    locations: Vec<Location>,
    attention: BTreeMap<String, (i32, Marker)>,
    route: Option<Route>,
}

impl State {
    pub fn new(
        renderer: Renderer,
        camera: Camera,
        canvas: HtmlCanvasElement,
    ) -> Self {
        log::debug!("initializing map state");
        Self {
            renderer,
            camera,
            canvas,
            projection: None,
            levels: Box::default(),
            level: 0,
            graph: None,
            locations: Vec::new(),
            attention: BTreeMap::new(),
            route: None,
        }
    }

    pub fn redraw(&mut self) {
        log::trace!("redrawing level {}", self.level);
        if let Err(e) =
            self.renderer.render(&self.camera, self.level, &self.canvas)
        {
            log::error!("failed to draw level {}: {e}", self.level);
        }
    }

    pub fn set_zoom(&mut self, factor: f32) {
        self.camera.zoom(factor);
        self.redraw();
    }

    pub fn resize(&mut self) {
        let viewport = sync_canvas_size(&self.canvas);
        log::debug!("resize to {}x{} css px", viewport[0], viewport[1]);
        self.renderer.resize(self.canvas.width(), self.canvas.height());
        self.camera.resize(viewport);
        self.redraw();
    }

    pub fn room_at(&self, pixel: [f32; 2]) -> Option<(i32, String)> {
        log::trace!(
            "looking up room at pixel {pixel:?} on level {}",
            self.level
        );
        let point = self.camera.screen_to_world(pixel);
        let id = self.graph.as_ref()?.room_at(self.level, point)?;
        Some((self.level, id.to_owned()))
    }

    pub fn levels(&self) -> &[i32] {
        log::trace!("available levels: {:?}", self.levels);
        &self.levels
    }

    pub fn level(&self) -> i32 {
        log::trace!("current level: {}", self.level);
        self.level
    }

    pub fn set_indoor(&mut self, indoor: &Indoor) -> Result<()> {
        let origin = geo::center_of(indoor.points()).ok_or(Error::EmptyMap)?;
        let projection = Projection::centered_on(origin);
        let mesh = Mesh::build(indoor, &projection)?;

        self.levels = indoor.ordinals();
        self.level = indoor.default_ordinal();
        log::info!("showing level {} of {:?}", self.level, self.levels);
        self.renderer.set_mesh(&mesh);
        self.camera.fit(mesh.bounds);
        self.graph = Some(Graph::build(indoor, &projection));
        self.projection = Some(projection);
        self.attention.clear();
        self.route = None;
        self.refresh_overlay();
        self.redraw();
        Ok(())
    }

    pub fn set_level(&mut self, ordinal: i32) -> Result<()> {
        if !self.levels.contains(&ordinal) {
            return Err(Error::UnknownLevel(ordinal));
        }
        log::debug!("switching to level {ordinal}");
        self.level = ordinal;
        self.redraw();
        Ok(())
    }

    pub fn set_attention(
        &mut self,
        updates: impl IntoIterator<Item = (String, Option<Slot>)>,
    ) -> Result<()> {
        let mut resolved = Vec::new();
        for (id, slot) in updates {
            let (level, position) = self
                .graph
                .as_ref()
                .ok_or(Error::NoMapData)?
                .room_center(&id)?;
            let marker = slot.map(|slot| {
                (level, Marker { position, color: slot as u32, radius: 12.0 })
            });
            resolved.push((id, marker));
        }
        if resolved.is_empty() {
            return Ok(());
        }
        for (id, marker) in resolved {
            if let Some(marker) = marker {
                self.attention.insert(id, marker);
            } else {
                self.attention.remove(&id);
            }
        }
        self.refresh_overlay();
        self.redraw();
        Ok(())
    }

    pub fn set_location(&mut self, location: Location) {
        log::debug!(
            "location `{}` on level {} at {:.6}, {:.6}",
            location.id,
            location.ordinal,
            location.position.lat,
            location.position.lon
        );
        match self.locations.iter_mut().find(|l| l.id == location.id) {
            Some(existing) => *existing = location,
            None => self.locations.push(location),
        }
        self.refresh_overlay();
        self.redraw();
    }

    pub fn remove_location(&mut self, id: &str) -> bool {
        let before = self.locations.len();
        self.locations.retain(|l| &*l.id != id);
        let removed = self.locations.len() != before;
        log::debug!("remove location `{id}`: removed={removed}");
        if removed {
            self.refresh_overlay();
            self.redraw();
        }
        removed
    }

    pub fn clear_locations(&mut self) {
        log::debug!("cleared locations");
        self.locations.clear();
        self.refresh_overlay();
        self.redraw();
    }

    pub fn route_between_rooms(&mut self, from: &str, to: &str) -> Result<f32> {
        log::debug!("routing from room `{from}` to room `{to}`");
        let route = self
            .graph
            .as_ref()
            .ok_or(Error::NoMapData)?
            .route(Endpoint::Room(from), Endpoint::Room(to))?;
        Ok(self.show_route(route))
    }

    pub fn route_from_location(
        &mut self,
        location_id: &str,
        to: &str,
    ) -> Result<f32> {
        let projection = self.projection.ok_or(Error::NoMapData)?;
        log::debug!("routing from location `{location_id}` to room `{to}`");
        let location = self
            .locations
            .iter()
            .find(|l| &*l.id == location_id)
            .ok_or_else(|| {
                let known: Vec<&str> =
                    self.locations.iter().map(|l| &*l.id).collect();
                log::warn!(
                    "no location `{location_id}`; known locations: {known:?}"
                );
                Error::UnknownLocation(location_id.into())
            })?;
        let start = Endpoint::Point {
            ordinal: location.ordinal,
            position: projection.project(location.position),
        };
        let route = self
            .graph
            .as_ref()
            .ok_or(Error::NoMapData)?
            .route(start, Endpoint::Room(to))?;
        Ok(self.show_route(route))
    }

    pub fn clear_route(&mut self) {
        if self.route.take().is_some() {
            log::debug!("cleared route");
            self.refresh_overlay();
            self.redraw();
        }
    }

    fn show_route(&mut self, route: Route) -> f32 {
        let length = route.length;
        log::info!(
            "route found: {length:.1} m over {} level(s)",
            route.legs.len()
        );
        if let Some(first) = route.legs.first() {
            self.level = first.ordinal;
        }
        self.route = Some(route);
        self.refresh_overlay();
        self.redraw();
        length
    }

    fn refresh_overlay(&mut self) {
        let Some(projection) = self.projection else {
            return;
        };
        let overlay = overlay::build(
            &self.locations,
            self.route.as_ref(),
            &projection,
            &self.levels,
            self.attention.values().copied(),
        );
        log::trace!("uploading overlays for {} levels", overlay.len());
        self.renderer.set_overlay(&overlay);
    }

    pub fn center_on(
        &mut self,
        at: LatLon,
        visible_width: Option<f32>,
    ) -> Result<()> {
        let projection = self.projection.ok_or(Error::NoMapData)?;
        log::debug!(
            "centering on {at:?}, requested width in meters: {visible_width:?}"
        );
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
        log::debug!("fitting bounds from {south_west:?} to {north_east:?}");
        self.camera.fit(Bounds {
            min: projection.project(south_west),
            max: projection.project(north_east),
        });
        self.redraw();
        Ok(())
    }
}

pub fn sync_canvas_size(canvas: &HtmlCanvasElement) -> [f32; 2] {
    let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
    let (w, h) = (canvas.client_width().max(1), canvas.client_height().max(1));
    canvas.set_width((w as f64 * dpr) as u32);
    canvas.set_height((h as f64 * dpr) as u32);
    [w as f32, h as f32]
}

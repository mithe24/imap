use thiserror::Error;
use wasm_bindgen::JsValue;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid GeoJSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(
        "levels found but no coordinates could be read: {features} feature(s), \
         {with_geometry} with geometry, {polygons} Polygon(s); coordinates must be [lon, lat] arrays"
    )]
    NoCoordinates {
        features: usize,
        with_geometry: usize,
        polygons: usize,
    },
    #[error("map contains no drawable geometry")]
    EmptyMap,
    #[error(
        "no usable level: found {levels} level feature(s) among {features} feature(s); \
         a level needs an `id` and an integer `properties.ordinal`"
    )]
    NoLevels { levels: usize, features: usize },
    #[error("no map data loaded yet")]
    NoMapData,
    #[error("unknown level ordinal {0}")]
    UnknownLevel(i32),
    #[error("missing or unusable DOM item: {0}")]
    Dom(&'static str),
    #[error("could not create surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("no suitable GPU adapter: {0}")]
    RequestAdapter(#[from] wgpu::RequestAdapterError),
    #[error("surface is not supported by the adapter")]
    UnsupportedSurface,
    #[error("could not acquire device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("surface validation error while acquiring frame")]
    SurfaceValidation,
}

impl From<Error> for JsValue {
    fn from(e: Error) -> Self {
        JsValue::from_str(&e.to_string())
    }
}

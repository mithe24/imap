use thiserror::Error;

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
    #[cfg(target_arch = "wasm32")]
    #[error("could not create surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("no suitable GPU adapter: {0}")]
    #[cfg(target_arch = "wasm32")]
    RequestAdapter(#[from] wgpu::RequestAdapterError),
    #[error("surface is not supported by the adapter")]
    UnsupportedSurface,
    #[error("could not acquire device: {0}")]
    #[cfg(target_arch = "wasm32")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("surface validation error while acquiring frame")]
    SurfaceValidation,
    #[error("invalid log level: {0}")]
    InvalidLogLevel(Box<str>),
    #[error("no walkable route between the two places")]
    NoRoute,
    #[error("unknown room id `{0}`")]
    UnknownRoom(Box<str>),
    #[error("unknown location id `{0}`")]
    UnknownLocation(Box<str>),
    #[error("the point on level {ordinal} is not inside any unit")]
    NotInsideAnyUnit { ordinal: i32 },
}

#[cfg(target_arch = "wasm32")]
impl From<Error> for wasm_bindgen::JsValue {
    fn from(e: Error) -> Self {
        wasm_bindgen::JsValue::from_str(&e.to_string())
    }
}

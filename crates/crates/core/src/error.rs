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
    NoCoordinates { features: usize, with_geometry: usize, polygons: usize },
    #[error(
        "no usable level: found {levels} level feature(s) among {features} feature(s); \
         a level needs an `id` and an integer `properties.ordinal`"
    )]
    NoLevels { levels: usize, features: usize },
    #[error("no walkable route between the two places")]
    NoRoute,
    #[error("unknown room id `{0}`")]
    UnknownRoom(Box<str>),
    #[error("the point on level {ordinal} is not inside any unit")]
    NotInsideAnyUnit { ordinal: i32 },
}

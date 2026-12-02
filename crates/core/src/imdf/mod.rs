//! Reads Apple's Indoor Mapping Data Format (IMDF): GeoJSON features tagged
//! with `feature_type`.
//!
//! Supported types: `level`, `unit`, `opening` and `building`.
//! Units and openings join their level through `level_id`.
//! Everything else is ignored.

mod model;
mod parse;
pub use model::{Indoor, Level, Polygon, Unit, UnitKind};
pub use parse::parse;
#[cfg(test)]
mod tests;

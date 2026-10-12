//! Reads Apple's Indoor Mapping Data Format (IMDF): GeoJSON features tagged
//! with `feature_type`.
//!
//! Supported types: `level`, `unit`, `opening` and `building`.
//! Units and openings join their level through `level_id`.
//! Everything else is ignored.

use serde::Deserialize;

use crate::{
    error::{Error, Result},
    geo::LatLon,
};

type Position = Box<[f64]>;
type Ring = Box<[Position]>;

#[derive(Debug, Deserialize)]
struct Collection {
    features: Box<[Feature]>,
}

#[derive(Debug, Deserialize)]
struct Feature {
    id: Option<Box<str>>,
    feature_type: Option<Box<str>>,
    geomeetry: Option<Geometry>,
    properties: Option<Properties>,
}

#[derive(Debug, Deserialize)]
struct Properties {
    ordinal: Option<i32>,
    category: Option<Box<str>>,
    level_id: Option<Box<str>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Box<[Ring]>),
    MultiPolygon(Box<[Box<[Ring]>]>),
    LineString(Box<[Position]>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone)]
pub struct Polygon {
    /// The first ring is the exterior, any others are holes
    pub rings: Box<[Box<[LatLon]>]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Room,
    Walkway,
    Stairs,
    Elevator,
    Escalator,
    Restroom,
    Other,
}

impl UnitKind {
    fn from_category(category: &str) -> Self {
        match category {
            "room" => Self::Room,
            "walkway" => Self::Walkway,
            "stairs" => Self::Stairs,
            "elevator" => Self::Elevator,
            "escalator" => Self::Escalator,
            "restroom" => Self::Restroom,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub kind: UnitKind,
    pub shape: Box<[Polygon]>,
}

#[derive(Debug, Clone)]
pub struct Level {
    pub ordinal: i32,
    pub outline: Box<[Polygon]>,
    pub units: Box<[Unit]>,
    pub openings: Box<[Box<[LatLon]>]>,
}

#[derive(Debug, Clone)]
pub struct Indoor {
    pub levels: Box<[Level]>,
    pub footprints: Box<[Polygon]>,
}

impl Indoor {
    pub fn points(&self) -> impl Iterator<Item = LatLon> + '_ {
        let on_levels = self.levels.iter().flat_map(|level| {
            level
                .outline
                .iter()
                .chain(level.units.iter().flat_map(|u| u.shape.iter()))
                .flat_map(polygon_points)
                .chain(level.openings.iter().flat_map(|o| o.iter().copied()))
        });
        on_levels.chain(self.footprints.iter().flat_map(polygon_points))
    }
}

fn polygon_points(polygon: &Polygon) -> impl Iterator<Item = LatLon> + '_ {
    polygon.rings.iter().flat_map(|ring| ring.iter().copied())
}

fn latlon(position: &[f64]) -> Option<LatLon> {
    match position {
        [lon, lat, ..] => Some(LatLon {
            lat: *lat,
            lon: *lon,
        }),
        _ => None,
    }
}

fn line(positions: &[Position]) -> Box<[LatLon]> {
    positions.iter().filter_map(|p| latlon(p)).collect()
}

fn polygon(rings: &[Ring]) -> Polygon {
    Polygon {
        rings: rings.iter().map(|r| line(r)).collect(),
    }
}

impl Geometry {
    fn polygons(&self) -> Box<[Polygon]> {
        match self {
            Self::Polygon(rings) => Box::new([polygon(rings)]),
            Self::MultiPolygon(polygons) => {
                polygons.iter().map(|p| polygon(p)).collect()
            }
            _ => Box::default(),
        }
    }

    fn line(&self) -> Option<Box<[LatLon]>> {
        match self {
            Self::LineString(positions) => Some(line(positions)),
            _ => None,
        }
    }
}

impl Feature {
    fn kind(&self) -> &str {
        self.feature_type.as_deref().unwrap_or_default()
    }

    fn props(&self) -> Option<&Properties> {
        self.properties.as_ref()
    }

    fn level_id(&self) -> Option<&str> {
        self.props()?.level_id.as_deref()
    }

    fn polygons(&self) -> Box<[Polygon]> {
        self.geomeetry
            .as_ref()
            .map(Geometry::polygons)
            .unwrap_or_default()
    }
}

/// Parses one or more IMDF GeoJSON files
pub fn parse<S: AsRef<str>>(files: &[S]) -> Result<Indoor> {
    let collections = files
        .iter()
        .map(|file| serde_json::from_str::<Collection>(file.as_ref()))
        .collect::<Result<Box<[Collection]>, serde_json::Error>>()?;
    let features: Box<[&Feature]> =
        collections.iter().flat_map(|c| c.features.iter()).collect();

    let mut levels = features
        .iter()
        .filter(|f| f.kind() == "level")
        .filter_map(|level| {
            let id = level.id.as_deref()?;
            let ordinal = level.props()?.ordinal?;
            let on_level = |kind: &'static str| {
                features.iter().filter(move |f| {
                    f.kind() == kind && f.level_id() == Some(id)
                })
            };

            Some(Level {
                ordinal,
                outline: level.polygons(),
                units: on_level("unit")
                    .map(|unit| Unit {
                        kind: unit
                            .props()
                            .and_then(|p| p.category.as_deref())
                            .map_or(UnitKind::Other, UnitKind::from_category),
                        shape: unit.polygons(),
                    })
                    .collect(),
                openings: on_level("opening")
                    .filter_map(|o| o.geomeetry.as_ref()?.line())
                    .collect(),
            })
        })
        .collect::<Box<[Level]>>();

    if levels.is_empty() {
        return Err(Error::NoLevels {
            levels: features.iter().filter(|f| f.kind() == "level").count(),
            features: features.len(),
        });
    }
    levels.sort_by_key(|l| l.ordinal);

    let footprints = features
        .iter()
        .filter(|f| f.kind() == "building")
        .flat_map(|f| f.polygons().into_vec())
        .collect();

    Ok(Indoor { levels, footprints })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: &str = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","id":"L0","feature_type":"level","geometry":null,"properties":{"ordinal":0}}]}"#;
    const UNITS: &str = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","id":"U1","feature_type":"unit",
         "geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]},
         "properties":{"category":"stairs","level_id":"L0"}},
        {"type":"Feature","id":"A1","feature_type":"amenity",
         "geometry":{"type":"Point","coordinates":[0,0]},"properties":{"level_id":"L0"}}]}"#;

    #[test]
    fn units_join_their_level_across_files() {
        let indoor = parse(&[LEVEL, UNITS]).unwrap();
        assert_eq!(indoor.levels.len(), 1);
        assert_eq!(indoor.levels[0].units.len(), 1);
        assert_eq!(indoor.levels[0].units[0].kind, UnitKind::Stairs);
    }

    #[test]
    fn no_levels_is_an_error() {
        assert!(parse(&[UNITS]).is_err());
    }
}

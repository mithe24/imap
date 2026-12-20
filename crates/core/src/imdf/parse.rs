use super::model::*;
use serde::Deserialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::geo::LatLon;

#[derive(Debug, Deserialize)]
struct Collection {
    features: Box<[Feature]>,
}

#[derive(Debug, Deserialize)]
struct Feature {
    id: Option<Box<str>>,
    feature_type: Option<Box<str>>,
    geometry: Option<Geometry>,
    properties: Option<Properties>,
}

#[derive(Debug, Deserialize)]
struct Properties {
    ordinal: Option<i32>,
    category: Option<Box<str>>,
    level_id: Option<Box<str>>,
}

#[derive(Debug, Deserialize)]
struct Geometry {
    #[serde(rename = "type")]
    kind: Box<str>,
    #[serde(default)]
    coordinates: Value,
}

fn position(value: &Value) -> Option<LatLon> {
    let pair = value.as_array()?;
    let lon = pair.first()?.as_f64()?;
    let lat = pair.get(1)?.as_f64()?;
    ((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat))
        .then_some(LatLon { lon, lat })
}

fn items<'a, T>(value: &'a Value, read: impl Fn(&'a Value) -> T) -> Box<[T]> {
    value
        .as_array()
        .map(|array| array.iter().map(read).collect())
        .unwrap_or_default()
}

fn line(value: &Value) -> Box<[LatLon]> {
    value
        .as_array()
        .map(|array| array.iter().filter_map(position).collect())
        .unwrap_or_default()
}

fn polygon(value: &Value) -> Polygon {
    Polygon { rings: items(value, line) }
}

impl Geometry {
    fn polygons(&self) -> Box<[Polygon]> {
        match &*self.kind {
            "Polygon" => Box::new([polygon(&self.coordinates)]),
            "MultiPolygon" => items(&self.coordinates, polygon),
            _ => Box::default(),
        }
    }

    fn line(&self) -> Option<Box<[LatLon]>> {
        (&*self.kind == "LineString").then(|| line(&self.coordinates))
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
        self.geometry.as_ref().map(Geometry::polygons).unwrap_or_default()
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
    log::debug!(
        "read {} feature(s) from {} file(s)",
        features.len(),
        files.len()
    );

    let mut levels = features
        .iter()
        .filter(|f| f.kind() == "level")
        .filter_map(|level| {
            let (Some(id), Some(ordinal)) =
                (level.id.as_deref(), level.props().and_then(|p| p.ordinal))
            else {
                return None;
            };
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
                        id: unit.id.clone(),
                        kind: unit
                            .props()
                            .and_then(|p| p.category.as_deref())
                            .map_or(UnitKind::Other, UnitKind::from_category),
                        shape: unit.polygons(),
                    })
                    .collect(),
                openings: on_level("opening")
                    .filter_map(|o| o.geometry.as_ref()?.line())
                    .collect(),
            })
        })
        .collect::<Box<[Level]>>();

    let level_features =
        features.iter().filter(|f| f.kind() == "level").count();
    if levels.is_empty() {
        return Err(Error::NoLevels {
            levels: level_features,
            features: features.len(),
        });
    }
    if levels.len() < level_features {
        log::warn!(
            "skipped {} level feature(s) without an id or integer ordinal",
            level_features - levels.len()
        );
    }
    levels.sort_by_key(|l| l.ordinal);
    let levels = merge_same_ordinal(levels);

    let known: Box<[&str]> = features
        .iter()
        .filter(|f| f.kind() == "level")
        .filter_map(|f| f.id.as_deref())
        .collect();
    let orphans = features
        .iter()
        .filter(|f| matches!(f.kind(), "unit" | "opening"))
        .filter(|f| !f.level_id().is_some_and(|id| known.contains(&id)))
        .count();
    if orphans > 0 {
        log::warn!(
            "skipped {orphans} unit/opening feature(s) that reference no known level"
        );
    }

    let footprints: Box<[Polygon]> = features
        .iter()
        .filter(|f| f.kind() == "building")
        .flat_map(|f| f.polygons().into_vec())
        .collect();

    let indoor = Indoor { levels, footprints };
    if indoor.points().next().is_none() {
        return Err(Error::NoCoordinates {
            features: features.len(),
            with_geometry: features
                .iter()
                .filter(|f| f.geometry.is_some())
                .count(),
            polygons: features
                .iter()
                .filter(|f| {
                    f.geometry.as_ref().is_some_and(|g| &*g.kind == "Polygon")
                })
                .count(),
        });
    }
    log::info!(
        "parsed {} level(s), {} unit(s), {} opening(s), {} footprint(s)",
        indoor.levels.len(),
        indoor.levels.iter().map(|l| l.units.len()).sum::<usize>(),
        indoor.levels.iter().map(|l| l.openings.len()).sum::<usize>(),
        indoor.footprints.len(),
    );
    Ok(indoor)
}

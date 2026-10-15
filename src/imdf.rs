//! Reads Apple's Indoor Mapping Data Format (IMDF): GeoJSON features tagged
//! with `feature_type`.
//!
//! Supported types: `level`, `unit`, `opening` and `building`.
//! Units and openings join their level through `level_id`.
//! Everything else is ignored.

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
    pub id: Option<Box<str>>,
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
    // sorted by ordinal
    pub levels: Box<[Level]>,
    pub footprints: Box<[Polygon]>,
}

impl Level {
    fn absorb(&mut self, other: Level) {
        self.outline = concat(&self.outline, &other.outline);
        self.units = concat(&self.units, &other.units);
        self.openings = concat(&self.openings, &other.openings);
    }
}

fn concat<T: Clone>(a: &[T], b: &[T]) -> Box<[T]> {
    a.iter().chain(b).cloned().collect()
}

fn merge_same_ordinal(levels: Box<[Level]>) -> Box<[Level]> {
    let mut merged: Vec<Level> = Vec::with_capacity(levels.len());
    for level in levels.into_vec() {
        if let Some(last) =
            merged.last_mut().filter(|l| l.ordinal == level.ordinal)
        {
            last.absorb(level);
        } else {
            merged.push(level);
        }
    }
    merged.into_boxed_slice()
}

impl Indoor {
    pub fn ordinals(&self) -> Box<[i32]> {
        let mut ordinals: Vec<i32> =
            self.levels.iter().map(|l| l.ordinal).collect();
        ordinals.dedup();
        ordinals.into_boxed_slice()
    }

    pub fn default_ordinal(&self) -> i32 {
        if self.levels.iter().any(|l| l.ordinal == 0) {
            0
        } else {
            self.levels.first().map_or(0, |l| l.ordinal)
        }
    }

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

fn position(value: &Value) -> Option<LatLon> {
    let pair = value.as_array()?;
    Some(LatLon {
        lon: pair.first()?.as_f64()?,
        lat: pair.get(1)?.as_f64()?,
    })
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
    Polygon {
        rings: items(value, line),
    }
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
        self.geometry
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
        indoor
            .levels
            .iter()
            .map(|l| l.openings.len())
            .sum::<usize>(),
        indoor.footprints.len(),
    );
    Ok(indoor)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = "[[[0,0],[1,0],[1,1],[0,1],[0,0]]]";

    fn collection(features: &[String]) -> String {
        format!(
            r#"{{"type":"FeatureCollection","features":[{}]}}"#,
            features.join(",")
        )
    }

    fn feature(
        kind: &str,
        id: Option<&str>,
        geometry: &str,
        properties: &str,
    ) -> String {
        let id = id.map_or(String::new(), |id| format!(r#""id":"{id}","#));
        format!(
            r#"{{"type":"Feature",{id}"feature_type":"{kind}","geometry":{geometry},"properties":{properties}}}"#
        )
    }

    fn polygon(coordinates: &str) -> String {
        format!(r#"{{"type":"Polygon","coordinates":{coordinates}}}"#)
    }

    fn level(id: &str, ordinal: i32) -> String {
        feature(
            "level",
            Some(id),
            &polygon(SQUARE),
            &format!(r#"{{"ordinal":{ordinal}}}"#),
        )
    }

    fn unit(category: &str, level_id: &str) -> String {
        feature(
            "unit",
            None,
            &polygon(SQUARE),
            &format!(r#"{{"category":"{category}","level_id":"{level_id}"}}"#),
        )
    }

    fn parse_one(features: &[String]) -> Result<Indoor> {
        crate::logging::init_test();
        parse(&[collection(features)])
    }

    #[test]
    fn malformed_json_and_missing_features_are_errors() {
        crate::logging::init_test();
        assert!(matches!(parse(&["not json"]), Err(Error::Json(_))));
        assert!(matches!(
            parse(&[r#"{"type":"FeatureCollection"}"#]),
            Err(Error::Json(_))
        ));
    }

    #[test]
    fn a_non_integer_ordinal_fails_the_file() {
        let bad = feature(
            "level",
            Some("L"),
            &polygon(SQUARE),
            r#"{"ordinal":"one"}"#,
        );
        assert!(matches!(parse_one(&[bad]), Err(Error::Json(_))));
    }

    #[test]
    fn empty_collection_reports_zero_levels() {
        assert!(matches!(
            parse_one(&[]),
            Err(Error::NoLevels {
                levels: 0,
                features: 0
            })
        ));
    }

    #[test]
    fn levels_need_both_id_and_ordinal() {
        let no_id =
            feature("level", None, &polygon(SQUARE), r#"{"ordinal":0}"#);
        let no_ordinal = feature("level", Some("B"), &polygon(SQUARE), "{}");
        let null_props = feature("level", Some("C"), &polygon(SQUARE), "null");

        let all_bad = [no_id.clone(), no_ordinal.clone(), null_props.clone()];
        assert!(matches!(
            parse_one(&all_bad),
            Err(Error::NoLevels {
                levels: 3,
                features: 3
            })
        ));

        let indoor =
            parse_one(&[no_id, no_ordinal, null_props, level("D", 4)]).unwrap();
        assert_eq!(indoor.levels.len(), 1);
        assert_eq!(indoor.levels[0].ordinal, 4);
    }

    #[test]
    fn levels_are_sorted_by_ordinal_including_negatives() {
        let indoor =
            parse_one(&[level("a", 2), level("b", -1), level("c", 0)]).unwrap();
        let ordinals: Vec<_> =
            indoor.levels.iter().map(|l| l.ordinal).collect();
        assert_eq!(ordinals, [-1, 0, 2]);
    }

    #[test]
    fn levels_with_the_same_ordinal_merge_into_one_floor() {
        let indoor = parse_one(&[
            level("north", 0),
            level("south", 0),
            unit("room", "north"),
            unit("room", "south"),
            unit("walkway", "south"),
        ])
        .unwrap();
        assert_eq!(indoor.levels.len(), 1);
        assert_eq!(indoor.levels[0].outline.len(), 2);
        assert_eq!(indoor.levels[0].units.len(), 3);
    }

    #[test]
    fn units_attach_only_to_the_level_they_name() {
        let orphan = unit("room", "missing");
        let no_level_id =
            feature("unit", None, &polygon(SQUARE), r#"{"category":"room"}"#);
        let no_props = feature("unit", None, &polygon(SQUARE), "null");

        let indoor = parse_one(&[
            level("one", 0),
            level("two", 1),
            unit("room", "one"),
            unit("stairs", "two"),
            unit("walkway", "two"),
            orphan,
            no_level_id,
            no_props,
        ])
        .unwrap();
        assert_eq!(indoor.levels[0].units.len(), 1);
        assert_eq!(indoor.levels[1].units.len(), 2);
    }

    #[test]
    fn feature_order_and_file_split_do_not_matter() {
        let level_feature = level("L", 0);
        let unit_feature = unit("room", "L");

        let combined =
            parse_one(&[unit_feature.clone(), level_feature.clone()]).unwrap();
        let split =
            parse(&[collection(&[unit_feature]), collection(&[level_feature])])
                .unwrap();
        assert_eq!(combined.levels[0].units.len(), 1);
        assert_eq!(split.levels[0].units.len(), 1);
        assert_eq!(combined.points().count(), split.points().count());
    }

    #[test]
    fn unit_categories_map_to_kinds() {
        let cases = [
            ("room", UnitKind::Room),
            ("walkway", UnitKind::Walkway),
            ("stairs", UnitKind::Stairs),
            ("elevator", UnitKind::Elevator),
            ("escalator", UnitKind::Escalator),
            ("restroom", UnitKind::Restroom),
            ("nonpublic", UnitKind::Other),
        ];
        for (category, kind) in cases {
            let indoor =
                parse_one(&[level("L", 0), unit(category, "L")]).unwrap();
            assert_eq!(indoor.levels[0].units[0].kind, kind, "{category}");
        }

        let no_category =
            feature("unit", None, &polygon(SQUARE), r#"{"level_id":"L"}"#);
        let indoor = parse_one(&[level("L", 0), no_category]).unwrap();
        assert_eq!(indoor.levels[0].units[0].kind, UnitKind::Other);
    }

    #[test]
    fn multipolygons_and_holes_are_preserved() {
        let multi = format!(
            r#"{{"type":"MultiPolygon","coordinates":[{SQUARE},{SQUARE},{SQUARE}]}}"#
        );
        let holed = polygon(&format!(
            "[{},{}]",
            &SQUARE[1..SQUARE.len() - 1],
            "[[0.2,0.2],[0.4,0.2],[0.4,0.4],[0.2,0.2]]"
        ));
        let props = r#"{"category":"room","level_id":"L"}"#;

        let indoor = parse_one(&[
            level("L", 0),
            feature("unit", None, &multi, props),
            feature("unit", None, &holed, props),
        ])
        .unwrap();
        assert_eq!(indoor.levels[0].units[0].shape.len(), 3);
        assert_eq!(indoor.levels[0].units[1].shape.len(), 1);
        assert_eq!(indoor.levels[0].units[1].shape[0].rings.len(), 2);
    }

    #[test]
    fn units_without_polygon_geometry_have_no_shape() {
        let props = r#"{"category":"room","level_id":"L"}"#;
        let shapes = [
            "null",
            r#"{"type":"Point","coordinates":[1,2]}"#,
            r#"{"type":"LineString","coordinates":[[0,0],[1,1]]}"#,
            r#"{"type":"GeometryCollection","geometries":[]}"#,
        ];
        for geometry in shapes {
            let indoor = parse_one(&[
                level("L", 0),
                feature("unit", None, geometry, props),
            ])
            .unwrap();
            assert_eq!(indoor.levels[0].units.len(), 1, "{geometry}");
            assert!(indoor.levels[0].units[0].shape.is_empty(), "{geometry}");
        }
    }

    #[test]
    fn openings_must_be_line_strings_on_a_known_level() {
        let line = r#"{"type":"LineString","coordinates":[[0,0],[1,0]]}"#;
        let props = r#"{"level_id":"L"}"#;
        let indoor = parse_one(&[
            level("L", 0),
            feature("opening", None, line, props),
            feature("opening", None, &polygon(SQUARE), props),
            feature("opening", None, line, r#"{"level_id":"other"}"#),
            feature("opening", None, "null", props),
        ])
        .unwrap();
        assert_eq!(indoor.levels[0].openings.len(), 1);
        assert_eq!(indoor.levels[0].openings[0].len(), 2);
    }

    #[test]
    fn coordinates_are_lon_lat_and_tolerate_extras() {
        let ring = "[[[10.5,55.5,12.0],[11,55],[11,56],[10.5,55.5,12.0]]]";
        let indoor = parse_one(&[feature(
            "level",
            Some("L"),
            &polygon(ring),
            r#"{"ordinal":0}"#,
        )])
        .unwrap();
        let first = indoor.levels[0].outline[0].rings[0][0];
        assert_eq!((first.lon, first.lat), (10.5, 55.5));
        let integer = indoor.levels[0].outline[0].rings[0][1];
        assert_eq!((integer.lon, integer.lat), (11.0, 55.0));
    }

    #[test]
    fn malformed_positions_are_dropped_not_fatal() {
        let ring = r#"[[[0,0],[5],["a","b"],[],[1,1],[0,0]]]"#;
        let indoor = parse_one(&[feature(
            "level",
            Some("L"),
            &polygon(ring),
            r#"{"ordinal":0}"#,
        )])
        .unwrap();
        assert_eq!(indoor.levels[0].outline[0].rings[0].len(), 3);
    }

    #[test]
    fn buildings_become_footprints() {
        let building = feature("building", Some("B"), &polygon(SQUARE), "{}");
        let hollow = feature("building", Some("C"), "null", "{}");
        let indoor = parse_one(&[level("L", 0), building, hollow]).unwrap();
        assert_eq!(indoor.footprints.len(), 1);
    }

    #[test]
    fn unrelated_and_untyped_features_are_ignored() {
        let amenity = feature(
            "amenity",
            Some("A"),
            r#"{"type":"Point","coordinates":[0,0]}"#,
            "{}",
        );
        let untyped = r#"{"type":"Feature","geometry":null,"properties":null}"#
            .to_string();
        let indoor = parse_one(&[level("L", 0), amenity, untyped]).unwrap();
        assert_eq!(indoor.levels.len(), 1);
        assert!(indoor.levels[0].units.is_empty());
    }

    #[test]
    fn points_cover_every_geometry_kind() {
        let line = r#"{"type":"LineString","coordinates":[[0,0],[1,0]]}"#;
        let indoor = parse_one(&[
            level("L", 0),                                          // 5
            unit("room", "L"),                                      // 5
            feature("opening", None, line, r#"{"level_id":"L"}"#),  // 2
            feature("building", Some("B"), &polygon(SQUARE), "{}"), // 5
        ])
        .unwrap();
        assert_eq!(indoor.points().count(), 17);
    }

    #[test]
    fn levels_without_any_coordinates_report_what_was_seen() {
        let bare = feature("level", Some("L"), "null", r#"{"ordinal":0}"#);
        let point = feature(
            "unit",
            None,
            r#"{"type":"Point","coordinates":[0,0]}"#,
            r#"{"level_id":"L"}"#,
        );
        assert!(matches!(
            parse_one(&[bare, point]),
            Err(Error::NoCoordinates {
                features: 2,
                with_geometry: 1,
                polygons: 0
            })
        ));
    }
}

use super::*;
use crate::error::{Error, Result};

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
        r#"{{
            "type":"Feature",{id}"feature_type":"{kind}",
            "geometry":{geometry},"properties":{properties}
        }}"#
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
    crate::init_test();
    parse(&[collection(features)])
}

#[test]
fn malformed_json_and_missing_features_are_errors() {
    crate::init_test();
    assert!(matches!(parse(&["not json"]), Err(Error::Json(_))));
    assert!(matches!(
        parse(&[r#"{"type":"FeatureCollection"}"#]),
        Err(Error::Json(_))
    ));
}

#[test]
fn a_non_integer_ordinal_fails_the_file() {
    let bad =
        feature("level", Some("L"), &polygon(SQUARE), r#"{"ordinal":"one"}"#);
    assert!(matches!(parse_one(&[bad]), Err(Error::Json(_))));
}

#[test]
fn empty_collection_reports_zero_levels() {
    assert!(matches!(
        parse_one(&[]),
        Err(Error::NoLevels { levels: 0, features: 0 })
    ));
}

#[test]
fn levels_need_both_id_and_ordinal() {
    let no_id = feature("level", None, &polygon(SQUARE), r#"{"ordinal":0}"#);
    let no_ordinal = feature("level", Some("B"), &polygon(SQUARE), "{}");
    let null_props = feature("level", Some("C"), &polygon(SQUARE), "null");

    let all_bad = [no_id.clone(), no_ordinal.clone(), null_props.clone()];
    assert!(matches!(
        parse_one(&all_bad),
        Err(Error::NoLevels { levels: 3, features: 3 })
    ));

    let indoor =
        parse_one(&[no_id, no_ordinal, null_props, level("D", 4)]).unwrap();
    assert_eq!(indoor.levels.len(), 1);
    assert_eq!(indoor.levels[0].ordinal, 4);
}

#[test]
fn levels_merge_by_ordinal_and_ground_is_the_default() {
    let north = collection(&[
        level("north", 0),
        level("upper", 3),
        unit("room", "north"),
    ]);
    let south = collection(&[
        unit("walkway", "south"),
        level("south", 0),
        level("lower", -1),
    ]);
    let indoor = parse(&[north, south]).unwrap();
    assert_eq!(&*indoor.ordinals(), &[-1, 0, 3]);
    assert_eq!(indoor.default_ordinal(), 0);

    let ground = &indoor.levels[1];
    let kinds: Vec<_> = ground.units.iter().map(|unit| unit.kind).collect();
    assert_eq!(ground.outline.len(), 2);
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&UnitKind::Room));
    assert!(kinds.contains(&UnitKind::Walkway));

    let without_ground =
        parse_one(&[level("upper", 3), level("lower", -1)]).unwrap();
    assert_eq!(without_ground.default_ordinal(), -1);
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
        let indoor = parse_one(&[level("L", 0), unit(category, "L")]).unwrap();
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
        r#"{{
            "type":"MultiPolygon","coordinates":[{SQUARE},{SQUARE},{SQUARE}]
        }}"#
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
        let indoor =
            parse_one(&[level("L", 0), feature("unit", None, geometry, props)])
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
fn valid_lon_lat_positions_survive_extra_fields_and_invalid_positions() {
    let ring = r#"[[[1e100,0],[0,-91],[181,0],[180,90],[5],["a","b"],[],
        [10.5,55.5,12.0],[11,55],[-180,-90]]]"#;
    let indoor = parse_one(&[feature(
        "level",
        Some("L"),
        &polygon(ring),
        r#"{"ordinal":0}"#,
    )])
    .unwrap();
    let points: Vec<_> = indoor.points().map(|p| [p.lon, p.lat]).collect();
    assert_eq!(
        points,
        [[180.0, 90.0], [10.5, 55.5], [11.0, 55.0], [-180.0, -90.0]]
    );
}

#[test]
fn points_include_building_footprints_and_floor_geometry() {
    let line = r#"{"type":"LineString","coordinates":[[0,0],[1,0]]}"#;
    let indoor = parse_one(&[
        level("L", 0),                                          // 5
        unit("room", "L"),                                      // 5
        feature("opening", None, line, r#"{"level_id":"L"}"#),  // 2
        feature("building", Some("B"), &polygon(SQUARE), "{}"), // 5
        feature("building", Some("C"), "null", "{}"),
    ])
    .unwrap();
    assert_eq!(indoor.footprints.len(), 1);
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

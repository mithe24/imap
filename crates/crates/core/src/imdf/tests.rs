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
fn levels_are_sorted_by_ordinal_including_negatives() {
    let indoor =
        parse_one(&[level("a", 2), level("b", -1), level("c", 0)]).unwrap();
    let ordinals: Vec<_> = indoor.levels.iter().map(|l| l.ordinal).collect();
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
    let untyped =
        r#"{"type":"Feature","geometry":null,"properties":null}"#.to_string();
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

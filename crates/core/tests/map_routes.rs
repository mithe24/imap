use map_engine_core::{
    error::Error,
    geo::{LatLon, Projection, center_of, open_ring},
    imdf::{self, Indoor, UnitKind},
    routing::{Endpoint, Graph, label_placement},
};
use serde_json::{Value, json};

fn load(source: &str) -> (Indoor, Projection, Graph) {
    let indoor = imdf::parse(&[source]).unwrap();
    let projection =
        Projection::centered_on(center_of(indoor.points()).unwrap());
    let graph = Graph::build(&indoor, &projection);
    (indoor, projection, graph)
}

fn room(id: &str) -> Endpoint<'_> {
    Endpoint::Room(id)
}

fn routing_sample() -> Graph {
    load(include_str!("../../../examples/routing/map.geojson")).2
}

#[test]
fn the_routing_sample_routes_within_a_floor() {
    let graph = routing_sample();
    let route = graph.route(room("room-a"), room("room-d")).unwrap();
    assert_eq!(route.legs.len(), 1);
    assert!((route.length - (8.0 + 14.56)).abs() < 0.1, "{}", route.length);
    let points = &route.legs[0].points;
    assert_eq!(points.first(), Some(&graph.room_center("room-a").unwrap().1));
    assert_eq!(points.last(), Some(&graph.room_center("room-d").unwrap().1));
}

#[test]
fn the_routing_sample_prefers_the_lift_to_the_stairs() {
    let g = routing_sample();
    let route = g.route(room("room-a"), room("room-f")).unwrap();
    let ordinals: Vec<_> = route.legs.iter().map(|l| l.ordinal).collect();
    assert_eq!(ordinals, [0, 1]);
    assert!((route.length - 58.56).abs() < 0.1, "{}", route.length);
    let board = route.legs[0].points.last().unwrap();
    assert!((board[1] + 6.0).abs() < 0.1, "should board the lift: {board:?}");
}

#[test]
fn the_routing_sample_has_one_room_nobody_can_reach() {
    let g = routing_sample();
    assert!(matches!(
        g.route(room("room-a"), room("closet")),
        Err(Error::NoRoute)
    ));
    assert!(g.route(room("room-a"), room("room-e")).is_ok());
    assert!(g.route(room("room-e"), room("room-a")).is_ok());
}

#[test]
fn polygon_demo_routes_from_its_start_around_the_l() {
    let (indoor, projection, graph) =
        load(include_str!("../../../examples/polygons/map.geojson"));
    assert_eq!(&*indoor.ordinals(), &[0]);
    let position =
        projection.project(LatLon { lat: 0.000107919, lon: 0.00002698 });
    let destination = "room-l-east";
    let route = graph
        .route(Endpoint::Point { ordinal: 0, position }, room(destination))
        .unwrap();
    assert_eq!(route.legs.len(), 1);
    let points = &route.legs[0].points;
    let end = graph.room_center(destination).unwrap().1;
    assert_eq!(points.first(), Some(&position));
    assert_eq!(points.last(), Some(&end));
    let straight = (end[0] - position[0]).hypot(end[1] - position[1]);
    assert!(route.length > straight + 1.0);
}

#[test]
fn split_imdf_files_build_a_map_with_pickable_rooms_on_each_floor() {
    let collection: Value = serde_json::from_str(include_str!(
        "../../../examples/routing/map.geojson"
    ))
    .unwrap();
    let features = collection["features"].as_array().unwrap();
    let files = ["unit", "opening", "building", "level"].map(|kind| {
        let selected: Vec<_> = features
            .iter()
            .filter(|feature| feature["feature_type"] == kind)
            .collect();
        json!({"type": "FeatureCollection", "features": selected}).to_string()
    });
    let indoor = imdf::parse(&files).unwrap();
    assert_eq!(&*indoor.ordinals(), &[0, 1]);
    assert_eq!(indoor.default_ordinal(), 0);
    assert!(!indoor.footprints.is_empty());
    let projection =
        Projection::centered_on(center_of(indoor.points()).unwrap());
    let graph = Graph::build(&indoor, &projection);
    let (ordinal, point) = graph.room_center("room-d").unwrap();
    assert_eq!(ordinal, 0);
    assert_eq!(graph.room_at(0, point), Some("room-d"));
    assert_eq!(graph.room_at(1, point), Some("room-f"));
    assert_eq!(graph.room_at(2, point), None);
    assert!(matches!(graph.room_center("missing"), Err(Error::UnknownRoom(_))));
    assert!(matches!(imdf::parse(&["{"]), Err(Error::Json(_))));
}

#[test]
fn polygon_labels_and_room_picking_respect_a_courtyard_hole() {
    let (indoor, projection, graph) =
        load(include_str!("../../../examples/polygons/map.geojson"));
    let courtyard = indoor.levels[0]
        .units
        .iter()
        .find(|unit| unit.id.as_deref() == Some("courtyard"))
        .unwrap();
    assert_eq!(courtyard.kind, UnitKind::Room);
    let polygon = &courtyard.shape[0];
    assert_eq!(polygon.rings.len(), 2);
    let hole = &polygon.rings[1];
    let points = open_ring(hole);
    assert_eq!(points.len(), 4);
    let hole_center =
        projection.project(center_of(points.iter().copied()).unwrap());
    assert_eq!(graph.room_at(0, hole_center), None);
    let (label, clearance) = label_placement(polygon, &projection).unwrap();
    assert!(clearance > 1.0, "{clearance}");
    assert_eq!(graph.room_at(0, label), Some("courtyard"));
    assert!(matches!(
        graph.route(
            Endpoint::Point { ordinal: 0, position: hole_center },
            room("courtyard")
        ),
        Err(Error::NotInsideAnyUnit { ordinal: 0 })
    ));
}

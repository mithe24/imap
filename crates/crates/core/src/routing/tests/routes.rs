use super::*;
#[test]
fn picking_respects_floor_holes_and_draw_order() {
    let outer = unit("outer", UnitKind::Room, 0., 0., 4., 4.);
    let mut inner = unit("inner", UnitKind::Room, 1., 1., 3., 3.);
    let hole = unit("", UnitKind::Room, 1.5, 1.5, 2.5, 2.5);
    inner.shape[0].rings =
        vec![inner.shape[0].rings[0].clone(), hole.shape[0].rings[0].clone()]
            .into();
    let graph = graph(vec![level(0, vec![outer, inner], vec![])]);
    let pick = |floor, x| graph.room_at(floor, origin().project(at(x, x)));
    assert_eq!(pick(0, 1.25), Some("inner"));
    assert_eq!(pick(0, 2.), Some("outer"));
    assert_eq!(pick(1, 2.), None);
    assert_eq!(pick(0, 5.), None);
}

#[test]
fn a_route_runs_room_door_door_room() {
    let route = graph(row()).route(room("a"), room("b")).unwrap();
    assert_eq!(route.legs.len(), 1);
    assert_eq!(route.legs[0].ordinal, 0);
    assert_eq!(route.legs[0].points.len(), 4);
    assert!((route.length - meters(2.0)).abs() < 0.01, "{}", route.length);
}

#[test]
fn routes_work_in_both_directions() {
    let g = graph(row());
    let forward = g.route(room("a"), room("b")).unwrap();
    let back = g.route(room("b"), room("a")).unwrap();
    assert!((forward.length - back.length).abs() < 1e-3);
}

#[test]
fn rooms_without_a_connecting_door_have_no_route() {
    let mut levels = row();
    levels[0].openings = Box::new([door(1.0, 0.4, 1.0, 0.6)]);
    assert!(matches!(
        graph(levels).route(room("a"), room("b")),
        Err(Error::NoRoute)
    ));
}

#[test]
fn an_opening_that_touches_only_one_unit_joins_nothing() {
    let mut levels = row();
    levels[0].openings =
        Box::new([door(0.0, 0.4, 0.0, 0.6), door(2.0, 0.4, 2.0, 0.6)]);
    assert!(matches!(
        graph(levels).route(room("a"), room("b")),
        Err(Error::NoRoute)
    ));
}

#[test]
fn unknown_rooms_are_reported_by_id() {
    let g = graph(row());
    match g.route(room("a"), room("nope")) {
        Err(Error::UnknownRoom(id)) => assert_eq!(&*id, "nope"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        g.route(room("nope"), room("a")),
        Err(Error::UnknownRoom(_))
    ));
}

#[test]
fn routing_to_the_same_room_is_a_zero_length_route() {
    let route = graph(row()).route(room("a"), room("a")).unwrap();
    assert_eq!(route.length, 0.0);
    assert_eq!(route.legs[0].points.len(), 2);
}

#[test]
fn it_takes_the_shorter_of_two_halls() {
    let levels = vec![level(
        0,
        vec![
            unit("a", UnitKind::Room, 0.0, 0.0, 1.0, 2.0),
            unit("b", UnitKind::Room, 3.0, 0.0, 4.0, 2.0),
            unit("upper", UnitKind::Walkway, 1.0, 1.0, 3.0, 2.0),
            unit("lower", UnitKind::Walkway, 1.0, 0.0, 3.0, 1.0),
        ],
        vec![
            door(1.0, 1.1, 1.0, 1.3),
            door(3.0, 1.1, 3.0, 1.3),
            door(1.0, 0.1, 1.0, 0.3),
            door(3.0, 0.1, 3.0, 0.3),
        ],
    )];
    let route = graph(levels).route(room("a"), room("b")).unwrap();
    let inner = &route.legs[0].points[1..route.legs[0].points.len() - 1];
    assert!(inner.iter().all(|p| p[1] > meters(1.0)), "{inner:?}");
}

fn two_floors(upper_kind: UnitKind) -> Vec<Level> {
    let floor = |ordinal, room_id: &str, stairs_id: &str, kind| {
        level(
            ordinal,
            vec![
                unit(room_id, UnitKind::Room, 0.0, 0.0, 1.0, 1.0),
                unit(stairs_id, kind, 1.0, 0.0, 2.0, 1.0),
            ],
            vec![door(1.0, 0.4, 1.0, 0.6)],
        )
    };
    vec![
        floor(0, "low", "stairs-low", UnitKind::Stairs),
        floor(1, "high", "stairs-high", upper_kind),
    ]
}

#[test]
fn stairs_join_levels_and_the_route_splits_into_legs() {
    let route = graph(two_floors(UnitKind::Stairs))
        .route(room("low"), room("high"))
        .unwrap();
    let ordinals: Vec<_> = route.legs.iter().map(|l| l.ordinal).collect();
    assert_eq!(ordinals, [0, 1]);
    assert_eq!(route.legs[0].points.len(), 3); // room, door, stairs
    assert_eq!(route.legs[1].points.len(), 3); // stairs, door, room
    // Changing level costs extra but is not walking distance.
    assert!(
        (route.length - 2.0 * meters(1.0)).abs() < 0.01,
        "{}",
        route.length
    );
}

#[test]
fn different_kinds_of_vertical_unit_do_not_link() {
    let result =
        graph(two_floors(UnitKind::Elevator)).route(room("low"), room("high"));
    assert!(matches!(result, Err(Error::NoRoute)));
}

#[test]
fn vertical_units_only_link_neighbouring_levels() {
    let mut floors = two_floors(UnitKind::Stairs);
    let top = floors.pop().unwrap();
    // Stairs on levels 0 and 2 line up, but level 1 has none: nothing joins them.
    let middle = level(
        1,
        vec![unit("middle", UnitKind::Room, 0.0, 0.0, 1.0, 1.0)],
        vec![],
    );
    floors.push(middle);
    floors.push(Level { ordinal: 2, ..top });
    assert!(matches!(
        graph(floors).route(room("low"), room("high")),
        Err(Error::NoRoute)
    ));
}

#[test]
fn stairs_that_do_not_overlap_do_not_link() {
    let mut levels = two_floors(UnitKind::Stairs);
    levels[1].units = Box::new([
        unit("high", UnitKind::Room, 0.0, 0.0, 1.0, 1.0),
        unit("stairs-high", UnitKind::Stairs, 5.0, 5.0, 6.0, 6.0),
    ]);
    assert!(matches!(
        graph(levels).route(room("low"), room("high")),
        Err(Error::NoRoute)
    ));
}

#[test]
fn a_point_resolves_to_the_unit_that_contains_it() {
    let g = graph(row());
    let inside_a = [meters(0.5), origin().project(at(0.0, 0.5))[1]];
    let route = g
        .route(Endpoint::Point { ordinal: 0, position: inside_a }, room("b"))
        .unwrap();
    assert_eq!(route.legs[0].points[0], inside_a);
}

#[test]
fn a_point_outside_every_unit_is_rejected() {
    let g = graph(row());
    let outside = Endpoint::Point { ordinal: 0, position: [meters(10.0), 0.0] };
    assert!(matches!(
        g.route(outside, room("a")),
        Err(Error::NotInsideAnyUnit { ordinal: 0 })
    ));
    let wrong_level =
        Endpoint::Point { ordinal: 5, position: [meters(0.5), 0.0] };
    assert!(matches!(
        g.route(wrong_level, room("a")),
        Err(Error::NotInsideAnyUnit { ordinal: 5 })
    ));
}

#[test]
fn overlapping_units_resolve_to_the_smallest() {
    let g = graph(vec![level(
        0,
        vec![
            unit("big", UnitKind::Room, 0.0, 0.0, 4.0, 4.0),
            unit("small", UnitKind::Room, 1.0, 1.0, 2.0, 2.0),
        ],
        vec![],
    )]);
    let spot = origin().project(at(1.5, 1.5));
    let resolved =
        g.resolve(Endpoint::Point { ordinal: 0, position: spot }).unwrap();
    assert_eq!(g.units[resolved.unit].id.as_deref(), Some("small"));
}

#[test]
fn units_without_a_shape_or_id_are_skipped_not_fatal() {
    let mut levels = row();
    levels[0].units = [
        Unit {
            id: Some("empty".into()),
            kind: UnitKind::Room,
            shape: Box::default(),
        },
        Unit {
            id: None,
            ..unit("anon", UnitKind::Room, 5.0, 5.0, 6.0, 6.0)
        },
    ]
    .into_iter()
    .chain(levels[0].units.iter().cloned())
    .collect();
    let g = graph(levels);
    assert!(matches!(
        g.route(room("empty"), room("a")),
        Err(Error::UnknownRoom(_))
    ));
    assert!(g.route(room("a"), room("b")).is_ok());
}

fn graph_from(files: &[&str]) -> (Indoor, Graph) {
    crate::init_test();
    let indoor = crate::imdf::parse(files).unwrap();
    let center = crate::geo::center_of(indoor.points()).unwrap();
    let graph = Graph::build(&indoor, &Projection::centered_on(center));
    (indoor, graph)
}

fn routing_sample() -> Graph {
    graph_from(&[include_str!("../../../../../examples/routing/map.geojson")]).1
}

#[test]
fn the_routing_sample_routes_within_a_floor() {
    let route = routing_sample().route(room("room-a"), room("room-d")).unwrap();
    assert_eq!(route.legs.len(), 1);
    assert!((route.length - (8.0 + 14.56)).abs() < 0.1, "{}", route.length);
    assert_eq!(route.legs[0].points.len(), 4);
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
fn a_route_turns_the_corner_of_an_l_shaped_corridor() {
    let g = graph(vec![level(
        0,
        vec![
            poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]),
            unit("north", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
            unit("east", UnitKind::Room, 6.0, 0.0, 8.0, 2.0),
        ],
        vec![door(0.5, 6.0, 1.5, 6.0), door(6.0, 0.5, 6.0, 1.5)],
    )]);
    let route = g.route(room("north"), room("east")).unwrap();
    let points = &route.legs[0].points;
    assert_eq!(points.len(), 5); // centre, door, corner, door, centre
    assert!(close(points[2], corner(2.0, 2.0)), "{:?}", points[2]);
    assert!(
        (route.length - meters(2.0 + 2.0 * 17.0_f64.sqrt())).abs() < 0.03,
        "{}",
        route.length
    );
}

#[test]
fn a_route_goes_round_both_inner_corners_of_a_u() {
    let g = graph(vec![level(
        0,
        vec![
            poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]),
            unit("left", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
            unit("right", UnitKind::Room, 4.0, 6.0, 6.0, 8.0),
        ],
        vec![door(0.5, 6.0, 1.5, 6.0), door(4.5, 6.0, 5.5, 6.0)],
    )]);
    let route = g.route(room("left"), room("right")).unwrap();
    assert_eq!(route.legs[0].points.len(), 6);
    assert!(
        (route.length - meters(2.0 + 2.0 * 17.0_f64.sqrt() + 2.0)).abs() < 0.03
    );
}

#[test]
fn a_room_whose_centroid_is_outside_can_still_be_routed_to() {
    let g = graph(vec![level(
        0,
        vec![
            poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]),
            unit("left", UnitKind::Room, 0.0, 6.0, 2.0, 8.0),
        ],
        vec![door(0.5, 6.0, 1.5, 6.0)],
    )]);
    let route = g.route(room("left"), room("hall")).unwrap();
    let end = *route.legs[0].points.last().unwrap();
    assert!(contains_any(
        &g.units[g.resolve(room("hall")).unwrap().unit].shape,
        end
    ));
    // The walk from the door to that spot stays in the hall:
    // no stop is in the notch.
    assert!(route.legs[0].points.iter().all(|p| !(p[0] > corner(2.2, 0.0)[0]
        && p[0] < corner(3.8, 0.0)[0]
        && p[1] > corner(0.0, 2.2)[1])));
}

#[test]
fn a_location_inside_a_bend_routes_around_it() {
    let g = graph(vec![level(
        0,
        vec![
            poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]),
            unit("east", UnitKind::Room, 6.0, 0.0, 8.0, 2.0),
        ],
        vec![door(6.0, 0.5, 6.0, 1.5)],
    )]);
    let from = Endpoint::Point { ordinal: 0, position: corner(1.0, 5.0) };
    let route = g.route(from, room("east")).unwrap();
    assert!(close(route.legs[0].points[1], corner(2.0, 2.0)));
}

#[test]
fn a_door_between_separate_parts_gives_no_route() {
    // Two parts of one unit, the east one bigger so
    // it holds the unit's centre.
    let parts = Unit {
        id: Some("split".into()),
        kind: UnitKind::Room,
        shape: Box::new([
            Polygon {
                rings: Box::new([[
                    (0.0, 0.0),
                    (2.0, 0.0),
                    (2.0, 1.0),
                    (0.0, 1.0),
                ]
                .iter()
                .map(|&(x, y)| at(x, y))
                .collect()]),
            },
            Polygon {
                rings: Box::new([[
                    (4.0, 0.0),
                    (8.0, 0.0),
                    (8.0, 1.0),
                    (4.0, 1.0),
                ]
                .iter()
                .map(|&(x, y)| at(x, y))
                .collect()]),
            },
        ]),
    };
    let g = graph(vec![level(
        0,
        vec![
            parts,
            unit("west", UnitKind::Room, -2.0, 0.0, 0.0, 1.0),
            unit("east", UnitKind::Room, 8.0, 0.0, 10.0, 1.0),
        ],
        vec![door(0.0, 0.4, 0.0, 0.6), door(8.0, 0.4, 8.0, 0.6)],
    )]);
    assert!(matches!(g.route(room("west"), room("east")), Err(Error::NoRoute)));
    assert!(matches!(
        g.route(room("west"), room("split")),
        Err(Error::NoRoute)
    ));
    assert!(g.route(room("east"), room("split")).is_ok());
}

#[test]
fn vertical_connections_require_shared_floor_area() {
    let exterior = square(0., 0., 4., 4.);
    let hole = square(1., 1., 3., 3.);
    for (upper, connected) in [
        (square(3.5, 0., 7.5, 4.), true),
        (square(4., 0., 8., 4.), false),
        (square(1., 1., 3., 3.), false),
        (square(1.5, 1.5, 2.5, 2.5), false),
    ] {
        let lower = poly_unit("lower", UnitKind::Stairs, &[&exterior, &hole]);
        let upper = poly_unit("upper", UnitKind::Stairs, &[&upper]);
        let g = graph(vec![
            level(0, vec![lower], vec![]),
            level(1, vec![upper], vec![]),
        ]);
        assert_eq!(g.route(room("lower"), room("upper")).is_ok(), connected);
    }
}

#[test]
fn bent_opening_routes_through_its_boundary() {
    let outer = poly_unit("outer", UnitKind::Room, &[&L_SHAPE]);
    let inner = unit("inner", UnitKind::Room, 2., 2., 6., 6.);
    let opening = Box::new([at(5., 2.), at(2., 2.), at(2., 3.)]);
    let g = graph(vec![level(0, vec![outer, inner], vec![opening])]);
    let route = g.route(room("outer"), room("inner")).unwrap();
    assert!(route.legs[0].points.iter().any(|&p| close(p, corner(3., 2.))));
}

#[test]
fn indexed_room_lookup_keeps_the_first_duplicate() {
    let first = unit("duplicate", UnitKind::Room, 0., 0., 1., 1.);
    let second = unit("duplicate", UnitKind::Room, 2., 0., 3., 1.);
    let g = graph(vec![level(0, vec![first, second], vec![])]);
    let (ordinal, center) = g.room_center("duplicate").unwrap();
    assert_eq!(ordinal, 0);
    assert!(close(center, corner(0.5, 0.5)));
}

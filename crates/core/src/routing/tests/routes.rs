use super::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn a_row_routes_through_every_door_and_reports_the_walked_distance(
        widths in prop::collection::vec(2_u16..8, 2..8),
        ordinal in -5_i32..=5,
    ) {
        let mut x = 0.0;
        let mut units = Vec::new();
        let mut openings = Vec::new();
        let mut expected = vec![corner(1.0, 1.0)];
        for (i, width) in widths.iter().enumerate() {
            if i > 0 {
                openings.push(door(x, 0.9, x, 1.1));
                expected.push(corner(x, 1.0));
            }
            let right = x + f64::from(*width);
            let id = format!("room-{i}");
            units.push(unit(&id, UnitKind::Room, x, 0.0, right, 2.0));
            x = right;
        }
        expected.push(corner(x - 1.0, 1.0));
        let graph = graph(vec![level(ordinal, units, openings)]);
        let endpoint = |position| Endpoint::Point { ordinal, position };
        let start = endpoint(expected[0]);
        let end = endpoint(*expected.last().unwrap());
        for (from, to) in [(start, end), (end, start)] {
            let route = graph.route(from, to).unwrap();
            prop_assert_eq!(route.legs.len(), 1);
            let leg = &route.legs[0];
            prop_assert_eq!(leg.ordinal, ordinal);
            prop_assert_eq!(leg.points.len(), expected.len());
            let matches = leg.points.iter().zip(&expected)
                .all(|(&a, &b)| close(a, b));
            prop_assert!(matches, "{:?} vs {expected:?}", leg.points);
            prop_assert!((route.length - meters(x - 2.0)).abs() < 0.002);
            expected.reverse();
        }
    }
}

#[test]
fn a_door_in_a_small_gap_preserves_both_wall_crossings() {
    // At either gap, the doorway is within 50 cm of both walls.
    for centimeters in [10.0, 70.0] {
        let gap = centimeters / (100.0 * f64::from(meters(1.0)));
        let graph = graph(vec![level(
            0,
            vec![
                unit("a", UnitKind::Room, 0.0, 0.0, 1.0, 2.0),
                unit("b", UnitKind::Room, 1.0 + gap, 0.0, 2.0, 2.0),
            ],
            vec![door(1.0 + gap / 2.0, 0.9, 1.0 + gap / 2.0, 1.1)],
        )]);
        let endpoint =
            |x, y| Endpoint::Point { ordinal: 0, position: corner(x, y) };
        let route =
            graph.route(endpoint(0.5, 0.2), endpoint(1.5, 1.5)).unwrap();
        let points = &route.legs[0].points;
        let crossing = |x| {
            points
                .iter()
                .position(|&p| distance(p, corner(x, 1.0)) < 0.001)
                .unwrap_or_else(|| {
                    panic!("missing wall crossing at {x} in {points:?}")
                })
        };
        assert!(crossing(1.0) < crossing(1.0 + gap));
    }
}

#[test]
fn picking_respects_floor_holes_and_draw_order() {
    let inner = unit("inner", UnitKind::Room, 1., 1., 3., 3.);
    let outer = poly_unit(
        "outer",
        UnitKind::Room,
        &[&square(0., 0., 4., 4.), &square(1.5, 1.5, 2.5, 2.5)],
    );
    let graph = graph(vec![level(0, vec![inner, outer], vec![])]);
    let pick = |floor, x| graph.room_at(floor, corner(x, x));
    assert_eq!(pick(0, 1.25), Some("outer"));
    assert_eq!(pick(0, 2.), Some("inner"));
    assert_eq!(pick(1, 2.), None);
    assert_eq!(pick(0, 5.), None);
}

#[test]
fn a_row_with_a_missing_connection_has_no_route() {
    for openings in [
        vec![door(1.0, 0.4, 1.0, 0.6)],
        vec![door(0.0, 0.4, 0.0, 0.6), door(2.0, 0.4, 2.0, 0.6)],
    ] {
        let mut levels = row();
        levels[0].openings = openings.into();
        assert!(matches!(
            graph(levels).route(room("a"), room("b")),
            Err(Error::NoRoute)
        ));
    }
}

#[test]
fn unknown_rooms_are_reported_by_id() {
    let g = graph(row());
    for (from, to) in [("a", "missing"), ("missing", "a")] {
        assert!(matches!(
            g.route(room(from), room(to)),
            Err(Error::UnknownRoom(id)) if &*id == "missing"
        ));
    }
}

#[test]
fn routing_to_the_same_room_is_a_zero_length_route() {
    let route = graph(row()).route(room("a"), room("a")).unwrap();
    assert_eq!(route.length, 0.0);
    assert_eq!(route.legs.len(), 1);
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
    assert!(close(inner[0], corner(1.0, 1.2)), "{inner:?}");
    assert!(close(*inner.last().unwrap(), corner(3.0, 1.2)), "{inner:?}");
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
    // Level 1 separates the aligned stairs on levels 0 and 2.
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
fn vertical_units_link_when_their_footprints_overlap_away_from_both_centers() {
    let graph = graph(vec![
        level(
            0,
            vec![unit("lower", UnitKind::Stairs, 0.0, 0.0, 6.0, 2.0)],
            vec![],
        ),
        level(
            1,
            vec![unit("upper", UnitKind::Stairs, 4.0, 1.0, 6.0, 7.0)],
            vec![],
        ),
    ]);
    let route = graph.route(room("lower"), room("upper")).unwrap();
    assert_eq!(
        route.legs.iter().map(|leg| leg.ordinal).collect::<Vec<_>>(),
        [0, 1]
    );
}

#[test]
fn vertical_units_with_aligned_edges_need_a_shared_area() {
    let route_at = |x| {
        let graph = graph(vec![
            level(
                0,
                vec![unit("lower", UnitKind::Stairs, 0.0, 0.0, 4.0, 2.0)],
                vec![],
            ),
            level(
                1,
                vec![unit("upper", UnitKind::Stairs, x, 0.0, x + 4.0, 2.0)],
                vec![],
            ),
        ]);
        graph.route(room("lower"), room("upper"))
    };
    assert!(route_at(3.0).is_ok());
    for x in [4.0, 5.0] {
        assert!(matches!(route_at(x), Err(Error::NoRoute)));
    }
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
        Endpoint::Point { ordinal: 5, position: corner(0.5, 0.5) };
    assert!(matches!(
        g.route(wrong_level, room("a")),
        Err(Error::NotInsideAnyUnit { ordinal: 5 })
    ));
}

#[test]
fn overlapping_units_resolve_to_the_smallest() {
    let big = unit("big", UnitKind::Room, 0.0, 0.0, 4.0, 4.0);
    let small = unit("small", UnitKind::Room, 1.0, 1.0, 2.0, 2.0);
    let point = Endpoint::Point { ordinal: 0, position: corner(1.5, 1.5) };
    for units in [[small.clone(), big.clone()], [big, small]] {
        let g = graph(vec![level(0, Vec::from(units), vec![])]);
        let resolved = g.resolve(point).unwrap();
        assert_eq!(g.units[resolved.unit].id.as_deref(), Some("small"));
    }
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
    let mut corners = [corner(2.0, 2.0), corner(4.0, 2.0)];
    for (from, to) in [("left", "right"), ("right", "left")] {
        let route = g.route(room(from), room(to)).unwrap();
        let points = &route.legs[0].points;
        assert_eq!(points.len(), 6);
        assert!(close(points[2], corners[0]) && close(points[3], corners[1]));
        assert!(
            (route.length - meters(4.0 + 2.0 * 17.0_f64.sqrt())).abs() < 0.03
        );
        corners.reverse();
    }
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
    let mut parts = unit("split", UnitKind::Room, 0.0, 0.0, 2.0, 1.0);
    let larger = unit("east-part", UnitKind::Room, 4.0, 0.0, 8.0, 1.0);
    parts.shape =
        parts.shape.into_vec().into_iter().chain(larger.shape).collect();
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
fn walking_around_a_hole_uses_its_corners() {
    let plaza = poly_unit(
        "plaza",
        UnitKind::Room,
        &[&square(0.0, 0.0, 10.0, 10.0), &square(3.0, 3.0, 7.0, 7.0)],
    );
    let g = graph(vec![level(0, vec![plaza], vec![])]);
    let at = |x| Endpoint::Point { ordinal: 0, position: corner(x, 5.0) };
    let route = g.route(at(1.0), at(9.0)).unwrap();
    assert_eq!(route.legs[0].points.len(), 4);
    let expected = 2.0 * 8.0_f64.sqrt() + 4.0;
    assert!((route.length - meters(expected)).abs() < 0.02, "{}", route.length);
}

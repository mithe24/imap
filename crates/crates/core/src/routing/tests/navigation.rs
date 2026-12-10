use super::*;
fn lone(unit: Unit) -> RoutedUnit {
    let g = graph(vec![level(0, vec![unit], vec![])]);
    g.units.into_vec().remove(0)
}

#[test]
fn walking_in_a_convex_unit_needs_no_corners() {
    let hall = lone(poly_unit(
        "hall",
        UnitKind::Walkway,
        &[&square(0.0, 0.0, 4.0, 2.0)],
    ));
    let (cost, via) = hall.walk(corner(0.5, 1.0), corner(3.5, 1.0)).unwrap();
    assert!(via.is_empty());
    assert!((cost - meters(3.0)).abs() < 0.01);
}

#[test]
fn walking_in_an_l_bends_around_the_corner() {
    let hall = lone(poly_unit("hall", UnitKind::Walkway, &[&L_SHAPE]));
    let (cost, via) = hall.walk(corner(1.0, 5.0), corner(5.0, 1.0)).unwrap();
    assert_eq!(via.len(), 1);
    assert!(close(via[0], corner(2.0, 2.0)), "{:?}", via[0]);
    // (1, 5) -> (2, 2) -> (5, 1): two legs of sqrt(1 + 9) cells each.
    assert!((cost - meters(2.0 * 10.0_f64.sqrt())).abs() < 0.02, "{cost}");
}

#[test]
fn walking_in_a_u_follows_both_inner_corners() {
    let hall = lone(poly_unit("hall", UnitKind::Walkway, &[&U_SHAPE]));
    let (_, via) = hall.walk(corner(1.0, 5.0), corner(5.0, 5.0)).unwrap();
    assert_eq!(via.len(), 2);
    assert!(close(via[0], corner(2.0, 2.0)) && close(via[1], corner(4.0, 2.0)));
    // And back again, in reverse.
    let (_, back) = hall.walk(corner(5.0, 5.0), corner(1.0, 5.0)).unwrap();
    assert!(
        close(back[0], corner(4.0, 2.0)) && close(back[1], corner(2.0, 2.0))
    );
}

#[test]
fn walking_around_a_hole_uses_the_hole_corners() {
    let plaza = lone(poly_unit(
        "plaza",
        UnitKind::Room,
        &[&square(0.0, 0.0, 10.0, 10.0), &square(3.0, 3.0, 7.0, 7.0)],
    ));
    let (cost, via) = plaza.walk(corner(0.0, 5.0), corner(10.0, 5.0)).unwrap();
    assert_eq!(via.len(), 2);
    let expected = 2.0 * 13.0_f64.sqrt() + 4.0;
    assert!((cost - meters(expected)).abs() < 0.02, "{cost}");
}

#[test]
fn separate_parts_of_one_unit_cannot_be_walked_between() {
    let parts = Unit {
        id: Some("split".into()),
        kind: UnitKind::Room,
        shape: Box::new([
            Polygon {
                rings: Box::new([[
                    (0.0, 0.0),
                    (1.0, 0.0),
                    (1.0, 1.0),
                    (0.0, 1.0),
                ]
                .iter()
                .map(|&(x, y)| at(x, y))
                .collect()]),
            },
            Polygon {
                rings: Box::new([[
                    (3.0, 0.0),
                    (4.0, 0.0),
                    (4.0, 1.0),
                    (3.0, 1.0),
                ]
                .iter()
                .map(|&(x, y)| at(x, y))
                .collect()]),
            },
        ]),
    };
    let split = lone(parts);
    assert!(split.walk(corner(0.5, 0.5), corner(3.5, 0.5)).is_none());
    assert!(split.walk(corner(0.2, 0.5), corner(0.8, 0.5)).is_some());
}

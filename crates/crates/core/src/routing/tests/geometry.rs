use super::*;
#[test]
fn point_in_shape_respects_holes() {
    let outer: Ring =
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
    let hole: Ring = [[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]].into();
    let holed = Shape { rings: Box::new([outer, hole]) };
    assert!(contains(&holed, [1.0, 1.0]));
    assert!(!contains(&holed, [5.0, 5.0]));
    assert!(!contains(&holed, [11.0, 5.0]));
    assert_eq!(shape_area(&holed), 96.0);
}

#[test]
fn centroid_of_a_rectangle_and_of_a_degenerate_ring() {
    let rectangle = shape(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
    assert_eq!(center_of(std::slice::from_ref(&rectangle)), [2.0, 1.0]);

    let line = shape(&[(0.0, 0.0), (2.0, 0.0), (4.0, 0.0)]);
    let center = center_of(std::slice::from_ref(&line));
    assert!(center[0].is_finite() && center[1].is_finite());
    assert_eq!(center, [2.0, 0.0]);
}

#[test]
fn distance_to_a_wall_is_measured_to_the_nearest_point_of_the_segment() {
    let square = shape(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(boundary_distance(&square, [5.0, 0.0]), 0.0);
    assert_eq!(boundary_distance(&square, [5.0, 3.0]), 3.0);
    assert_eq!(boundary_distance(&square, [13.0, 14.0]), 5.0); // past the corner
    let to_point = segment_distance([1.0, 1.0], [2.0, 2.0], [2.0, 2.0]);
    assert!((to_point - 2.0_f32.sqrt()).abs() < 1e-6);
}

#[test]
fn straight_lines_must_stay_inside_the_shape() {
    let l = shape_of(&[
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ]);
    assert!(visible(&l, [1.0, 5.0], [1.0, 1.0]));
    assert!(visible(&l, [0.5, 0.5], [5.5, 1.5]));
    assert!(!visible(&l, [1.0, 5.0], [5.0, 1.0]));
    assert!(!visible(&l, [1.0, 4.0], [4.0, 1.0]));
    assert!(visible(&l, [0.0, 0.0], [6.0, 0.0]));
    assert!(visible(&l, [1.0, 3.0], [3.0, 1.0]));
}

#[test]
fn straight_lines_must_not_cross_a_hole() {
    let outer: Ring =
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
    let hole: Ring = [[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]].into();
    let plaza = [Shape { rings: Box::new([outer, hole]) }];
    assert!(!visible(&plaza, [1.0, 5.0], [9.0, 5.0]));
    assert!(visible(&plaza, [1.0, 1.0], [9.0, 1.0]));
    assert!(visible(&plaza, [3.0, 7.0], [7.0, 7.0]));
}

#[test]
fn a_visibility_test_is_not_fooled_by_touching_walls() {
    // Sharing an endpoint, or one end resting on a wall, is not a crossing;
    // an X is.
    assert!(!crosses([0.0, 0.0], [2.0, 0.0], [2.0, 0.0], [2.0, 2.0]));
    assert!(!crosses([0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [1.0, 2.0]));
    assert!(crosses([0.0, 0.0], [2.0, 2.0], [0.0, 2.0], [2.0, 0.0]));
    // parallel
    assert!(!crosses([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]));
}

#[test]
fn only_bending_corners_become_waypoints() {
    let count = |points: &[(f32, f32)]| {
        shape_of(points).iter().flat_map(reflex_corners).count()
    };
    assert_eq!(count(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]), 0);
    assert_eq!(
        count(&[
            (0.0, 0.0),
            (6.0, 0.0),
            (6.0, 2.0),
            (2.0, 2.0),
            (2.0, 6.0),
            (0.0, 6.0)
        ]),
        1
    );
    // Orientation must not matter.
    assert_eq!(
        count(&[
            (0.0, 6.0),
            (2.0, 6.0),
            (2.0, 2.0),
            (6.0, 2.0),
            (6.0, 0.0),
            (0.0, 0.0)
        ]),
        1
    );
    // A vertex in the middle of a straight wall is not a corner.
    assert_eq!(
        count(&[(0.0, 0.0), (2.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]),
        0
    );
    // A hole contributes all four of its corners, a U two.
    let outer: Ring =
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]].into();
    let hole: Ring = [[3.0, 3.0], [7.0, 3.0], [7.0, 7.0], [3.0, 7.0]].into();
    assert_eq!(
        [Shape { rings: Box::new([outer, hole]) }]
            .iter()
            .flat_map(reflex_corners)
            .count(),
        4
    );
    let u = [
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 6.0),
        (4.0, 6.0),
        (4.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ];
    assert_eq!(count(&u), 2);
}

#[test]
fn a_concave_shape_gets_an_interior_point() {
    let u = shape_of(&[
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 6.0),
        (4.0, 6.0),
        (4.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ]);
    let centroid = center_of(&u);
    assert!(
        !contains_any(&u, centroid),
        "the centroid of a U sits in its notch: {centroid:?}"
    );
    assert!(contains_any(&u, interior_point(&u)));

    let convex = shape_of(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
    assert_eq!(interior_point(&convex), [2.0, 1.0]);
}

#[test]
fn a_point_beside_a_wall_snaps_onto_it() {
    let square =
        shape_of(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(closest_boundary_point(&square, [12.0, 5.0]), [10.0, 5.0]);
    assert!(!walkable(&square, [10.2, 5.0]));
    assert!(walkable(&square, [10.0, 5.0]));
}

#[test]
fn facility_labels_fit_concave_and_holed_units() {
    for unit in [
        poly_unit("lift", UnitKind::Elevator, &[&U_SHAPE]),
        poly_unit(
            "wc",
            UnitKind::Restroom,
            &[&square(0., 0., 6., 6.), &square(1., 1., 5., 5.)],
        ),
    ] {
        let polygon = &unit.shape[0];
        let shape = project(polygon, &origin());
        let (center, clearance) = label_placement(polygon, &origin()).unwrap();
        assert!(contains(&shape, center));
        assert!(clearance > meters(0.45));
        assert_eq!(clearance, boundary_distance(&shape, center));
    }
}

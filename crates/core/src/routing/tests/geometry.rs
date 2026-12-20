use super::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn a_segment_along_an_oblique_wall_is_walkable_in_either_direction(
        origin in prop::array::uniform2(-500.0_f32..500.0),
        delta in prop::array::uniform2(1.0_f32..10.0),
    ) {
        let [x, y] = origin;
        let [dx, dy] = delta;
        let a = [x, y];
        let b = [x + dx, y + dy];
        let rectangle = shape_of(&[
            (a[0], a[1]), (b[0], b[1]), (b[0], b[1] + 8.0), (a[0], a[1] + 8.0),
        ]);
        prop_assert!(visible(&rectangle, a, b), "{a:?} to {b:?}");
        prop_assert!(visible(&rectangle, b, a), "{b:?} to {a:?}");
    }
}

#[test]
fn interior_point_handles_a_thin_polygon_at_large_coordinates() {
    let rectangle = shape_of(&[
        (1_000_000.0, 0.0),
        (1_000_001.0, 0.0),
        (1_000_001.0, 0.01),
        (1_000_000.0, 0.01),
    ]);
    assert!(contains_any(&rectangle, interior_point(&rectangle)));
}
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
    assert_eq!(center, [2.0, 0.0]);
}

#[test]
fn distance_to_a_wall_is_measured_to_the_nearest_point_of_the_segment() {
    let square = shape(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(boundary_distance(&square, [5.0, 0.0]), 0.0);
    assert_eq!(boundary_distance(&square, [5.0, 3.0]), 3.0);
    assert_eq!(boundary_distance(&square, [13.0, 14.0]), 5.0);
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
    assert!(!visible(&l, [1.0, 5.0], [5.0, 1.0]));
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
fn waypoints_skip_straight_edges_and_ignore_winding() {
    let mut hall = shape(&[
        (0.0, 0.0),
        (3.0, 0.0),
        (6.0, 0.0),
        (6.0, 2.0),
        (2.0, 2.0),
        (2.0, 6.0),
        (0.0, 6.0),
    ]);
    assert_eq!(reflex_corners(&hall).collect::<Vec<_>>(), [[2.0, 2.0]]);
    hall.rings[0].reverse();
    assert_eq!(reflex_corners(&hall).collect::<Vec<_>>(), [[2.0, 2.0]]);
}

#[test]
fn a_point_beside_a_wall_snaps_onto_it() {
    let square =
        shape_of(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    assert_eq!(closest_boundary_point(&square, [12.0, 5.0]), [10.0, 5.0]);
    assert!(!walkable(&square, [10.2, 5.0]));
    assert!(walkable(&square, [10.0, 5.0]));
}

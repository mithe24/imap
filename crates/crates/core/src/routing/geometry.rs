use super::*;
pub(super) fn project(polygon: &Polygon, projection: &Projection) -> Shape {
    let usable = polygon.rings.first().is_some_and(|r| open_ring(r).len() >= 3);
    if !usable {
        return Shape { rings: Box::default() };
    }
    Shape {
        rings: polygon
            .rings
            .iter()
            .map(|ring| {
                open_ring(ring)
                    .iter()
                    .map(|&p| projection.project(p))
                    .collect::<Ring>()
            })
            .filter(|ring| ring.len() >= 3)
            .collect(),
    }
}

pub(super) fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn wide(p: Point) -> [f64; 2] {
    [f64::from(p[0]), f64::from(p[1])]
}

pub(super) fn edges_of(
    shapes: &[Shape],
) -> impl Iterator<Item = (Point, Point)> + '_ {
    shapes.iter().flat_map(|s| s.rings.iter()).flat_map(|ring| {
        ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
    })
}

pub(super) fn cross_sum(ring: &[Point]) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(p, q)| {
            f64::from(p[0]) * f64::from(q[1])
                - f64::from(q[0]) * f64::from(p[1])
        })
        .sum()
}

pub(super) fn shape_area(shape: &Shape) -> f32 {
    let mut rings = shape.rings.iter().map(|r| (cross_sum(r) / 2.0).abs());
    let exterior = rings.next().unwrap_or(0.0);
    (exterior - rings.sum::<f64>()).max(0.0) as f32
}

pub(super) fn center_of(shapes: &[Shape]) -> Point {
    let largest = shapes
        .iter()
        .max_by(|a, b| shape_area(a).total_cmp(&shape_area(b)))
        .and_then(|s| s.rings.first());
    largest.map_or([0.0, 0.0], |ring| ring_centroid(ring))
}

pub(super) fn interior_point(shapes: &[Shape]) -> Point {
    polylabel(shapes, 0.01)
}

pub(super) fn ring_centroid(ring: &[Point]) -> Point {
    let area = cross_sum(ring) / 2.0;
    if area.abs() < 1e-9 {
        let n = ring.len().max(1) as f32;
        return [
            ring.iter().map(|p| p[0]).sum::<f32>() / n,
            ring.iter().map(|p| p[1]).sum::<f32>() / n,
        ];
    }
    let (mut cx, mut cy) = (0.0_f64, 0.0_f64);
    for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let cross = f64::from(p[0]) * f64::from(q[1])
            - f64::from(q[0]) * f64::from(p[1]);
        cx += (f64::from(p[0]) + f64::from(q[0])) * cross;
        cy += (f64::from(p[1]) + f64::from(q[1])) * cross;
    }
    [(cx / (6.0 * area)) as f32, (cy / (6.0 * area)) as f32]
}

pub(super) fn ring_contains(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

pub(super) fn contains(shape: &Shape, p: Point) -> bool {
    shape.rings.iter().filter(|ring| ring_contains(ring, p)).count() % 2 == 1
}

pub(super) fn contains_any(shapes: &[Shape], p: Point) -> bool {
    shapes.iter().any(|s| contains(s, p))
}

pub(super) fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    distance(p, closest_on_segment(p, a, b))
}

pub(super) fn closest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length_sq = dx * dx + dy * dy;

    if length_sq == 0.0 {
        return a;
    }

    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_sq).clamp(0.0, 1.0);

    [a[0] + t * dx, a[1] + t * dy]
}

pub(super) fn boundary_distance(shape: &Shape, p: Point) -> f32 {
    shape
        .rings
        .iter()
        .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
        .map(|(a, b)| segment_distance(p, *a, *b))
        .fold(f32::INFINITY, f32::min)
}

pub(super) fn closest_boundary_point(shapes: &[Shape], p: Point) -> Point {
    edges_of(shapes)
        .map(|(a, b)| closest_on_segment(p, a, b))
        .min_by(|x, y| distance(p, *x).total_cmp(&distance(p, *y)))
        .unwrap_or(p)
}

pub(super) fn interiors_overlap(a: &Shape, b: &Shape) -> bool {
    let edges = |s| edges_of(std::slice::from_ref(s));
    if edges(a).any(|(p, q)| edges(b).any(|(r, s)| crosses(p, q, r, s))) {
        return true;
    }

    // Without a crossing, the horizontal order of edges is fixed between
    // vertex heights.
    let mut heights: Vec<_> =
        edges(a).chain(edges(b)).map(|(p, _)| p[1]).collect();
    heights.sort_unstable_by(f32::total_cmp);
    heights.dedup();
    heights.windows(2).any(|band| {
        let y = (f64::from(band[0]) + f64::from(band[1])) * 0.5;
        let intervals = |shape| {
            let mut xs: Vec<_> = edges(shape)
                .filter_map(|(p, q)| {
                    let (p, q) = if p[1] <= q[1] { (p, q) } else { (q, p) };
                    let ([x1, y1], [x2, y2]) = (wide(p), wide(q));
                    ((y1 > y) != (y2 > y))
                        .then(|| x1 + (y - y1) * (x2 - x1) / (y2 - y1))
                })
                .collect();
            xs.sort_unstable_by(f64::total_cmp);
            xs
        };
        let left = intervals(a);
        let right = intervals(b);
        left.as_chunks::<2>().0.iter().any(|x| {
            right
                .as_chunks::<2>()
                .0
                .iter()
                .any(|z| x[0].max(z[0]) < x[1].min(z[1]))
        })
    })
}

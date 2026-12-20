use super::*;
#[derive(Clone, Copy)]
struct Cell {
    center: Point,
    half_size: f32,
    distance: f32,
    max: f32,
}

fn signed_distance(shapes: &[Shape], p: Point) -> f32 {
    let distance = edges_of(shapes)
        .map(|(a, b)| segment_distance(p, a, b))
        .fold(f32::INFINITY, f32::min);

    if contains_any(shapes, p) { distance } else { -distance }
}

impl Cell {
    fn new(center: Point, half_size: f32, shapes: &[Shape]) -> Self {
        let distance = signed_distance(shapes, center);
        Self {
            center,
            half_size,
            distance,
            max: distance + half_size * std::f32::consts::SQRT_2,
        }
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.max == other.max
    }
}

impl Eq for Cell {}

impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        self.max.total_cmp(&other.max)
    }
}

pub(super) fn polylabel(shapes: &[Shape], precision: f32) -> Point {
    assert!(!shapes.is_empty());
    assert!(precision.is_finite() && precision > 0.0);

    let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
    let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);

    for (a, b) in edges_of(shapes) {
        for p in [a, b] {
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
            max_x = max_x.max(p[0]);
            max_y = max_y.max(p[1]);
        }
    }

    let width = max_x - min_x;
    let height = max_y - min_y;

    assert!(width.is_finite() && height.is_finite(), "invalid polygon bounds");

    let size = width.min(height);

    if size <= 0.0 {
        return shapes
            .iter()
            .find_map(|s| s.rings.first())
            .map_or([min_x, min_y], |ring| ring[0]);
    }

    let mut best = Cell::new(center_of(shapes), 0.0, shapes);
    if best.distance < 0.0
        && let Some((point, _)) = edges_of(shapes).next()
    {
        best = Cell::new(point, 0.0, shapes);
    }

    // Cover the bounds with one cell. Stepping along the bounds by the short
    // side can stall when that step rounds away at a large coordinate.
    let mid = [min_x.midpoint(max_x), min_y.midpoint(max_y)];
    let half = width.max(height) / 2.0;
    let mut queue = BinaryHeap::from([Cell::new(mid, half, shapes)]);
    let clearance_limit = size / 2.0;

    while let Some(cell) = queue.pop() {
        if cell.distance > best.distance {
            best = cell;
        }
        if cell.max.min(clearance_limit) - best.distance <= precision {
            continue;
        }

        let half = cell.half_size / 2.0;
        for dx in [-half, half] {
            for dy in [-half, half] {
                queue.push(Cell::new(
                    [cell.center[0] + dx, cell.center[1] + dy],
                    half,
                    shapes,
                ));
            }
        }
    }

    best.center
}

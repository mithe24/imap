use super::*;
impl RoutedUnit {
    pub(super) fn snap(&self, p: Point) -> Point {
        if walkable(&self.shape, p) {
            p
        } else {
            closest_boundary_point(&self.shape, p)
        }
    }

    pub(super) fn walk(&self, from: Point, to: Point) -> Option<(f32, Via)> {
        let (a, b) = (self.snap(from), self.snap(to));

        let corners = if visible(&self.shape, a, b) {
            Vec::new()
        } else {
            self.detour(a, b)?
        };

        let stops = std::iter::once(a)
            .chain(corners.iter().copied())
            .chain(std::iter::once(b));

        let length = distance(from, a)
            + stops
                .clone()
                .zip(stops.skip(1))
                .map(|(p, q)| distance(p, q))
                .sum::<f32>()
            + distance(b, to);

        Some((length, corners.into()))
    }

    fn detour(&self, a: Point, b: Point) -> Option<Vec<Point>> {
        let corners = &self.nav.corners;
        let seen_by = |p: Point| -> Vec<bool> {
            corners.iter().map(|&c| visible(&self.shape, p, c)).collect()
        };
        let (from_a, to_b) = (seen_by(a), seen_by(b));

        let count = corners.len();
        let mut cost: Vec<f32> = (0..count)
            .map(|i| {
                if from_a[i] { distance(a, corners[i]) } else { f32::INFINITY }
            })
            .collect();
        let mut previous = vec![usize::MAX; count];
        let mut settled = vec![false; count];

        while let Some(i) = (0..count)
            .filter(|&i| !settled[i] && cost[i].is_finite())
            .min_by(|&x, &y| cost[x].total_cmp(&cost[y]))
        {
            settled[i] = true;
            for &(j, step) in self.nav.links[i].iter() {
                if cost[i] + step < cost[j] {
                    cost[j] = cost[i] + step;
                    previous[j] = i;
                }
            }
        }

        let total = |i: usize| cost[i] + distance(corners[i], b);
        let last = (0..count)
            .filter(|&i| to_b[i] && cost[i].is_finite())
            .min_by(|&x, &y| total(x).total_cmp(&total(y)))?;

        let mut path = vec![corners[last]];
        let mut at = last;
        while previous[at] != usize::MAX {
            at = previous[at];
            path.push(corners[at]);
        }
        path.reverse();
        Some(path)
    }
}

pub(super) fn walkable(shapes: &[Shape], p: Point) -> bool {
    contains_any(shapes, p)
        || shapes
            .iter()
            .any(|s| f64::from(boundary_distance(s, p)) <= f64::EPSILON)
}

pub(super) fn side(from: Point, to: Point, x: Point) -> f64 {
    let (f, t, x) = (wide(from), wide(to), wide(x));
    let length = (t[0] - f[0]).hypot(t[1] - f[1]);
    ((t[0] - f[0]) * (x[1] - f[1]) - (t[1] - f[1]) * (x[0] - f[0]))
        / length.max(f64::MIN_POSITIVE)
}

pub(super) fn crosses(p: Point, q: Point, a: Point, b: Point) -> bool {
    let apart = |x: f64, y: f64| {
        (x > f64::EPSILON && y < -f64::EPSILON)
            || (x < -f64::EPSILON && y > f64::EPSILON)
    };
    apart(side(p, q, a), side(p, q, b)) && apart(side(a, b, p), side(a, b, q))
}

pub(super) fn along(p: Point, q: Point, v: Point) -> Option<f32> {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let t = ((v[0] - p[0]) * dx + (v[1] - p[1]) * dy) / (dx * dx + dy * dy);
    let on_line = f64::from(segment_distance(v, p, q)) <= f64::EPSILON;
    (on_line && t > 0.0 && t < 1.0).then_some(t)
}

pub(super) fn visible(shapes: &[Shape], p: Point, q: Point) -> bool {
    if f64::from(distance(p, q)) <= f64::EPSILON {
        return true;
    }
    let mut cuts = vec![0.0_f32, 1.0];
    for (a, b) in edges_of(shapes) {
        if crosses(p, q, a, b) {
            return false;
        }
        cuts.extend([a, b].into_iter().filter_map(|v| along(p, q, v)));
    }
    cuts.sort_by(f32::total_cmp);

    let length = f64::from(distance(p, q));
    cuts.windows(2)
        .filter(|w| f64::from(w[1] - w[0]) * length > f64::EPSILON)
        .all(|w| {
            let t = (w[0] + w[1]) / 2.0;
            walkable(
                shapes,
                [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t],
            )
        })
}

pub(super) fn reflex_corners(
    shape: &Shape,
) -> impl Iterator<Item = Point> + '_ {
    shape.rings.iter().enumerate().flat_map(|(ring_index, ring)| {
        let orientation = cross_sum(ring).signum();
        let count = ring.len();
        (0..count).filter_map(move |i| {
            let (before, here, after) = (
                wide(ring[(i + count - 1) % count]),
                wide(ring[i]),
                wide(ring[(i + 1) % count]),
            );
            let turn = ((here[0] - before[0]) * (after[1] - here[1])
                - (here[1] - before[1]) * (after[0] - here[0]))
                * orientation;
            let bends =
                if ring_index == 0 { turn < -1e-6 } else { turn > 1e-6 };
            bends.then_some(ring[i])
        })
    })
}

pub(super) fn build_nav(shapes: &[Shape]) -> Nav {
    let corners: Box<[Point]> =
        shapes.iter().flat_map(reflex_corners).collect();
    let links = (0..corners.len())
        .map(|i| {
            (0..corners.len())
                .filter(|&j| j != i && visible(shapes, corners[i], corners[j]))
                .map(|j| (j, distance(corners[i], corners[j])))
                .collect::<Box<[_]>>()
        })
        .collect();
    Nav { corners, links }
}

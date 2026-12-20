use super::*;
const DOOR_TOLERANCE_M: f32 = 0.5;

// Must be finite and nonnegative
fn level_change_cost(kind: UnitKind) -> Option<f32> {
    match kind {
        UnitKind::Stairs => Some(12.0),
        UnitKind::Escalator => Some(10.0),
        UnitKind::Elevator => Some(8.0),
        _ => None,
    }
}
impl Graph {
    pub fn build(indoor: &Indoor, projection: &Projection) -> Self {
        let mut units: Vec<RoutedUnit> = Vec::new();
        for (level_index, level) in indoor.levels.iter().enumerate() {
            for unit in level.units.iter() {
                let shape: Box<[Shape]> = unit
                    .shape
                    .iter()
                    .map(|polygon| project(polygon, projection))
                    .filter(|shape| !shape.rings.is_empty())
                    .collect();
                if shape.is_empty() {
                    continue;
                }
                units.push(RoutedUnit {
                    id: unit.id.clone(),
                    kind: unit.kind,
                    level: level_index,
                    ordinal: level.ordinal,
                    area: shape.iter().map(shape_area).sum(),
                    center: interior_point(&shape),
                    nav: build_nav(&shape),
                    shape,
                });
            }
        }

        let mut nodes: Vec<Node> = Vec::new();
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); units.len()];

        let mut vertical: Vec<usize> = Vec::new();
        for (index, unit) in units.iter().enumerate() {
            if level_change_cost(unit.kind).is_some() {
                members[index].push(nodes.len());
                nodes.push(Node {
                    position: unit.center,
                    ordinal: unit.ordinal,
                });
                vertical.push(index);
            }
        }

        for (level_index, level) in indoor.levels.iter().enumerate() {
            for opening in level.openings.iter() {
                let (Some(first), Some(last)) =
                    (opening.first(), opening.last())
                else {
                    continue;
                };
                if opening.len() < 2 {
                    continue;
                }
                let (a, b) =
                    (projection.project(*first), projection.project(*last));
                let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];

                let touching: Vec<usize> = (0..units.len())
                    .filter(|&u| {
                        units[u].level == level_index
                            && units[u].shape.iter().any(|s| {
                                boundary_distance(s, middle) <= DOOR_TOLERANCE_M
                            })
                    })
                    .collect();
                if touching.len() < 2 {
                    log::trace!(
                        "route: opening at {middle:?} joins fewer than two units"
                    );
                    continue;
                }
                for &u in &touching {
                    members[u].push(nodes.len());
                }
                nodes.push(Node { position: middle, ordinal: level.ordinal });
            }
        }

        let mut edges: Vec<Vec<Edge>> =
            (0..nodes.len()).map(|_| Vec::new()).collect();
        for (unit, unit_members) in members.iter().enumerate() {
            for (i, &a) in unit_members.iter().enumerate() {
                for &b in &unit_members[i + 1..] {
                    let Some((cost, via)) =
                        units[unit].walk(nodes[a].position, nodes[b].position)
                    else {
                        log::debug!(
                            "route: no walk inside unit {:?} between two nodes",
                            units[unit].id
                        );
                        continue;
                    };
                    assert!(cost.is_finite() && cost >= 0.0);
                    let back: Via = via.iter().rev().copied().collect();
                    edges[a].push(Edge { to: b, cost, via });
                    edges[b].push(Edge { to: a, cost, via: back });
                }
            }
        }

        let no_corners: Via = Rc::from(Vec::<Point>::new());
        let node_of = |unit: usize| members[unit][0];
        for (i, &a) in vertical.iter().enumerate() {
            for &b in &vertical[i + 1..] {
                let (ua, ub) = (&units[a], &units[b]);
                let neighbours = ua.level.abs_diff(ub.level) == 1;
                if ua.kind == ub.kind && neighbours && overlap(ua, ub) {
                    let cost = level_change_cost(ua.kind).unwrap_or_default();
                    let (na, nb) = (node_of(a), node_of(b));
                    edges[na].push(Edge {
                        to: nb,
                        cost,
                        via: no_corners.clone(),
                    });
                    edges[nb].push(Edge {
                        to: na,
                        cost,
                        via: no_corners.clone(),
                    });
                }
            }
        }

        log::debug!(
            "route graph: {} unit(s), {} node(s), {} level link(s)",
            units.len(),
            nodes.len(),
            vertical.len()
        );

        Self {
            units: units.into(),
            nodes: nodes.into(),
            members: members.into_iter().map(Vec::into_boxed_slice).collect(),
            edges: edges.into_iter().map(Vec::into_boxed_slice).collect(),
        }
    }
}
fn overlap(a: &RoutedUnit, b: &RoutedUnit) -> bool {
    if a.area <= 0.0 || b.area <= 0.0 {
        return false;
    }

    let inside = |point, shapes: &[Shape]| {
        shapes.iter().any(|shape| {
            contains(shape, point) && boundary_distance(shape, point) > 1e-6
        })
    };
    if inside(a.center, &b.shape)
        || inside(b.center, &a.shape)
        || edges_of(&a.shape).any(|(point, _)| inside(point, &b.shape))
        || edges_of(&b.shape).any(|(point, _)| inside(point, &a.shape))
    {
        return true;
    }

    oriented_edges(&a.shape).any(|(p, q, p_side)| {
        oriented_edges(&b.shape).any(|(r, s, r_side)| {
            crosses(p, q, r, s) || (p_side == r_side && shared_edge(p, q, r, s))
        })
    })
}

fn oriented_edges(
    shapes: &[Shape],
) -> impl Iterator<Item = (Point, Point, bool)> + '_ {
    shapes.iter().flat_map(|shape| {
        shape.rings.iter().enumerate().flat_map(|(i, ring)| {
            let orientation = cross_sum(ring);
            ring.iter().zip(ring.iter().cycle().skip(1)).filter_map(
                move |(&a, &b)| {
                    if orientation == 0.0 || a == b {
                        return None;
                    }
                    let forward = a[0] < b[0] || (a[0] == b[0] && a[1] < b[1]);
                    let interior_left = (orientation > 0.0) == (i == 0);
                    Some(if forward {
                        (a, b, interior_left)
                    } else {
                        (b, a, !interior_left)
                    })
                },
            )
        })
    })
}

// Inputs point in the same canonical direction. Shared boundaries only
// enclose shared area when both floors have interior on the same side.
fn shared_edge(a: Point, b: Point, c: Point, d: Point) -> bool {
    let axis = usize::from((b[0] - a[0]).abs() < (b[1] - a[1]).abs());
    let (a_min, a_max) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
    let (b_min, b_max) = (c[axis].min(d[axis]), c[axis].max(d[axis]));
    a_min.max(b_min) < a_max.min(b_max)
        && side(a, b, c).abs() <= 1e-6
        && side(a, b, d).abs() <= 1e-6
}

use super::*;
use crate::geo::LatLon;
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
                let Some(middle) = opening_midpoint(opening, projection) else {
                    continue;
                };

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
                if ua.kind == ub.kind
                    && neighbours
                    && ua.shape.iter().any(|a| {
                        ub.shape.iter().any(|b| interiors_overlap(a, b))
                    })
                {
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

        let mut unit_ids = std::collections::HashMap::new();
        for (index, unit) in units.iter().enumerate() {
            if let Some(id) = &unit.id {
                unit_ids.entry(id.clone()).or_insert(index);
            }
        }
        Self {
            unit_ids,
            units: units.into(),
            nodes: nodes.into(),
            members: members.into_iter().map(Vec::into_boxed_slice).collect(),
            edges: edges.into_iter().map(Vec::into_boxed_slice).collect(),
        }
    }
}

fn opening_midpoint(
    opening: &[LatLon],
    projection: &Projection,
) -> Option<Point> {
    let points: Vec<_> =
        opening.iter().map(|&p| projection.project(p)).collect();
    let mut remaining =
        points.windows(2).map(|p| distance(p[0], p[1])).sum::<f32>() * 0.5;
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let length = distance(a, b);
        if length > 0.0 && remaining <= length {
            let t = remaining / length;
            return Some(std::array::from_fn(|i| a[i] + t * (b[i] - a[i])));
        }
        remaining -= length;
    }
    (points.len() >= 2).then(|| points[0])
}

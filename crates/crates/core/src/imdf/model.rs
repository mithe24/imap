use crate::geo::LatLon;
#[derive(Debug, Clone)]
pub struct Polygon {
    /// The first ring is the exterior, any others are holes
    pub rings: Box<[Box<[LatLon]>]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Room,
    Walkway,
    Stairs,
    Elevator,
    Escalator,
    Restroom,
    Other,
}

impl UnitKind {
    pub(super) fn from_category(category: &str) -> Self {
        match category {
            "room" => Self::Room,
            "walkway" => Self::Walkway,
            "stairs" => Self::Stairs,
            "elevator" => Self::Elevator,
            "escalator" => Self::Escalator,
            "restroom" => Self::Restroom,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Unit {
    pub id: Option<Box<str>>,
    pub kind: UnitKind,
    pub shape: Box<[Polygon]>,
}

#[derive(Debug, Clone)]
pub struct Level {
    pub ordinal: i32,
    pub outline: Box<[Polygon]>,
    pub units: Box<[Unit]>,
    pub openings: Box<[Box<[LatLon]>]>,
}

#[derive(Debug, Clone)]
pub struct Indoor {
    // sorted by ordinal
    pub levels: Box<[Level]>,
    pub footprints: Box<[Polygon]>,
}

impl Level {
    fn absorb(&mut self, other: Level) {
        self.outline = concat(&self.outline, &other.outline);
        self.units = concat(&self.units, &other.units);
        self.openings = concat(&self.openings, &other.openings);
    }
}

fn concat<T: Clone>(a: &[T], b: &[T]) -> Box<[T]> {
    a.iter().chain(b).cloned().collect()
}

pub(super) fn merge_same_ordinal(levels: Box<[Level]>) -> Box<[Level]> {
    let mut merged: Vec<Level> = Vec::with_capacity(levels.len());
    for level in levels.into_vec() {
        if let Some(last) =
            merged.last_mut().filter(|l| l.ordinal == level.ordinal)
        {
            last.absorb(level);
        } else {
            merged.push(level);
        }
    }
    merged.into_boxed_slice()
}

impl Indoor {
    pub fn ordinals(&self) -> Box<[i32]> {
        let mut ordinals: Vec<i32> =
            self.levels.iter().map(|l| l.ordinal).collect();
        ordinals.dedup();
        ordinals.into_boxed_slice()
    }

    pub fn default_ordinal(&self) -> i32 {
        if self.levels.iter().any(|l| l.ordinal == 0) {
            0
        } else {
            self.levels.first().map_or(0, |l| l.ordinal)
        }
    }

    pub fn points(&self) -> impl Iterator<Item = LatLon> + '_ {
        let on_levels = self.levels.iter().flat_map(|level| {
            level
                .outline
                .iter()
                .chain(level.units.iter().flat_map(|u| u.shape.iter()))
                .flat_map(polygon_points)
                .chain(level.openings.iter().flat_map(|o| o.iter().copied()))
        });
        on_levels.chain(self.footprints.iter().flat_map(polygon_points))
    }
}

fn polygon_points(polygon: &Polygon) -> impl Iterator<Item = LatLon> + '_ {
    polygon.rings.iter().flat_map(|ring| ring.iter().copied())
}

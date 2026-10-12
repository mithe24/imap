use serde::Deserialize;

const EARTH_RADIUS_M: f64 = 6_371_000.0;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

pub fn center_of(mut points: impl Iterator<Item = LatLon>) -> Option<LatLon> {
    let first = points.next()?;
    let (lo, hi) = points.fold((first, first), |(lo, hi), p| {
        (
            LatLon {
                lat: lo.lat.min(p.lat),
                lon: lo.lon.min(p.lon),
            },
            LatLon {
                lat: hi.lat.max(p.lat),
                lon: hi.lon.max(p.lon),
            },
        )
    });
    Some(LatLon {
        lat: (lo.lat + hi.lat) / 2.0,
        lon: (lo.lon + hi.lon) / 2.0,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Projection {
    origin: LatLon,
    cos_lat: f64,
}

impl Projection {
    pub fn centered_on(origin: LatLon) -> Self {
        Self {
            origin,
            cos_lat: origin.lat.to_radians().cos(),
        }
    }

    pub fn project(&self, p: LatLon) -> [f32; 2] {
        let x = (p.lon - self.origin.lon).to_radians()
            * self.cos_lat
            * EARTH_RADIUS_M;
        let y = (p.lat - self.origin.lat).to_radians() * EARTH_RADIUS_M;
        [x as f32, y as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_is_bbox_middle() {
        let pts =
            [LatLon { lat: 0.0, lon: 0.0 }, LatLon { lat: 2.0, lon: 4.0 }];
        let c = center_of(pts.into_iter()).unwrap();
        assert_eq!((c.lat, c.lon), (1.0, 2.0));
    }

    #[test]
    fn origin_projects_to_zero() {
        let o = LatLon {
            lat: 55.0,
            lon: 10.0,
        };
        assert_eq!(Projection::centered_on(o).project(o), [0.0, 0.0]);
    }
}

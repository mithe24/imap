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
            LatLon { lat: lo.lat.min(p.lat), lon: lo.lon.min(p.lon) },
            LatLon { lat: hi.lat.max(p.lat), lon: hi.lon.max(p.lon) },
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
        Self { origin, cos_lat: origin.lat.to_radians().cos() }
    }

    pub fn project(&self, p: LatLon) -> [f32; 2] {
        let x = (p.lon - self.origin.lon).to_radians()
            * self.cos_lat
            * EARTH_RADIUS_M;
        let y = (p.lat - self.origin.lat).to_radians() * EARTH_RADIUS_M;
        [x as f32, y as f32]
    }
}

/// GeoJSON rings repeat their first point at the end; drop that duplicate.
pub fn open_ring(ring: &[LatLon]) -> &[LatLon] {
    match (ring.first(), ring.last()) {
        (Some(first), Some(last)) if ring.len() > 1 && first == last => {
            &ring[..ring.len() - 1]
        }
        _ => ring,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lat: f64, lon: f64) -> LatLon {
        LatLon { lat, lon }
    }

    #[test]
    fn center_is_the_midpoint_of_the_coordinate_extremes() {
        let points = [at(8.0, -2.0), at(-4.0, 7.0), at(0.0, 10.0)];
        let center = Some(at(2.0, 4.0));
        assert_eq!(center_of(std::iter::empty()), None);
        assert_eq!(center_of([points[0]].into_iter()), Some(points[0]));
        assert_eq!(center_of(points.into_iter()), center);
        assert_eq!(center_of(points.into_iter().rev()), center);
    }

    #[test]
    fn projection_scales_degrees_into_meters_at_its_origin() {
        for (lat, longitude_scale) in [(0.0, 1.0), (60.0, 0.5)] {
            let origin = at(lat, -20.0);
            let projection = Projection::centered_on(origin);
            assert_eq!(projection.project(origin), [0.0, 0.0]);
            let [x, y] = projection.project(at(lat + 1.0, -19.0));
            assert!((x - 111_195.0 * longitude_scale).abs() < 10.0, "{x}");
            assert!((y - 111_195.0).abs() < 10.0, "{y}");
        }
    }

    #[test]
    fn an_open_ring_drops_only_an_explicit_closing_vertex() {
        let a = at(0.0, 0.0);
        let b = at(1.0, 0.0);
        let c = at(1.0, 1.0);
        assert_eq!(open_ring(&[]), &[]);
        assert_eq!(open_ring(&[a]), &[a]);
        assert_eq!(open_ring(&[a, b, c]), &[a, b, c]);
        assert_eq!(open_ring(&[a, b, c, a]), &[a, b, c]);
    }
}

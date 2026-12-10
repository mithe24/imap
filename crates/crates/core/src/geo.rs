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
    fn center_of_nothing_is_none() {
        assert!(center_of(std::iter::empty()).is_none());
    }

    #[test]
    fn center_of_one_point_is_that_point() {
        assert_eq!(
            center_of([at(55.0, 10.0)].into_iter()),
            Some(at(55.0, 10.0))
        );
    }

    #[test]
    fn center_is_the_bbox_middle_regardless_of_order_and_sign() {
        let points = [at(2.0, -4.0), at(-6.0, 8.0), at(0.0, 0.0)];
        assert_eq!(center_of(points.into_iter()), Some(at(-2.0, 2.0)));
    }

    #[test]
    fn origin_projects_to_zero() {
        let o = at(55.0, 10.0);
        assert_eq!(Projection::centered_on(o).project(o), [0.0, 0.0]);
    }

    #[test]
    fn north_is_positive_y_and_east_is_positive_x() {
        let projection = Projection::centered_on(at(0.0, 0.0));
        let [x, y] = projection.project(at(0.001, 0.0));
        assert!(y > 0.0 && x == 0.0);
        let [x, y] = projection.project(at(0.0, 0.001));
        assert!(x > 0.0 && y == 0.0);
        let [x, _] = projection.project(at(0.0, -0.001));
        assert!(x < 0.0);
    }

    #[test]
    fn one_degree_of_latitude_is_about_111_km() {
        let [_, y] =
            Projection::centered_on(at(0.0, 0.0)).project(at(1.0, 0.0));
        assert!((y - 111_195.0).abs() < 10.0, "{y}");
    }

    #[test]
    fn longitude_shrinks_with_latitude() {
        let equator =
            Projection::centered_on(at(0.0, 0.0)).project(at(0.0, 1.0))[0];
        let sixty =
            Projection::centered_on(at(60.0, 0.0)).project(at(60.0, 1.0))[0];
        assert!((sixty / equator - 0.5).abs() < 1e-3);
    }
}

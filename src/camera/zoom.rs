pub const MIN_ZOOM: f32 = 0.005;
pub const MAX_ZOOM: f32 = 50.0;

/// Clamp the requested zoom and keep the previous zoom on an unordered input.
pub fn bounded_zoom(requested: f32, previous: f32) -> f32 {
    if requested >= MIN_ZOOM {
        if requested > MAX_ZOOM { MAX_ZOOM } else { requested }
    } else if requested < MIN_ZOOM {
        MIN_ZOOM
    } else {
        previous
    }
}

#[cfg(kani)]
mod proofs {
    use super::{MAX_ZOOM, MIN_ZOOM, bounded_zoom};

    #[kani::proof]
    fn zoom_clamps_every_request_and_preserves_previous_on_nan() {
        let requested = f32::from_bits(kani::any());
        let previous = f32::from_bits(kani::any());
        kani::assume((MIN_ZOOM..=MAX_ZOOM).contains(&previous));

        let expected = if requested.is_nan() {
            previous
        } else {
            requested.clamp(MIN_ZOOM, MAX_ZOOM)
        };
        assert!(
            bounded_zoom(requested, previous).to_bits() == expected.to_bits()
        );
    }
}

pub(crate) struct Press {
    pub pointer: i32,
    pub last: [f32; 2],
    pub dragging: bool,
    pub room: Option<(i32, String)>,
}

impl Press {
    pub fn pan_delta(&mut self, pos: [f32; 2]) -> Option<[f32; 2]> {
        let dx = pos[0] - self.last[0];
        let dy = pos[1] - self.last[1];
        if dx.hypot(dy) > 5.0 {
            self.dragging = true;
        }
        if self.dragging && (dx != 0.0 || dy != 0.0) {
            self.last = pos;
            Some([dx, dy])
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_keeps_its_anchor_until_the_threshold_and_then_tracks_moves() {
        let mut press = Press {
            pointer: 1,
            last: [10.0, 20.0],
            dragging: false,
            room: None,
        };

        assert_eq!(press.pan_delta([10.0, 21.0]), None);
        assert_eq!(press.pan_delta([13.0, 24.0]), None); // Exactly 5 px.
        assert!(!press.dragging);
        assert_eq!(press.pan_delta([16.0, 20.0]), Some([6.0, 0.0]));
        assert_eq!(press.pan_delta([15.0, 22.0]), Some([-1.0, 2.0]));
        assert_eq!(press.pan_delta([15.0, 22.0]), None);
    }
}

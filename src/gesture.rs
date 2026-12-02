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

use crate::imdf::UnitKind;

macro_rules! palette {
    ($($slot:ident => ($name:literal, $rgb:literal)),+ $(,)?) => {
        #[repr(u32)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Slot { $($slot),+ }

        const COLORS: &[(&str, u32)] = &[$(($name, $rgb)),+];
    };
}

palette! {
    Background => ("background", 0x0f1217),
    Floor => ("floor", 0x262c36),
    Wall => ("wall", 0x12151b),
    Footprint => ("footprint", 0x788291),
    Opening => ("opening", 0xf5f5f5),
    Room => ("room", 0x4a6896),
    Walkway => ("walkway", 0xb0b8c4),
    Stairs => ("stairs", 0xe2a040),
    Elevator => ("elevator", 0x966ec8),
    Escalator => ("escalator", 0xc86e96),
    Restroom => ("restroom", 0x5aa08c),
    Other => ("other", 0x5a606c),
    Location => ("location", 0x4285f4),
    Route => ("route", 0xffc400),
    Start => ("start", 0x34a853),
    End => ("end", 0xea4335),
    Low => ("low", 0x67c5dc),
    Med => ("med", 0xffbb55),
    High => ("high", 0xef6565),
}

impl From<UnitKind> for Slot {
    fn from(kind: UnitKind) -> Self {
        match kind {
            UnitKind::Room => Self::Room,
            UnitKind::Walkway => Self::Walkway,
            UnitKind::Stairs => Self::Stairs,
            UnitKind::Elevator => Self::Elevator,
            UnitKind::Escalator => Self::Escalator,
            UnitKind::Restroom => Self::Restroom,
            UnitKind::Other => Self::Other,
        }
    }
}

pub struct Palette(pub [[f32; 4]; COLORS.len()]);

fn rgba(rgb: u32) -> [f32; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r as f32 / 255., g as f32 / 255., b as f32 / 255., 1.]
}

impl Default for Palette {
    fn default() -> Self {
        Self(std::array::from_fn(|i| rgba(COLORS[i].1)))
    }
}

impl Palette {
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let i = COLORS
            .iter()
            .position(|&(key, _)| key == name)
            .ok_or_else(|| format!("unknown map color '{name}'"))?;
        let rgb = value
            .strip_prefix('#')
            .filter(|s| {
                s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())
            })
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .ok_or_else(|| format!("expected #RRGGBB for '{name}'"))?;
        self.0[i] = rgba(rgb);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_override_updates_only_its_gpu_slot() {
        let mut palette = Palette::default();
        let mut expected = palette.0;
        palette.set("room", "#aB00Ff").unwrap();
        expected[Slot::Room as usize] = [171.0 / 255.0, 0.0, 1.0, 1.0];
        assert_eq!(palette.0, expected);
    }

    #[test]
    fn invalid_color_overrides_leave_the_palette_unchanged() {
        let mut palette = Palette::default();
        let original = palette.0;
        for (name, value) in [
            ("missing", "#112233"),
            ("room", "112233"),
            ("room", "#123"),
            ("room", "#11223344"),
            ("room", "#12345g"),
        ] {
            assert!(palette.set(name, value).is_err());
            assert_eq!(palette.0, original);
        }
    }
}

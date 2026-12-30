//! Air quality and key indicators selected in `model.rs`.
use crate::model::{AirLamps, Indicators, KeyLamps};
use purifier_core::indicator;
/// Channels of the lights of a board, at most.
pub const LAMPS: usize = 5;

/// Duty in percent of green and red on 4 and 4 Pro by air band, dim and bright.
const TWO_CHANNEL_DUTY: [[[u8; 2]; 6]; 2] = [
    [[3, 0], [2, 3], [1, 4], [0, 3], [0, 3], [0, 3]],
    [[4, 0], [6, 9], [1, 9], [0, 7], [0, 7], [0, 7]],
];
/// The three colours of the Elite by air band when bright. Dim is a fifth.
const THREE_CHANNEL_DUTY: [[u8; 3]; 6] = [
    [0, 0, 70],
    [100, 50, 40],
    [100, 15, 5],
    [0, 100, 0],
    [0, 100, 0],
    [0, 100, 0],
];

/// A backwards ESP32 boot step uses the full warning colour of the air lamps,
/// including in standby. It never changes key illumination or the saved level.
pub(crate) fn lights(
    layout: Indicators,
    on: bool,
    brightness: u8,
    band: Option<u8>,
    update_warning: bool,
) -> [u8; LAMPS] {
    let level = brightness.min(2);
    let [a, b, c] = match (update_warning, band) {
        (true, _) => layout.air.duty(5, 2),
        (false, Some(band)) if on && level > 0 => layout.air.duty(band, level),
        _ => [0; 3],
    };
    let [first, second] = layout.keys.map_or([0; 2], |keys| keys.duty(on, level));
    [a, b, c, first, second]
}

impl AirLamps {
    fn duty(self, band: u8, level: u8) -> [u8; 3] {
        let dimmed = level == 1;
        match self {
            Self::OneOfThree { dim, bright } => {
                let mut lamps = [0; 3];
                if let Some(lamp) = lamps.get_mut(usize::from(indicator::led(band))) {
                    *lamp = if dimmed { dim } else { bright };
                }
                lamps
            }
            Self::TwoChannelMix => {
                let [green, red] = TWO_CHANNEL_DUTY
                    .get(usize::from(!dimmed))
                    .and_then(|row| row.get(usize::from(band)))
                    .copied()
                    .unwrap_or_default();
                [green, red, 0]
            }
            Self::ThreeChannelMix => THREE_CHANNEL_DUTY
                .get(usize::from(band))
                .copied()
                .unwrap_or_default()
                .map(|v| if dimmed { v / 5 } else { v }),
        }
    }
}

impl KeyLamps {
    fn duty(self, on: bool, level: u8) -> [u8; 2] {
        match (on, level) {
            (false, _) => self.standby,
            (true, 0) => self.dark,
            (true, 1) => self.dim,
            _ => self.bright,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_and_key_duties_are_independently_configurable() {
        let keys = KeyLamps {
            standby: [1, 2],
            dark: [3, 4],
            dim: [5, 6],
            bright: [7, 8],
        };
        let layout = Indicators {
            air: AirLamps::OneOfThree {
                dim: 12,
                bright: 34,
            },
            keys: Some(keys),
        };
        let mixed = Indicators {
            air: AirLamps::TwoChannelMix,
            ..layout
        };
        let no_keys = Indicators {
            keys: None,
            ..layout
        };
        for (on, level, expected) in [
            (false, 0, [1, 2]),
            (true, 0, [3, 4]),
            (true, 1, [5, 6]),
            (true, 2, [7, 8]),
        ] {
            for warning in [false, true] {
                let [a, b, c, k, l] = lights(layout, on, level, Some(0), warning);
                let [x, y, z, j, h] = lights(mixed, on, level, Some(0), warning);
                assert_eq!([k, l], expected);
                assert_eq!([j, h], expected);
                assert_eq!(
                    lights(no_keys, on, level, Some(0), warning),
                    [a, b, c, 0, 0]
                );
                if warning {
                    assert_eq!([a, b, c], [0, 0, 34]);
                    assert_eq!([x, y, z], [0, 7, 0]);
                }
            }
        }
    }
}

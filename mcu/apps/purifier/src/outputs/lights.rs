//! Air quality and key indicators selected in `model.rs`.
use crate::model::{Indicators, outputs};
use product_inputs::Model;
/// Channels of the lights of a board, at most.
pub const LAMPS: usize = 5;

/// Duty in percent of green and red on 4 and 4 Pro by air band, dim and bright.
const FOUR_LIGHT: [[[u8; 2]; 6]; 2] = [
    [[3, 0], [2, 3], [1, 4], [0, 3], [0, 3], [0, 3]],
    [[4, 0], [6, 9], [1, 9], [0, 7], [0, 7], [0, 7]],
];
/// The three colours of the Elite by air band when bright. Dim is a fifth.
const ELITE_LIGHT: [[u8; 3]; 6] = [
    [0, 0, 70],
    [100, 50, 40],
    [100, 15, 5],
    [0, 100, 0],
    [0, 100, 0],
    [0, 100, 0],
];

/// The lights beside the display: the colour of the air, and on Elite and Smartmi the
/// keys. `on`: the unit runs and has no motor fault. `band`: the common air-quality band.
pub(crate) fn lights(
    model: Model,
    on: bool,
    brightness: u8,
    band: Option<u8>,
    single: (Option<u8>, u8),
) -> [u8; LAMPS] {
    let level = brightness.min(2);
    let band = band.filter(|_| on && level > 0).map(usize::from);
    match outputs(model).indicators {
        Indicators::ThreeColour => {
            let mut duty = [0; LAMPS];
            if let Some(channel) = single.0
                && let Some(lamp) = duty.get_mut(usize::from(channel))
            {
                *lamp = single.1;
            }
            duty
        }
        Indicators::TwoColour => {
            let [green, red] = band
                .and_then(|band| {
                    let row = FOUR_LIGHT.get(usize::from(level.checked_sub(1)?))?;
                    row.get(band).copied()
                })
                .unwrap_or_default();
            [green, red, 0, 0, 0]
        }
        Indicators::ThreeColourWithKeys => {
            let colour = band.and_then(|band| ELITE_LIGHT.get(band));
            let [a, b, c] = colour
                .copied()
                .unwrap_or_default()
                .map(|v| if level == 1 { v / 5 } else { v });
            // Switched off, one key shows where the unit goes on.
            let keys = if on && level == 2 { 100 } else { 10 };
            [a, b, c, if on { keys } else { 0 }, keys]
        }
        Indicators::BandWithKeys => {
            let duty = if level == 1 { 15 } else { 30 };
            let mut lamps = [0; LAMPS];
            if let Some(lamp) = band.and_then(|band| lamps.get_mut(band / 2)) {
                *lamp = duty;
            }
            let [a, b, c, ..] = lamps;
            let keys = match level {
                2 if on => 70,
                1 if on => 50,
                _ => 10,
            };
            [a, b, c, keys, 0]
        }
    }
}

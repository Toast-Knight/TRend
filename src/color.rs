use crate::cell::Color;

// The sixteen colours every terminal agrees on by name and disagrees on by value. These are the
// classic VGA-style ones, picked because somebody had to pick.
const ANSI_16: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (128, 0, 0),
    (0, 128, 0),
    (128, 128, 0),
    (0, 0, 128),
    (128, 0, 128),
    (0, 128, 128),
    (192, 192, 192),
    (128, 128, 128),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (0, 0, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

/// Perceived brightness of a color (BT.709 weights, integer), 0 for the
/// terminal default color.
pub fn luminance(color: Color) -> u8 {
    if color.kind == 0 {
        return 0;
    }
    ((u16::from(color.red) * 54 + u16::from(color.green) * 183 + u16::from(color.blue) * 19) / 256)
        as u8
}

/// Unicode shade ramp from empty to full, shared by monochrome presentation
/// and the `Density` encoder.
pub(crate) const SHADE_RAMP: [char; 5] = [' ', '░', '▒', '▓', '█'];

/// ASCII ramp from empty to dense, shared by monochrome presentation and the
/// `Density` encoder.
pub(crate) const ASCII_RAMP: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', '#', '%', '@'];

/// The ramp step for a brightness value.
pub(crate) fn ramp_glyph(ramp: &[char], value: u8) -> char {
    ramp[usize::from(value) * (ramp.len() - 1) / 255]
}

/// The entry of the 256-colour palette nearest to `color`: one of the 6 × 6 × 6 cube's colours or
/// a step of the grey ramp, whichever is closer.
pub const fn ansi256_index(color: Color) -> u8 {
    let (red, green, blue) = (
        cube_step(color.red),
        cube_step(color.green),
        cube_step(color.blue),
    );
    // The grey ramp (232 to 255: 8, 18, ... 238) has finer steps than the cube's diagonal,
    // and reaches the dark greys the cube skips between 0 and 95.
    let average = (color.red as u16 + color.green as u16 + color.blue as u16) / 3;
    let step = if average < 8 {
        0
    } else if average > 238 {
        23
    } else {
        ((average - 3) / 10) as u8
    };
    let grey = 8 + 10 * step;
    let from_cube = distance(
        color,
        CUBE_LEVELS[red as usize],
        CUBE_LEVELS[green as usize],
        CUBE_LEVELS[blue as usize],
    );
    if distance(color, grey, grey, grey) < from_cube {
        232 + step
    } else {
        16 + 36 * red + 6 * green + blue
    }
}

/// The entry of the 16-colour palette nearest to `color`.
pub fn ansi16_index(color: Color) -> u8 {
    let mut best_index = 0;
    let mut best_distance = u32::MAX;
    for (index, &(red, green, blue)) in ANSI_16.iter().enumerate() {
        let red_delta = i32::from(color.red) - i32::from(red);
        let green_delta = i32::from(color.green) - i32::from(green);
        let blue_delta = i32::from(color.blue) - i32::from(blue);
        let distance =
            (red_delta * red_delta + green_delta * green_delta + blue_delta * blue_delta) as u32;
        if distance < best_distance {
            best_distance = distance;
            best_index = index as u8;
        }
    }
    best_index
}

/// The colour of entry `index` of the 256-colour palette: the 16 basic colours, then the
/// 6 × 6 × 6 cube, then 24 greys. The first 16 are a terminal's own to choose; these are the
/// usual ones, and the ones [`ansi16_index`] matches against.
pub const fn ansi256_rgb(index: u8) -> Color {
    match index {
        0..=15 => ansi16_rgb(index),
        16..=231 => {
            let cube = index - 16;
            Color::rgb(
                CUBE_LEVELS[(cube / 36) as usize],
                CUBE_LEVELS[(cube / 6 % 6) as usize],
                CUBE_LEVELS[(cube % 6) as usize],
            )
        }
        _ => {
            let grey = 8 + 10 * (index - 232);
            Color::rgb(grey, grey, grey)
        }
    }
}

/// The colour of entry `index` of the 16-colour palette (`index` is taken modulo 16).
pub const fn ansi16_rgb(index: u8) -> Color {
    let (red, green, blue) = ANSI_16[(index % 16) as usize];
    Color::rgb(red, green, blue)
}

/// The levels each channel takes in the 6 × 6 × 6 colour cube of the 256-colour palette
/// (indices 16 to 231). They are not evenly spaced: the first step is 95.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The cube level nearest to `value`: the boundaries are half way between the levels.
const fn cube_step(value: u8) -> u8 {
    if value < 48 {
        0
    } else if value < 115 {
        1
    } else {
        (value - 35) / 40
    }
}

const fn distance(color: Color, red: u8, green: u8, blue: u8) -> u32 {
    let (r, g, b) = (
        color.red as i32 - red as i32,
        color.green as i32 - green as i32,
        color.blue as i32 - blue as i32,
    );
    (r * r + g * g + b * b) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi256_takes_the_nearest_palette_colour() {
        // The cube's own colours are themselves: its levels are 0, 95, 135, 175, 215, 255.
        assert_eq!(ansi256_index(Color::rgb(95, 95, 95)), 59);
        assert_eq!(ansi256_index(Color::rgb(95, 135, 255)), 16 + 36 + 6 * 2 + 5);
        assert_eq!(ansi256_index(Color::rgb(215, 0, 175)), 16 + 36 * 4 + 3);
        // Half way between two levels goes to the nearer one, not to an even sixth.
        assert_eq!(ansi256_index(Color::rgb(60, 0, 0)), 16 + 36);
        assert_eq!(ansi256_index(Color::rgb(0, 120, 0)), 16 + 6 * 2);
        assert_eq!(ansi256_index(Color::rgb(200, 0, 0)), 16 + 36 * 4);
        // Greys use the ramp, which has the dark greys the cube lacks.
        assert_eq!(ansi256_index(Color::rgb(30, 32, 36)), 234);
        assert_eq!(ansi256_index(Color::rgb(128, 128, 128)), 244);
        assert_eq!(ansi256_index(Color::rgb(8, 8, 8)), 232);
        assert_eq!(ansi256_index(Color::rgb(238, 238, 238)), 255);
        // Every index is the nearest of all 240 colours it could have been.
        let palette = |index: u8| -> (i32, i32, i32) {
            if index >= 232 {
                let grey = 8 + 10 * i32::from(index - 232);
                (grey, grey, grey)
            } else {
                let cube = index - 16;
                let level = |step: u8| i32::from(CUBE_LEVELS[usize::from(step)]);
                (level(cube / 36), level(cube / 6 % 6), level(cube % 6))
            }
        };
        for (red, green, blue) in [
            (33, 37, 43),
            (200, 120, 40),
            (12, 240, 130),
            (90, 90, 110),
            (250, 250, 240),
        ] {
            let chosen = palette(ansi256_index(Color::rgb(red, green, blue)));
            let off = |(r, g, b): (i32, i32, i32)| {
                (r - i32::from(red)).pow(2)
                    + (g - i32::from(green)).pow(2)
                    + (b - i32::from(blue)).pow(2)
            };
            let best = (16..=255_u8)
                .map(|index| off(palette(index)))
                .min()
                .unwrap();
            assert_eq!(off(chosen), best, "{red} {green} {blue}");
        }
    }

    #[test]
    fn converts_rgb_cube_extremes_to_ansi256() {
        assert_eq!(ansi256_index(Color::rgb(0, 0, 0)), 16);
        assert_eq!(ansi256_index(Color::rgb(255, 255, 255)), 231);
        assert_eq!(ansi256_index(Color::rgb(255, 0, 0)), 196);
    }

    #[test]
    fn converts_primary_colors_to_ansi16() {
        assert_eq!(ansi16_index(Color::rgb(255, 0, 0)), 9);
        assert_eq!(ansi16_index(Color::rgb(0, 0, 255)), 12);
    }
}

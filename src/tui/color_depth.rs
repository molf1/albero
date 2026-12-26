// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use ratatui::style::Color;

use crate::color::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorDepth {
    Rgb,
    Ansi256,
    Ansi16,
}

const ANSI16: [(u8, u8, u8); 16] = [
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

const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

pub(crate) fn detect(windows: bool, term: Option<&str>, colorterm: Option<&str>) -> ColorDepth {
    if windows || colorterm.is_some_and(is_truecolor) {
        return ColorDepth::Rgb;
    }
    if term.is_some_and(|value| value.to_ascii_lowercase().contains("256color")) {
        return ColorDepth::Ansi256;
    }
    ColorDepth::Ansi16
}

fn is_truecolor(value: &str) -> bool {
    value.eq_ignore_ascii_case("truecolor") || value.eq_ignore_ascii_case("24bit")
}

pub(crate) fn current() -> ColorDepth {
    let term = std::env::var("TERM").ok();
    let colorterm = std::env::var("COLORTERM").ok();
    detect(cfg!(windows), term.as_deref(), colorterm.as_deref())
}

pub(crate) fn ratatui_color(color: Color32, depth: ColorDepth) -> Color {
    let (r, g, b) = (color.r(), color.g(), color.b());
    match depth {
        ColorDepth::Rgb => Color::Rgb(r, g, b),
        ColorDepth::Ansi256 => Color::Indexed(nearest_256(r, g, b)),
        ColorDepth::Ansi16 => Color::Indexed(nearest_16(r, g, b)),
    }
}

fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    let mut best_index = 0u8;
    let mut best_distance = u32::MAX;
    for index in 0..=255u8 {
        let (cr, cg, cb) = palette_color(index);
        let distance = color_distance((r, g, b), (cr, cg, cb));
        if distance < best_distance {
            best_distance = distance;
            best_index = index;
        }
    }
    best_index
}

fn nearest_16(r: u8, g: u8, b: u8) -> u8 {
    let mut best_index = 0u8;
    let mut best_distance = u32::MAX;
    for (index, &color) in ANSI16.iter().enumerate() {
        let distance = color_distance((r, g, b), color);
        if distance < best_distance {
            best_distance = distance;
            best_index = index as u8;
        }
    }
    best_index
}

fn palette_color(index: u8) -> (u8, u8, u8) {
    if let Some(color) = ANSI16.get(index as usize) {
        return *color;
    }
    if index < 232 {
        let value = index - 16;
        return (
            CUBE_LEVELS[(value / 36) as usize],
            CUBE_LEVELS[((value / 6) % 6) as usize],
            CUBE_LEVELS[(value % 6) as usize],
        );
    }
    let grey = 8 + (index - 232) * 10;
    (grey, grey, grey)
}

fn color_distance(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let dr = i32::from(a.0) - i32::from(b.0);
    let dg = i32::from(a.1) - i32::from(b.1);
    let db = i32::from(a.2) - i32::from(b.2);
    (dr * dr + dg * dg + db * db) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_color_depth_from_environment_values() {
        assert_eq!(detect(true, None, None), ColorDepth::Rgb);
        assert_eq!(detect(false, None, Some("truecolor")), ColorDepth::Rgb);
        assert_eq!(detect(false, None, Some("24bit")), ColorDepth::Rgb);
        assert_eq!(
            detect(false, Some("xterm-256color"), Some("truecolor")),
            ColorDepth::Rgb
        );
        assert_eq!(
            detect(false, Some("xterm-256color"), None),
            ColorDepth::Ansi256
        );
        assert_eq!(
            detect(false, Some("screen-256color"), Some("")),
            ColorDepth::Ansi256
        );
        assert_eq!(detect(false, Some("xterm"), None), ColorDepth::Ansi16);
        assert_eq!(detect(false, None, None), ColorDepth::Ansi16);
    }

    #[test]
    fn palette_lookup_covers_ansi_cube_and_greyscale() {
        assert_eq!(palette_color(0), (0, 0, 0));
        assert_eq!(palette_color(15), (255, 255, 255));
        assert_eq!(palette_color(16), (0, 0, 0));
        assert_eq!(palette_color(231), (255, 255, 255));
        assert_eq!(palette_color(232), (8, 8, 8));
        assert_eq!(palette_color(255), (238, 238, 238));
    }
}

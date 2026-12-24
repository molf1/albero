// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

pub const MAX_COLORS: usize = 255;
const LUT_BITS: usize = 5;
const LUT_DIM: usize = 1 << LUT_BITS;
const LUT_SIZE: usize = LUT_DIM * LUT_DIM * LUT_DIM;
const LUT_SHIFT: u32 = 8 - LUT_BITS as u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SixelPalette {
    colors: Vec<[u8; 3]>,
    lut: Box<[u8]>,
    theme: crate::config::Theme,
}

impl SixelPalette {
    pub fn from_theme(theme: &crate::config::Theme) -> Self {
        let bg = color_rgb(theme.background);
        let anchors_src = [
            theme.surface,
            theme.border,
            theme.text,
            theme.muted,
            theme.accent,
            theme.error,
            theme.addition,
            theme.deletion,
            theme.wood_dark,
            theme.wood_light,
            theme.leaf_dark,
            theme.leaf_light,
            theme.ground,
            theme.accent_soft(),
            theme.secondary(),
            theme.selected_text(),
            theme.ground_dark(),
            theme.error_bg(),
            theme.notice_bg(),
            theme.selection_bg(),
            theme.hover_bg(),
            theme.active_bg(),
        ];
        let mut anchors = Vec::with_capacity(anchors_src.len());
        for color in anchors_src {
            let rgb = color_rgb(color);
            if rgb != bg && !anchors.contains(&rgb) {
                anchors.push(rgb);
            }
        }
        let steps = ((MAX_COLORS - 1) / anchors.len().max(1)).max(2);
        let mut colors = Vec::with_capacity(MAX_COLORS);
        colors.push(bg);
        for anchor in &anchors {
            for step in 0..steps {
                if colors.len() >= MAX_COLORS {
                    break;
                }
                let t = step as f32 / (steps - 1) as f32;
                let rgb = mix_rgb(*anchor, bg, t);
                if !colors.contains(&rgb) {
                    colors.push(rgb);
                }
            }
        }
        let lut = build_lut(&colors);
        Self {
            colors,
            lut,
            theme: theme.clone(),
        }
    }

    pub fn rebuild_for_theme(&mut self, theme: &crate::config::Theme) -> bool {
        if self.theme == *theme {
            return false;
        }
        *self = Self::from_theme(theme);
        true
    }

    #[cfg(test)]
    pub fn colors(&self) -> &[[u8; 3]] {
        &self.colors
    }

    pub fn len(&self) -> usize {
        self.colors.len()
    }

    #[inline]
    fn palette_index(&self, r: u8, g: u8, b: u8) -> u8 {
        let bg = self.colors[0];
        if r == bg[0] && g == bg[1] && b == bg[2] {
            return 0;
        }
        let idx = (((r as usize) >> LUT_SHIFT) << (LUT_BITS * 2))
            | (((g as usize) >> LUT_SHIFT) << LUT_BITS)
            | ((b as usize) >> LUT_SHIFT);
        self.lut[idx]
    }
}

fn color_rgb(color: eframe::egui::Color32) -> [u8; 3] {
    [color.r(), color.g(), color.b()]
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn build_lut(colors: &[[u8; 3]]) -> Box<[u8]> {
    let pal: Vec<[i32; 3]> = colors
        .iter()
        .map(|c| [c[0] as i32, c[1] as i32, c[2] as i32])
        .collect();
    let mut lut = vec![0u8; LUT_SIZE];
    let mut out = 0usize;
    let step = (1usize << LUT_SHIFT) as i32;
    let half = step / 2;
    for r in 0..LUT_DIM as i32 {
        let rr = r * step + half;
        for g in 0..LUT_DIM as i32 {
            let gg = g * step + half;
            for b in 0..LUT_DIM as i32 {
                let bb = b * step + half;
                let mut best = 0usize;
                let mut best_d = i32::MAX;
                for (i, p) in pal.iter().enumerate() {
                    let dr = rr - p[0];
                    let dg = gg - p[1];
                    let db = bb - p[2];
                    let d = dr * dr + dg * dg + db * db;
                    if d < best_d {
                        best_d = d;
                        best = i;
                    }
                }
                lut[out] = best as u8;
                out += 1;
            }
        }
    }
    lut.into_boxed_slice()
}

fn push_rle(out: &mut Vec<u8>, ch: u8, mut count: usize) {
    if count == 6158 {
        count = 6157;
    }
    if count >= 4 {
        while count > 255 {
            out.extend_from_slice(b"!255");
            out.push(ch);
            count -= 255;
        }
        if count > 1 {
            out.push(b'!');
            push_usize(out, count);
            out.push(ch);
        } else if count == 1 {
            out.push(ch);
        }
    } else {
        for _ in 0..count {
            out.push(ch);
        }
    }
}

fn push_usize(out: &mut Vec<u8>, mut v: usize) {
    let mut tmp = [0u8; 8];
    let mut n = 0;
    if v == 0 {
        out.push(b'0');
        return;
    }
    while v > 0 {
        tmp[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    for i in (0..n).rev() {
        out.push(tmp[i]);
    }
}

fn push_percent(out: &mut Vec<u8>, c: u8) {
    push_usize(out, ((c as usize * 100 + 127) / 255).min(100));
}

fn write_palette(out: &mut Vec<u8>, palette: &SixelPalette) {
    for (i, &rgb) in palette.colors.iter().enumerate() {
        out.push(b'#');
        push_usize(out, i);
        out.extend_from_slice(b";2;");
        push_percent(out, rgb[0]);
        out.push(b';');
        push_percent(out, rgb[1]);
        out.push(b';');
        push_percent(out, rgb[2]);
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_region(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride_px: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    w: usize,
    h: usize,
    palette: &SixelPalette,
) {
    let colors = palette.colors.len();
    out.extend_from_slice(b"\x1bP0;1;0q");
    out.extend_from_slice(b"\"1;1;");
    push_usize(out, w);
    out.push(b';');
    push_usize(out, h);
    write_palette(out, palette);

    let mut color_slot = vec![u16::MAX; colors];
    let mut slot_colors: Vec<u16> = Vec::with_capacity(colors);
    let mut slot_last: Vec<usize> = Vec::with_capacity(colors);
    let mut slot_masks: Vec<u8> = Vec::with_capacity(colors * w);
    let mut order: Vec<usize> = Vec::with_capacity(colors);
    let bands = h.div_ceil(6);
    for band in 0..bands {
        let band_y0 = band * 6;
        let rows = (h - band_y0).min(6);
        slot_colors.clear();
        slot_last.clear();
        slot_masks.clear();
        let ry0 = band_y0.max(y0);
        let ry1 = (band_y0 + rows).min(y1);
        if ry0 < ry1 {
            for yy in ry0..ry1 {
                let row_in_band = yy - band_y0;
                let bit = 1u8 << row_in_band;
                let row_base = (yy * stride_px + x0) * 3;
                for x in x0..x1 {
                    let p = row_base + (x - x0) * 3;
                    let idx = palette.palette_index(rgb[p], rgb[p + 1], rgb[p + 2]) as usize;
                    let mut slot = color_slot[idx] as usize;
                    if slot == u16::MAX as usize {
                        slot = slot_colors.len();
                        color_slot[idx] = slot as u16;
                        slot_colors.push(idx as u16);
                        slot_last.push(0);
                        slot_masks.resize((slot + 1) * w, 0);
                    }
                    slot_masks[slot * w + x] |= bit;
                    if x > slot_last[slot] {
                        slot_last[slot] = x;
                    }
                }
            }
        }
        order.clear();
        order.extend(0..slot_colors.len());
        order.sort_unstable_by_key(|&slot| slot_colors[slot]);
        let mut first_color = true;
        for &slot in &order {
            if !first_color {
                out.push(b'$');
            }
            first_color = false;
            let idx = slot_colors[slot];
            out.push(b'#');
            push_usize(out, idx as usize);
            let base = slot * w;
            let end = slot_last[slot];
            let mut x = 0usize;
            while x <= end {
                let ch = 63 + slot_masks[base + x];
                let mut run = 1usize;
                while x + run <= end && 63 + slot_masks[base + x + run] == ch {
                    run += 1;
                }
                push_rle(out, ch, run);
                x += run;
            }
        }
        if band + 1 < bands {
            out.push(b'-');
        }
        for &idx in &slot_colors {
            color_slot[idx as usize] = u16::MAX;
        }
    }
    out.extend_from_slice(b"\x1b\\");
}

/// Appends a complete sixel image (DCS ... ST) for the sub-rectangle (x0, y0, w, h)
/// of the full RGB frame. The sub-rectangle is drawn opaque using the palette
/// including index 0 = background.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride_px: usize,
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    palette: &SixelPalette,
) {
    if w == 0 || h == 0 {
        return;
    }
    encode_region(out, rgb, stride_px, x0, y0, x0 + w, y0 + h, w, h, palette);
}

/// Transparent partial update: only pixels inside (x0..x1, y0..y1) are drawn;
/// the rest of the full-width image stays transparent so the previous frame
/// shows through. The image is `w` pixels wide and `h` pixels tall.
#[allow(clippy::too_many_arguments)]
pub fn encode_partial(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride_px: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    w: usize,
    h: usize,
    palette: &SixelPalette,
) {
    if w == 0 || h == 0 || x0 >= x1 || y0 >= y1 {
        return;
    }
    let x0 = x0.min(w);
    let x1 = x1.min(w);
    let y0 = y0.min(h);
    let y1 = y1.min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    encode_region(out, rgb, stride_px, x0, y0, x1, y1, w, h, palette);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn pct_to_u8(p: u32) -> u8 {
        ((p * 255 + 50) / 100).clamp(0, 255) as u8
    }

    fn parse_uint(data: &[u8], i: &mut usize) -> Result<u32, String> {
        let start = *i;
        let mut value = 0u32;
        while *i < data.len() && data[*i].is_ascii_digit() {
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add((data[*i] - b'0') as u32))
                .ok_or_else(|| "number overflow".to_owned())?;
            *i += 1;
        }
        if *i == start {
            return Err(format!("expected number at {}", *i));
        }
        Ok(value)
    }

    fn parse_nums(data: &[u8], i: &mut usize) -> Result<Vec<u32>, String> {
        let mut nums = Vec::new();
        loop {
            nums.push(parse_uint(data, i)?);
            if *i < data.len() && data[*i] == b';' {
                *i += 1;
            } else {
                break;
            }
        }
        Ok(nums)
    }

    struct SixelDecoder {
        w: usize,
        h: usize,
        rgb: Vec<u8>,
        painted: Vec<bool>,
    }

    impl SixelDecoder {
        fn new(w: usize, h: usize) -> Self {
            Self {
                w,
                h,
                rgb: vec![0; w * h * 3],
                painted: vec![false; w * h],
            }
        }

        fn feed_sequence(&mut self, data: &[u8]) -> Result<(), String> {
            let mut pos = 0usize;
            while pos < data.len() {
                if data[pos..].starts_with(b"\x1bP") {
                    pos += 2;
                } else if data[pos].is_ascii_whitespace() {
                    pos += 1;
                    continue;
                } else {
                    return Err(format!("unexpected byte outside DCS: {}", data[pos]));
                }
                let q = data[pos..]
                    .iter()
                    .position(|&b| b == b'q')
                    .ok_or_else(|| "missing sixel q".to_owned())?
                    + pos;
                let header = std::str::from_utf8(&data[pos..q]).map_err(|_| "bad header")?;
                let params: Vec<i32> = header
                    .split(';')
                    .filter(|part| !part.is_empty())
                    .map(|part| part.parse().unwrap_or(0))
                    .collect();
                let p2 = params.get(1).copied().unwrap_or(0);
                pos = q + 1;
                let end = data[pos..]
                    .windows(2)
                    .position(|w| w == b"\x1b\\")
                    .ok_or_else(|| "missing sixel ST".to_owned())?
                    + pos;
                self.decode_dcs(&data[pos..end], p2)?;
                pos = end + 2;
            }
            Ok(())
        }

        fn decode_dcs(&mut self, body: &[u8], p2: i32) -> Result<(), String> {
            let mut i = 0usize;
            let mut x = 0i32;
            let mut y = 0i32;
            let mut color = 0u32;
            let mut colors: HashMap<u32, [u8; 3]> = HashMap::new();
            while i < body.len() {
                match body[i] {
                    b'"' => {
                        i += 1;
                        let nums = parse_nums(body, &mut i)?;
                        if nums.len() >= 4 {
                            let (pw, ph) = (nums[2] as usize, nums[3] as usize);
                            if pw != self.w || ph != self.h {
                                return Err(format!(
                                    "raster attributes {}x{} != {}x{}",
                                    pw, ph, self.w, self.h
                                ));
                            }
                        }
                    }
                    b'#' => {
                        i += 1;
                        let n = parse_uint(body, &mut i)?;
                        if i < body.len() && body[i] == b';' {
                            i += 1;
                            let vals = parse_nums(body, &mut i)?;
                            if vals.len() >= 4 && vals[0] == 2 {
                                colors.insert(
                                    n,
                                    [pct_to_u8(vals[1]), pct_to_u8(vals[2]), pct_to_u8(vals[3])],
                                );
                            }
                        } else {
                            color = n;
                        }
                    }
                    b'!' => {
                        i += 1;
                        let count = parse_uint(body, &mut i)? as usize;
                        if i >= body.len() {
                            return Err("missing repeat char".to_owned());
                        }
                        let ch = body[i];
                        i += 1;
                        if !(b'?'..=b'~').contains(&ch) {
                            return Err(format!("bad repeat char {ch}"));
                        }
                        for _ in 0..count {
                            self.paint(x, y, color, ch, p2, &colors)?;
                            x += 1;
                        }
                    }
                    b'$' => {
                        x = 0;
                        i += 1;
                    }
                    b'-' => {
                        x = 0;
                        y += 6;
                        i += 1;
                    }
                    ch @ b'?'..=b'~' => {
                        self.paint(x, y, color, ch, p2, &colors)?;
                        x += 1;
                        i += 1;
                    }
                    c if c.is_ascii_whitespace() => i += 1,
                    other => return Err(format!("unexpected sixel byte {other}")),
                }
            }
            Ok(())
        }

        fn paint(
            &mut self,
            x: i32,
            y: i32,
            color: u32,
            ch: u8,
            p2: i32,
            colors: &HashMap<u32, [u8; 3]>,
        ) -> Result<(), String> {
            let bits = ch - 63;
            for bit in 0..6 {
                let px = x;
                let py = y + bit;
                if px < 0 || py < 0 || px as usize >= self.w || py as usize >= self.h {
                    continue;
                }
                let idx = py as usize * self.w + px as usize;
                if bits & (1 << bit) != 0 {
                    let rgb = *colors
                        .get(&color)
                        .ok_or_else(|| format!("undefined color {color}"))?;
                    self.rgb[idx * 3..idx * 3 + 3].copy_from_slice(&rgb);
                    self.painted[idx] = true;
                } else if p2 == 0 {
                    self.rgb[idx * 3..idx * 3 + 3].copy_from_slice(&[0, 0, 0]);
                    self.painted[idx] = true;
                }
            }
            Ok(())
        }
    }

    fn palette_color(palette: &SixelPalette, index: usize) -> [u8; 3] {
        palette.colors()[index % palette.colors().len()]
    }

    fn displayed(rgb: [u8; 3]) -> [u8; 3] {
        let pct = |c: u8| ((c as u32 * 100 + 127) / 255).min(100);
        [
            pct_to_u8(pct(rgb[0])),
            pct_to_u8(pct(rgb[1])),
            pct_to_u8(pct(rgb[2])),
        ]
    }

    fn quantize_frame(rgb: &[u8], palette: &SixelPalette) -> Vec<u8> {
        let mut out = Vec::with_capacity(rgb.len());
        for px in rgb.as_chunks::<3>().0 {
            let idx = palette.palette_index(px[0], px[1], px[2]) as usize;
            out.extend_from_slice(&displayed(palette.colors()[idx]));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rect(
        rgb: &mut [u8],
        w: usize,
        h: usize,
        x: usize,
        y: usize,
        rw: usize,
        rh: usize,
        color: [u8; 3],
    ) {
        for yy in y.min(h)..(y + rh).min(h) {
            for xx in x.min(w)..(x + rw).min(w) {
                let i = (yy * w + xx) * 3;
                rgb[i..i + 3].copy_from_slice(&color);
            }
        }
    }

    fn fill_circle(rgb: &mut [u8], w: usize, h: usize, cx: i32, cy: i32, r: i32, color: [u8; 3]) {
        for yy in (cy - r).max(0)..=(cy + r).min(h as i32 - 1) {
            for xx in (cx - r).max(0)..=(cx + r).min(w as i32 - 1) {
                if (xx - cx).pow(2) + (yy - cy).pow(2) <= r * r {
                    let i = (yy as usize * w + xx as usize) * 3;
                    rgb[i..i + 3].copy_from_slice(&color);
                }
            }
        }
    }

    fn draw_tree_scene(rgb: &mut [u8], palette: &SixelPalette, ox: i32, oy: i32, zoom: i32) {
        let w = 96usize;
        let h = 64usize;
        let trunk = palette_color(palette, 3);
        let canopy = palette_color(palette, 46);
        let label = palette_color(palette, 68);
        let label2 = palette_color(palette, 80);
        let fill = palette_color(palette, 0);
        for px in rgb.as_chunks_mut::<3>().0 {
            px.copy_from_slice(&fill);
        }
        let tw = 5 * zoom;
        let th = 16 * zoom;
        fill_rect(
            rgb,
            w,
            h,
            (40 + ox).max(0) as usize,
            (34 + oy).max(0) as usize,
            tw as usize,
            th as usize,
            trunk,
        );
        for (dx, dy, r) in [(-18, -16, 10), (0, -22, 12), (18, -16, 10), (-8, -8, 8)] {
            fill_circle(
                rgb,
                w,
                h,
                40 + ox + dx * zoom,
                30 + oy + dy * zoom,
                r * zoom,
                canopy,
            );
        }
        fill_rect(
            rgb,
            w,
            h,
            (68 + ox).max(0) as usize,
            (14 + oy).max(0) as usize,
            16,
            5,
            label,
        );
        fill_rect(
            rgb,
            w,
            h,
            (4 + ox).max(0) as usize,
            (52 + oy).max(0) as usize,
            18,
            4,
            label2,
        );
    }

    fn diff_bbox(a: &[u8], b: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                if a[i..i + 3] != b[i..i + 3] {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y + 1);
                }
            }
        }
        any.then_some((min_x, min_y, max_x, max_y))
    }

    fn snap_to_cells(
        bbox: (usize, usize, usize, usize),
        w: usize,
        h: usize,
        cols: usize,
        rows: usize,
    ) -> (usize, usize, usize, usize) {
        let (bx0, by0, bx1, by1) = bbox;
        let c0 = bx0 * cols / w.max(1);
        let c1 = ((bx1 * cols + w - 1) / w.max(1)).min(cols);
        let r0 = by0 * rows / h.max(1);
        let r1 = ((by1 * rows + h - 1) / h.max(1)).min(rows);
        let x0 = c0 * w / cols.max(1);
        let x1 = c1 * w / cols.max(1);
        let y0 = r0 * h / rows.max(1);
        let y1 = r1 * h / rows.max(1);
        (x0, y0, x1, y1)
    }

    #[test]
    fn palette_is_built_from_theme_and_stable_until_theme_changes() {
        let default = crate::config::theme_by_name("default").expect("default theme");
        let paper = crate::config::theme_by_name("paper").expect("paper theme");
        let mut palette = SixelPalette::from_theme(&default);
        assert!(palette.len() > 16 && palette.len() <= MAX_COLORS);
        assert_eq!(palette.colors()[0], color_rgb(default.background));
        assert!(default.is_monochrome());
        for color in [default.accent, default.addition, default.deletion] {
            assert!(palette.colors().contains(&color_rgb(color)));
        }
        let snapshot = palette.clone();
        assert!(!palette.rebuild_for_theme(&default));
        assert_eq!(palette, snapshot);
        assert!(palette.rebuild_for_theme(&paper));
        assert_ne!(palette, snapshot);
        assert_eq!(palette.colors()[0], color_rgb(paper.background));
        assert!(palette.len() > 16 && palette.len() <= MAX_COLORS);
        assert!(!paper.is_monochrome());
    }

    #[test]
    fn decoded_frames_keep_default_monochrome_and_colour_themes_hued() {
        let w = 64usize;
        let h = 36usize;
        let mut decoded_colors = Vec::new();
        for name in ["default", "paper", "classic"] {
            let theme = crate::config::theme_by_name(name).expect("theme");
            let palette = SixelPalette::from_theme(&theme);
            let bg = color_rgb(theme.background);
            let swatches = [theme.accent, theme.addition, theme.deletion];
            let mut rgb = vec![0u8; w * h * 3];
            for px in rgb.as_chunks_mut::<3>().0 {
                px.copy_from_slice(&bg);
            }
            for (i, color) in swatches.iter().enumerate() {
                fill_rect(&mut rgb, w, h, 4 + i * 20, 6, 16, 24, color_rgb(*color));
            }
            let mut stream = Vec::new();
            encode(&mut stream, &rgb, w, 0, 0, w, h, &palette);
            let mut decoder = SixelDecoder::new(w, h);
            decoder.feed_sequence(&stream).expect("valid sixel stream");
            assert_eq!(
                &decoder.rgb[0..3],
                &displayed(bg),
                "{name}: background colour"
            );
            let mut decoded = Vec::new();
            for (i, color) in swatches.iter().enumerate() {
                let x = 4 + i * 20 + 8;
                let y = 18;
                let p = (y * w + x) * 3;
                let got = [decoder.rgb[p], decoder.rgb[p + 1], decoder.rgb[p + 2]];
                let want = color_rgb(*color);
                let spread = got.iter().max().unwrap() - got.iter().min().unwrap();
                if theme.is_monochrome() {
                    assert_eq!(spread, 0, "{name}: swatch {i} must stay grayscale: {got:?}");
                } else {
                    assert!(
                        spread >= 20,
                        "{name}: swatch {i} lost its hue: got {got:?} from {want:?}"
                    );
                    let max_channel = |c: [u8; 3]| {
                        let mut idx = 0;
                        for j in 1..3 {
                            if c[j] > c[idx] {
                                idx = j;
                            }
                        }
                        idx
                    };
                    assert_eq!(
                        max_channel(got),
                        max_channel(want),
                        "{name}: swatch {i} hue shifted: got {got:?} from {want:?}"
                    );
                }
                let dist = got
                    .iter()
                    .zip(want.iter())
                    .map(|(a, b)| (*a as i32 - *b as i32).pow(2))
                    .sum::<i32>();
                assert!(
                    dist <= 45 * 45,
                    "{name}: swatch {i} too far from theme colour: got {got:?} from {want:?}"
                );
                decoded.push(got);
            }
            decoded_colors.push(decoded);
        }
        assert_ne!(decoded_colors[0], decoded_colors[1]);
        assert_ne!(decoded_colors[1], decoded_colors[2]);
    }

    #[test]
    fn full_and_partial_frames_decode_to_quantized_raster() {
        let w = 96usize;
        let h = 64usize;
        let palette = SixelPalette::from_theme(
            &crate::config::theme_by_name("default").expect("default theme"),
        );
        let mut frames: Vec<Vec<u8>> = Vec::new();

        let mut start = vec![0u8; w * h * 3];
        draw_tree_scene(&mut start, &palette, 0, 0, 1);
        frames.push(start);

        let mut zoom = vec![0u8; w * h * 3];
        draw_tree_scene(&mut zoom, &palette, -6, -2, 2);
        frames.push(zoom);

        let mut pan = vec![0u8; w * h * 3];
        draw_tree_scene(&mut pan, &palette, -14, 1, 2);
        frames.push(pan.clone());

        let mut hover = pan;
        let highlight = palette_color(&palette, 81);
        fill_rect(&mut hover, w, h, 52, 14, 17, 6, highlight);
        frames.push(hover.clone());

        let mut minimap = hover;
        let mini = palette_color(&palette, 112);
        let border = palette_color(&palette, 82);
        fill_rect(&mut minimap, w, h, 78, 4, 16, 13, mini);
        fill_rect(&mut minimap, w, h, 78, 4, 16, 1, border);
        fill_rect(&mut minimap, w, h, 78, 16, 16, 1, border);
        fill_rect(&mut minimap, w, h, 78, 4, 1, 13, border);
        fill_rect(&mut minimap, w, h, 93, 4, 1, 13, border);
        fill_rect(&mut minimap, w, h, 82, 7, 4, 3, border);
        frames.push(minimap);

        let quantized: Vec<Vec<u8>> = frames
            .iter()
            .map(|frame| quantize_frame(frame, &palette))
            .collect();
        let mut stream = Vec::new();
        let mut decoder = SixelDecoder::new(w, h);
        encode(&mut stream, &frames[0], w, 0, 0, w, h, &palette);
        decoder.feed_sequence(&stream).expect("valid sixel stream");
        let unpainted: Vec<(usize, usize)> = decoder
            .painted
            .iter()
            .enumerate()
            .filter(|(_, p)| !**p)
            .map(|(i, _)| (i % w, i / w))
            .take(80)
            .collect();
        if !unpainted.is_empty() {
            panic!("full frame unpainted coords: {unpainted:?}");
        }
        assert_eq!(decoder.rgb, quantized[0], "full frame decode != raster");
        for (step, pair) in quantized.windows(2).enumerate() {
            let bbox = diff_bbox(&pair[0], &pair[1], w, h).expect("frame must change");
            let (x0, y0, x1, y1) = snap_to_cells(bbox, w, h, 12, 8);
            let mut part = Vec::new();
            encode_partial(
                &mut part,
                &frames[step + 1],
                w,
                x0,
                y0,
                x1,
                y1,
                w,
                h,
                &palette,
            );
            stream.extend_from_slice(&part);
            decoder.feed_sequence(&part).expect("valid partial sixel");
            if decoder.rgb != pair[1] {
                let mut count = 0usize;
                let mut first = None;
                for i in (0..decoder.rgb.len()).step_by(3) {
                    if decoder.rgb[i..i + 3] != pair[1][i..i + 3] {
                        count += 1;
                        if first.is_none() {
                            first = Some((
                                (i / 3) % w,
                                (i / 3) / w,
                                decoder.rgb[i..i + 3].to_vec(),
                                pair[1][i..i + 3].to_vec(),
                            ));
                        }
                    }
                }
                panic!(
                    "partial step {step} rect=({x0},{y0},{x1},{y1}) bbox={bbox:?}: {count} pixels differ, first={first:?}"
                );
            }
        }
    }
}

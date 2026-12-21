pub const MAX_LEVELS: usize = 48;

pub struct SixelPalette {
    pub levels: usize,
    pub(crate) percents: Vec<u8>,
    lut: [u8; 256],
}

impl SixelPalette {
    pub fn new(levels: usize) -> Self {
        let levels = levels.clamp(4, MAX_LEVELS);
        let mut percents = Vec::with_capacity(levels);
        let min_p = 4u32;
        let max_p = 96u32;
        for i in 0..levels {
            let p = if levels == 1 {
                (min_p + max_p) / 2
            } else {
                min_p + (max_p - min_p) * i as u32 / (levels as u32 - 1)
            };
            percents.push(p as u8);
        }
        let mut lut = [0u8; 256];
        for (lum, slot) in lut.iter_mut().enumerate() {
            let mut best = 1usize;
            let mut best_d = i32::MAX;
            for (i, &p) in percents.iter().enumerate() {
                let v = (p as i32 * 255 + 50) / 100;
                let d = (lum as i32 - v).abs();
                if d < best_d {
                    best_d = d;
                    best = i + 1;
                }
            }
            *slot = best as u8;
        }
        Self {
            levels,
            percents,
            lut,
        }
    }

    #[inline]
    fn palette_index(&self, r: u8, g: u8, b: u8, bg: [u8; 3]) -> u8 {
        if r == bg[0] && g == bg[1] && b == bg[2] {
            return 0;
        }
        let lum = ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29 + 128) >> 8) as usize;
        self.lut[lum]
    }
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

/// Appends a complete sixel image (DCS ... ST) for the sub-rectangle (x0, y0, w, h)
/// of the full RGB frame. The sub-rectangle is drawn opaque using the palette
/// including index 0 = background.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride_px: usize,
    bg: [u8; 3],
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    palette: &SixelPalette,
) {
    if w == 0 || h == 0 {
        return;
    }
    let colors = palette.levels + 1;
    out.extend_from_slice(b"\x1bP0;1;0q");
    out.extend_from_slice(b"\"1;1;");
    push_usize(out, w);
    out.push(b';');
    push_usize(out, h);
    // Palette 0 is the background, 1..=levels are grayscale ramps.
    out.extend_from_slice(b"#0;2;");
    for (i, &c) in bg.iter().enumerate() {
        if i > 0 {
            out.push(b';');
        }
        push_usize(out, ((c as usize * 100 + 127) / 255).min(100));
    }
    for (i, &p) in palette.percents.iter().enumerate() {
        out.push(b'#');
        push_usize(out, i + 1);
        out.extend_from_slice(b";2;");
        push_usize(out, p as usize);
        out.push(b';');
        push_usize(out, p as usize);
        out.push(b';');
        push_usize(out, p as usize);
    }

    let masks_len = colors * w;
    let mut masks = vec![0u8; masks_len];
    let mut present = vec![false; colors];
    let mut last_x = vec![0usize; colors];
    let bands = h.div_ceil(6);
    for band in 0..bands {
        masks.fill(0);
        present.fill(false);
        let rows = (h - band * 6).min(6);
        for row in 0..rows {
            let yy = y0 + band * 6 + row;
            let row_base = (yy * stride_px + x0) * 3;
            let bit = 1u8 << row;
            for x in 0..w {
                let p = row_base + x * 3;
                let idx = palette.palette_index(rgb[p], rgb[p + 1], rgb[p + 2], bg) as usize;
                masks[idx * w + x] |= bit;
                present[idx] = true;
                last_x[idx] = x;
            }
        }
        let mut first_color = true;
        for idx in 0..colors {
            if !present[idx] {
                continue;
            }
            if !first_color {
                out.push(b'$');
            }
            first_color = false;
            out.push(b'#');
            push_usize(out, idx);
            let base = idx * w;
            let end = last_x[idx];
            let mut x = 0usize;
            while x <= end {
                let ch = 63 + masks[base + x];
                let mut run = 1usize;
                while x + run <= end && 63 + masks[base + x + run] == ch {
                    run += 1;
                }
                push_rle(out, ch, run);
                x += run;
            }
        }
        if band + 1 < bands {
            out.push(b'-');
        }
    }
    out.extend_from_slice(b"\x1b\\");
}

/// Transparent partial update: only pixels inside (x0..x1, y0..y1) are drawn;
/// the rest of the full-width image stays transparent so the previous frame
/// shows through. The image is `w` pixels wide and `h` pixels tall.
#[allow(clippy::too_many_arguments)]
pub fn encode_partial(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride_px: usize,
    bg: [u8; 3],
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
    let colors = palette.levels + 1;
    out.extend_from_slice(b"\x1bP0;1;0q");
    out.extend_from_slice(b"\"1;1;");
    push_usize(out, w);
    out.push(b';');
    push_usize(out, h);
    out.extend_from_slice(b"#0;2;");
    for (i, &c) in bg.iter().enumerate() {
        if i > 0 {
            out.push(b';');
        }
        push_usize(out, ((c as usize * 100 + 127) / 255).min(100));
    }
    for (i, &p) in palette.percents.iter().enumerate() {
        out.push(b'#');
        push_usize(out, i + 1);
        out.extend_from_slice(b";2;");
        push_usize(out, p as usize);
        out.push(b';');
        push_usize(out, p as usize);
        out.push(b';');
        push_usize(out, p as usize);
    }

    let mut masks = vec![0u8; colors * w];
    let mut present = vec![false; colors];
    let mut last_x = vec![0usize; colors];
    let bands = h.div_ceil(6);
    for band in 0..bands {
        masks.fill(0);
        present.fill(false);
        let band_y0 = band * 6;
        let band_y1 = (band_y0 + 6).min(h);
        if band_y1 > y0 && band_y0 < y1 {
            let rows = band_y1 - band_y0;
            for row in 0..rows {
                let yy = band_y0 + row;
                if yy < y0 || yy >= y1 {
                    continue;
                }
                let row_base = (yy * stride_px + x0) * 3;
                let bit = 1u8 << row;
                for x in x0..x1 {
                    let p = row_base + (x - x0) * 3;
                    let idx = palette.palette_index(rgb[p], rgb[p + 1], rgb[p + 2], bg) as usize;
                    masks[idx * w + x] |= bit;
                    present[idx] = true;
                    last_x[idx] = x;
                }
            }
        }
        let mut first_color = true;
        for idx in 0..colors {
            if !present[idx] {
                continue;
            }
            if !first_color {
                out.push(b'$');
            }
            first_color = false;
            out.push(b'#');
            push_usize(out, idx);
            let base = idx * w;
            let end = last_x[idx];
            let mut x = 0usize;
            while x <= end {
                let ch = 63 + masks[base + x];
                let mut run = 1usize;
                while x + run <= end && 63 + masks[base + x + run] == ch {
                    run += 1;
                }
                push_rle(out, ch, run);
                x += run;
            }
        }
        if band + 1 < bands {
            out.push(b'-');
        }
    }
    out.extend_from_slice(b"\x1b\\");
}

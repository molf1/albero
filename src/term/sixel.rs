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
        last_x.fill(0);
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
                if x > last_x[idx] {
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
        last_x.fill(0);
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
                    if x > last_x[idx] {
                        last_x[idx] = x;
                    }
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

    fn level_color(palette: &SixelPalette, level: usize) -> [u8; 3] {
        let p = palette.percents[level.clamp(0, palette.percents.len() - 1)] as u32;
        let v = pct_to_u8(p);
        [v, v, v]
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
        rgb.fill(0);
        let trunk = level_color(palette, 2);
        let canopy = level_color(palette, 7);
        let label = level_color(palette, 10);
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
            label,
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
    fn full_and_partial_frames_decode_pixel_exact() {
        let w = 96usize;
        let h = 64usize;
        let bg = [0u8, 0, 0];
        let palette = SixelPalette::new(12);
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
        let highlight = level_color(&palette, 11);
        fill_rect(&mut hover, w, h, 52, 14, 17, 6, highlight);
        frames.push(hover.clone());

        let mut minimap = hover;
        let mini = level_color(&palette, 8);
        let border = level_color(&palette, 11);
        fill_rect(&mut minimap, w, h, 78, 4, 16, 13, mini);
        fill_rect(&mut minimap, w, h, 78, 4, 16, 1, border);
        fill_rect(&mut minimap, w, h, 78, 16, 16, 1, border);
        fill_rect(&mut minimap, w, h, 78, 4, 1, 13, border);
        fill_rect(&mut minimap, w, h, 93, 4, 1, 13, border);
        fill_rect(&mut minimap, w, h, 82, 7, 4, 3, border);
        frames.push(minimap);

        let mut stream = Vec::new();
        let mut decoder = SixelDecoder::new(w, h);
        encode(&mut stream, &frames[0], w, bg, 0, 0, w, h, &palette);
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
        assert_eq!(decoder.rgb, frames[0], "full frame decode != raster");
        for (step, pair) in frames.windows(2).enumerate() {
            let bbox = diff_bbox(&pair[0], &pair[1], w, h).expect("frame must change");
            let (x0, y0, x1, y1) = snap_to_cells(bbox, w, h, 12, 8);
            let mut part = Vec::new();
            encode_partial(&mut part, &pair[1], w, bg, x0, y0, x1, y1, w, h, &palette);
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

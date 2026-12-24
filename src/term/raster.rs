// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::collections::HashMap;
use std::sync::Barrier;

use eframe::egui::epaint::{ClippedPrimitive, ImageData, Primitive, Vertex};
use eframe::egui::{Pos2, Rect, TextureId};

const F_VALID: u16 = 1;
const F_TL0: u16 = 2;
const F_TL1: u16 = 4;
const F_TL2: u16 = 8;
const F_WHITE: u16 = 16;
const F_UNIFORM: u16 = 32;

struct Texture {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

#[derive(Clone, Copy, Default)]
struct PTri {
    x0: i16,
    y0: i16,
    x1: i16,
    y1: i16,
    flags: u16,
    tex: u16,
    uv: u32,
    e0: f32,
    e1: f32,
    e2: f32,
    d0a: f32,
    d1a: f32,
    d2a: f32,
    d0b: f32,
    d1b: f32,
    d2b: f32,
    inv_area: f32,
    c: [u8; 12],
}

pub struct Rasterizer {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    prev: Vec<u8>,
    pub has_prev: bool,
    pub bg: [u8; 3],
    pub stat_tris: u64,
    pub stat_px: u64,
    pub stat_text_px: u64,
    prep: Vec<PTri>,
    uvpool: Vec<[f32; 6]>,
    textures: HashMap<TextureId, Texture>,
}

impl Rasterizer {
    pub fn new(bg: [u8; 3]) -> Self {
        Self {
            w: 0,
            h: 0,
            rgb: Vec::new(),
            prev: Vec::new(),
            has_prev: false,
            bg,
            stat_tris: 0,
            stat_px: 0,
            stat_text_px: 0,
            prep: Vec::new(),
            uvpool: Vec::new(),
            textures: HashMap::new(),
        }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        if self.w == w && self.h == h {
            return;
        }
        self.w = w;
        self.h = h;
        self.rgb = vec![0; w * h * 3];
        self.prev = vec![0; w * h * 3];
        self.has_prev = false;
    }

    pub fn apply_textures(&mut self, delta: &eframe::egui::epaint::textures::TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let ImageData::Color(img) = &d.image;
                let (iw, ih) = (img.width(), img.height());
                let raw = img.as_raw();
                match d.pos {
                    None => {
                        self.textures.insert(
                            *id,
                            Texture {
                                w: iw,
                                h: ih,
                                px: raw.to_vec(),
                            },
                        );
                    }
                    Some([px, py]) => {
                        if let Some(tex) = self.textures.get_mut(id)
                            && px + iw <= tex.w
                            && py + ih <= tex.h
                        {
                            for row in 0..ih {
                                let src = row * iw * 4;
                                let dst = ((py + row) * tex.w + px) * 4;
                                tex.px[dst..dst + iw * 4].copy_from_slice(&raw[src..src + iw * 4]);
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn mark_clean(&mut self) {
        self.prev.copy_from_slice(&self.rgb);
        self.has_prev = true;
    }

    pub fn dirty_bbox(&self) -> Option<(usize, usize, usize, usize)> {
        if !self.has_prev || self.prev.len() != self.rgb.len() {
            return Some((0, 0, self.w, self.h));
        }
        let w = self.w;
        let h = self.h;
        let cur = &self.rgb;
        let old = &self.prev;
        let mut min_y = h;
        let mut max_y = 0usize;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut any = false;
        for y in 0..h {
            let row = y * w * 3;
            let c = &cur[row..row + w * 3];
            let o = &old[row..row + w * 3];
            if c == o {
                continue;
            }
            any = true;
            min_y = min_y.min(y);
            max_y = y;
            for x in 0..w {
                let i = x * 3;
                if c[i] != o[i] || c[i + 1] != o[i + 1] || c[i + 2] != o[i + 2] {
                    if x < min_x {
                        min_x = x;
                    }
                    if x + 1 > max_x {
                        max_x = x + 1;
                    }
                }
            }
        }
        if any {
            Some((min_x, min_y, max_x, max_y + 1))
        } else {
            None
        }
    }

    pub fn dirty_rects(&self, tile: usize) -> Option<Vec<(usize, usize, usize, usize)>> {
        let w = self.w;
        let h = self.h;
        if w == 0 || h == 0 {
            return None;
        }
        if !self.has_prev || self.prev.len() != self.rgb.len() {
            return Some(vec![(0, 0, w, h)]);
        }
        let tile = tile.max(1);
        let tw = w.div_ceil(tile);
        let th = h.div_ceil(tile);
        let mut tiles = vec![false; tw * th];
        let cur = &self.rgb;
        let old = &self.prev;
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        for y in 0..h {
            let row = y * w * 3;
            let c = &cur[row..row + w * 3];
            let o = &old[row..row + w * 3];
            if c == o {
                continue;
            }
            let ty = y / tile;
            let mut row_any = false;
            for x in 0..w {
                let i = x * 3;
                if c[i] != o[i] || c[i + 1] != o[i + 1] || c[i + 2] != o[i + 2] {
                    any = true;
                    row_any = true;
                    tiles[ty * tw + x / tile] = true;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x + 1);
                }
            }
            if row_any {
                min_y = min_y.min(y);
                max_y = y + 1;
            }
        }
        if !any {
            return None;
        }
        let mut visited = vec![false; tw * th];
        let mut rects = Vec::new();
        let mut covered = 0usize;
        for ty in 0..th {
            for tx in 0..tw {
                if !tiles[ty * tw + tx] || visited[ty * tw + tx] {
                    continue;
                }
                let mut x1 = tx;
                while x1 + 1 < tw && tiles[ty * tw + x1 + 1] && !visited[ty * tw + x1 + 1] {
                    x1 += 1;
                }
                let mut y1 = ty;
                'grow: while y1 + 1 < th {
                    for cx in tx..=x1 {
                        let idx = (y1 + 1) * tw + cx;
                        if !tiles[idx] || visited[idx] {
                            break 'grow;
                        }
                    }
                    y1 += 1;
                }
                for yy in ty..=y1 {
                    for xx in tx..=x1 {
                        visited[yy * tw + xx] = true;
                        covered += 1;
                    }
                }
                rects.push((
                    tx * tile,
                    ty * tile,
                    ((x1 + 1) * tile).min(w),
                    ((y1 + 1) * tile).min(h),
                ));
            }
        }
        if rects.len() > 24 || covered * 100 > tw * th * 55 {
            Some(vec![(min_x, min_y, max_x, max_y)])
        } else {
            Some(rects)
        }
    }

    pub fn render(&mut self, primitives: &[ClippedPrimitive], pixels_per_point: f32) {
        self.render_inner(Background::Fill, primitives, pixels_per_point);
    }

    pub fn render_in_place(&mut self, primitives: &[ClippedPrimitive], pixels_per_point: f32) {
        self.render_inner(Background::Keep, primitives, pixels_per_point);
    }

    pub fn restore_rects(&mut self, base: &[u8], rects: &[(usize, usize, usize, usize)]) {
        if base.len() != self.rgb.len() {
            return;
        }
        let w = self.w;
        let h = self.h;
        for &(x0, y0, x1, y1) in rects {
            let x0 = x0.min(w);
            let x1 = x1.min(w);
            let y0 = y0.min(h);
            let y1 = y1.min(h);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            for y in y0..y1 {
                let a = (y * w + x0) * 3;
                let b = (y * w + x1) * 3;
                self.rgb[a..b].copy_from_slice(&base[a..b]);
            }
        }
    }

    fn render_inner(
        &mut self,
        background: Background,
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
    ) {
        let w = self.w;
        let h = self.h;
        if w == 0 || h == 0 {
            return;
        }
        let bg = self.bg;
        match background {
            Background::Keep => {}
            Background::Fill => {
                for px in self.rgb.as_chunks_mut::<3>().0 {
                    px[0] = bg[0];
                    px[1] = bg[1];
                    px[2] = bg[2];
                }
            }
        }
        self.stat_tris = 0;
        self.stat_px = 0;
        self.stat_text_px = 0;
        let ppp = pixels_per_point.max(0.1);
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(w as f32 / ppp, h as f32 / ppp));

        let mut entries: Vec<Entry<'_>> = Vec::new();
        let mut texs: Vec<&Texture> = Vec::new();
        let mut total = 0usize;
        for prim in primitives {
            let Primitive::Mesh(mesh) = &prim.primitive else {
                continue;
            };
            let clip = prim.clip_rect.intersect(screen);
            if clip.width() <= 0.0 || clip.height() <= 0.0 {
                continue;
            }
            let Some(tex) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let tex_idx = match texs.iter().position(|t| std::ptr::eq(*t, tex)) {
                Some(i) => i as u16,
                None => {
                    texs.push(tex);
                    (texs.len() - 1) as u16
                }
            };
            let cx0 = (clip.min.x * ppp).floor().max(0.0) as i32;
            let cy0 = (clip.min.y * ppp).floor().max(0.0) as i32;
            let cx1 = (clip.max.x * ppp).ceil().min(w as f32) as i32;
            let cy1 = (clip.max.y * ppp).ceil().min(h as f32) as i32;
            if cx0 >= cx1 || cy0 >= cy1 {
                continue;
            }
            let tri_count = mesh.indices.len() / 3;
            if tri_count == 0 {
                continue;
            }
            entries.push(Entry {
                indices: &mesh.indices,
                verts: &mesh.vertices,
                clip: [cx0, cy0, cx1, cy1],
                tex: tex_idx,
                tri_start: total,
                tri_count,
            });
            total += tri_count;
        }
        if total == 0 || texs.is_empty() {
            return;
        }
        self.prep.resize(total, PTri::default());
        self.uvpool.resize(total, [0.0; 6]);

        let avail = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let nthreads = avail.clamp(1, 8).min(total.max(1)).min(h.max(1));
        let single = nthreads <= 1 || total < 2500 || w.saturating_mul(h) <= 600_000;

        let Rasterizer {
            rgb, prep, uvpool, ..
        } = self;
        let entries_ref = &entries;
        let texs_ref: &[&Texture] = &texs;

        if single {
            prepare_range(entries_ref, 0, prep, uvpool, ppp);
            let (px, text_px) = raster_band(rgb, w, 0, h as i32, prep, uvpool, texs_ref, bg);
            self.stat_px = px;
            self.stat_text_px = text_px;
            self.stat_tris = total as u64;
            return;
        }

        let prep_addr = prep.as_mut_ptr() as usize;
        let uv_addr = uvpool.as_mut_ptr() as usize;
        let rgb_addr = rgb.as_mut_ptr() as usize;
        let barrier = Barrier::new(nthreads);
        let mut chunks: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(nthreads);
        {
            let mut tri_base = 0usize;
            let mut row_base = 0usize;
            for t in 0..nthreads {
                let left = nthreads - t;
                let rem_t = total - tri_base;
                let take_t = rem_t.div_ceil(left);
                let rem_r = h - row_base;
                let take_r = rem_r.div_ceil(left);
                chunks.push((tri_base, tri_base + take_t, row_base, row_base + take_r));
                tri_base += take_t;
                row_base += take_r;
            }
        }
        let (px, text_px) = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(nthreads);
            for &(ts, te, r0, r1) in &chunks {
                let b = &barrier;
                let entries_c = entries_ref;
                let texs_c = texs_ref;
                let total_c = total;
                handles.push(scope.spawn(move || {
                    if te > ts {
                        // SAFETY: prep_addr points to self.prep of length total; chunks own disjoint ranges and the barrier precedes reads.
                        let prep_chunk = unsafe {
                            std::slice::from_raw_parts_mut(prep_addr as *mut PTri, total_c)
                        };
                        let (_, prep_chunk) = prep_chunk.split_at_mut(ts);
                        let prep_chunk = &mut prep_chunk[..te - ts];
                        // SAFETY: uv_addr points to self.uvpool of length total; chunks own disjoint ranges and the barrier precedes reads.
                        let uv_full = unsafe {
                            std::slice::from_raw_parts_mut(uv_addr as *mut [f32; 6], total_c)
                        };
                        let (_, uv_chunk) = uv_full.split_at_mut(ts);
                        let uv_chunk = &mut uv_chunk[..te - ts];
                        prepare_range(entries_c, ts, prep_chunk, uv_chunk, ppp);
                    }
                    b.wait();
                    if r1 > r0 {
                        let byte_start = r0 * w * 3;
                        let byte_len = (r1 - r0) * w * 3;
                        // SAFETY: rgb_addr points to self.rgb of w*h*3 bytes; rows partition the buffer within bounds.
                        let fb = unsafe {
                            std::slice::from_raw_parts_mut(
                                (rgb_addr as *mut u8).add(byte_start),
                                byte_len,
                            )
                        };
                        // SAFETY: prep is fully prepared behind the barrier and only read here for total entries.
                        let all_prep: &[PTri] = unsafe {
                            std::slice::from_raw_parts(prep_addr as *const PTri, total_c)
                        };
                        // SAFETY: uvpool is fully prepared behind the barrier and only read here for total entries.
                        let all_uv: &[[f32; 6]] = unsafe {
                            std::slice::from_raw_parts(uv_addr as *const [f32; 6], total_c)
                        };
                        raster_band(fb, w, r0 as i32, r1 as i32, all_prep, all_uv, texs_c, bg)
                    } else {
                        (0, 0)
                    }
                }));
            }
            let mut sum = (0u64, 0u64);
            for handle in handles {
                if let Ok(v) = handle.join() {
                    sum.0 += v.0;
                    sum.1 += v.1;
                }
            }
            sum
        });
        self.stat_px = px;
        self.stat_text_px = text_px;
        self.stat_tris = total as u64;
    }
}

#[derive(Clone, Copy)]
enum Background {
    Fill,
    Keep,
}

struct Entry<'a> {
    indices: &'a [u32],
    verts: &'a [Vertex],
    clip: [i32; 4],
    tex: u16,
    tri_start: usize,
    tri_count: usize,
}

#[derive(Clone, Copy)]
struct V {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl V {
    #[inline]
    fn new(v: &Vertex, ppp: f32) -> Self {
        let [r, g, b, a] = v.color.to_array();
        Self {
            x: v.pos.x * ppp,
            y: v.pos.y * ppp,
            u: v.uv.x,
            v: v.uv.y,
            r,
            g,
            b,
            a,
        }
    }
}

#[inline]
fn cross(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

#[inline]
fn top_left(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    (dy == 0.0 && dx > 0.0) || dy < 0.0
}

fn prepare_range(
    entries: &[Entry<'_>],
    global_start: usize,
    prep_chunk: &mut [PTri],
    uv_chunk: &mut [[f32; 6]],
    ppp: f32,
) {
    let global_end = global_start + prep_chunk.len();
    for entry in entries {
        let e0 = entry.tri_start;
        let e1 = e0 + entry.tri_count;
        let lo = e0.max(global_start);
        let hi = e1.min(global_end);
        if lo >= hi {
            continue;
        }
        for g in lo..hi {
            let lt = g - e0;
            let i0 = entry.indices[lt * 3] as usize;
            let i1 = entry.indices[lt * 3 + 1] as usize;
            let i2 = entry.indices[lt * 3 + 2] as usize;
            let (pt, uv) = prepare_triangle(
                &entry.verts[i0],
                &entry.verts[i1],
                &entry.verts[i2],
                entry.clip,
                entry.tex,
                g as u32,
                ppp,
            );
            let pos = g - global_start;
            if (pt.flags & F_VALID) != 0 && (pt.flags & F_WHITE) == 0 {
                uv_chunk[pos] = uv;
            }
            prep_chunk[pos] = pt;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_triangle(
    a: &Vertex,
    b: &Vertex,
    c: &Vertex,
    clip: [i32; 4],
    tex: u16,
    global_idx: u32,
    ppp: f32,
) -> (PTri, [f32; 6]) {
    let mut out = PTri {
        tex,
        ..PTri::default()
    };
    let uvs = [a.uv.x, a.uv.y, b.uv.x, b.uv.y, c.uv.x, c.uv.y];
    let white_uv = a.uv == Pos2::ZERO && b.uv == Pos2::ZERO && c.uv == Pos2::ZERO;
    let va = V::new(a, ppp);
    let mut vb = V::new(b, ppp);
    let mut vc = V::new(c, ppp);
    let mut area = cross(va.x, va.y, vb.x, vb.y, vc.x, vc.y);
    if area == 0.0 {
        return (out, uvs);
    }
    if area < 0.0 {
        std::mem::swap(&mut vb, &mut vc);
        area = -area;
    }
    let min_x = va.x.min(vb.x).min(vc.x).floor() as i32;
    let max_x = va.x.max(vb.x).max(vc.x).ceil() as i32;
    let min_y = va.y.min(vb.y).min(vc.y).floor() as i32;
    let max_y = va.y.max(vb.y).max(vc.y).ceil() as i32;
    let x0 = min_x.max(clip[0]);
    let x1 = max_x.min(clip[2]);
    let y0 = min_y.max(clip[1]);
    let y1 = max_y.min(clip[3]);
    if x0 >= x1 || y0 >= y1 {
        return (out, uvs);
    }

    let e0_a = -(vc.y - vb.y);
    let e0_b = vc.x - vb.x;
    let e0_c = (vc.y - vb.y) * vb.x - (vc.x - vb.x) * vb.y;
    let e1_a = -(va.y - vc.y);
    let e1_b = va.x - vc.x;
    let e1_c = (va.y - vc.y) * vc.x - (va.x - vc.x) * vc.y;
    let e2_a = -(vb.y - va.y);
    let e2_b = vb.x - va.x;
    let e2_c = (vb.y - va.y) * va.x - (vb.x - va.x) * va.y;

    let sx = x0 as f32 + 0.5;
    let sy = y0 as f32 + 0.5;
    out.x0 = x0 as i16;
    out.y0 = y0 as i16;
    out.x1 = x1 as i16;
    out.y1 = y1 as i16;
    out.e0 = e0_a * sx + e0_b * sy + e0_c;
    out.e1 = e1_a * sx + e1_b * sy + e1_c;
    out.e2 = e2_a * sx + e2_b * sy + e2_c;
    out.d0a = e0_a;
    out.d1a = e1_a;
    out.d2a = e2_a;
    out.d0b = e0_b;
    out.d1b = e1_b;
    out.d2b = e2_b;
    out.inv_area = 1.0 / area;
    let mut flags = F_VALID;
    if top_left(vb.x, vb.y, vc.x, vc.y) {
        flags |= F_TL0;
    }
    if top_left(vc.x, vc.y, va.x, va.y) {
        flags |= F_TL1;
    }
    if top_left(va.x, va.y, vb.x, vb.y) {
        flags |= F_TL2;
    }
    if white_uv {
        flags |= F_WHITE;
    }
    let uniform = va.r == vb.r
        && va.g == vb.g
        && va.b == vb.b
        && va.a == vb.a
        && vb.r == vc.r
        && vb.g == vc.g
        && vb.b == vc.b
        && vb.a == vc.a;
    if uniform {
        flags |= F_UNIFORM;
    }
    out.flags = flags;
    out.c = [
        va.r, va.g, va.b, va.a, vb.r, vb.g, vb.b, vb.a, vc.r, vc.g, vc.b, vc.a,
    ];
    if !white_uv {
        out.uv = global_idx + 1;
        let mut ordered = [0.0f32; 6];
        ordered[0] = va.u;
        ordered[1] = va.v;
        ordered[2] = vb.u;
        ordered[3] = vb.v;
        ordered[4] = vc.u;
        ordered[5] = vc.v;
        return (out, ordered);
    }
    (out, uvs)
}

#[inline]
fn blend_pixel(fb: &mut [u8], i: usize, sr: u32, sg: u32, sb: u32, sa: u32) {
    if sa >= 255 {
        fb[i] = sr as u8;
        fb[i + 1] = sg as u8;
        fb[i + 2] = sb as u8;
    } else if sa > 0 {
        let inv = 255 - sa;
        fb[i] = ((sr * 255 + fb[i] as u32 * inv + 127) / 255) as u8;
        fb[i + 1] = ((sg * 255 + fb[i + 1] as u32 * inv + 127) / 255) as u8;
        fb[i + 2] = ((sb * 255 + fb[i + 2] as u32 * inv + 127) / 255) as u8;
    }
}

#[allow(clippy::too_many_arguments)]
fn raster_band(
    fb_band: &mut [u8],
    w: usize,
    band_y0: i32,
    band_y1: i32,
    tris: &[PTri],
    uvpool: &[[f32; 6]],
    texs: &[&Texture],
    bg_rgb: [u8; 3],
) -> (u64, u64) {
    let mut px_total = 0u64;
    let mut text_total = 0u64;
    let zero_uv = [0.0f32; 6];
    for pt in tris {
        let flags = pt.flags;
        if flags & F_VALID == 0 {
            continue;
        }
        let ty0 = pt.y0 as i32;
        let ty1 = pt.y1 as i32;
        if ty1 <= band_y0 || ty0 >= band_y1 {
            continue;
        }
        let white_uv = flags & F_WHITE != 0;
        let uniform = flags & F_UNIFORM != 0;
        let tlx0 = pt.x0 as i32;
        let tlx1 = pt.x1 as i32;
        let cov_y0 = ty0.max(band_y0);
        let cov_y1 = ty1.min(band_y1);
        let tex = if white_uv {
            None
        } else {
            Some(texs[pt.tex as usize])
        };
        let uv = if white_uv {
            &zero_uv
        } else if (pt.uv as usize) > 0 && (pt.uv as usize) <= uvpool.len() {
            &uvpool[(pt.uv - 1) as usize]
        } else {
            &zero_uv
        };
        let c = &pt.c;
        let ar = c[0] as f32;
        let ag = c[1] as f32;
        let ab = c[2] as f32;
        let aa = c[3] as f32;
        let br = c[4] as f32;
        let bg_ = c[5] as f32;
        let bb = c[6] as f32;
        let ba = c[7] as f32;
        let cr = c[8] as f32;
        let cg = c[9] as f32;
        let cb = c[10] as f32;
        let ca = c[11] as f32;
        let ur = c[0] as u32;
        let ug = c[1] as u32;
        let ub = c[2] as u32;
        let ua = c[3] as u32;
        let d0a = pt.d0a;
        let d1a = pt.d1a;
        let d2a = pt.d2a;
        let d0b = pt.d0b;
        let d1b = pt.d1b;
        let d2b = pt.d2b;
        let inv_area = pt.inv_area;
        let dy = (cov_y0 - ty0) as f32;
        let mut row_e0 = pt.e0 + d0b * dy;
        let mut row_e1 = pt.e1 + d1b * dy;
        let mut row_e2 = pt.e2 + d2b * dy;
        let tl0 = flags & F_TL0 != 0;
        let tl1 = flags & F_TL1 != 0;
        let tl2 = flags & F_TL2 != 0;
        let (tw, th, twf, thf, tex_px) = match tex {
            Some(t) => {
                let tw = t.w as i32;
                let th = t.h as i32;
                if tw == 0 || th == 0 {
                    continue;
                }
                (tw, th, tw as f32, th as f32, t.px.as_slice())
            }
            None => (0, 0, 0.0, 0.0, &[][..]),
        };
        for y in cov_y0..cov_y1 {
            let mut e0 = row_e0;
            let mut e1 = row_e1;
            let mut e2 = row_e2;
            let row_off = (y - band_y0) as usize * w * 3;
            for x in tlx0..tlx1 {
                let in0 = e0 > 0.0 || (e0 == 0.0 && tl0);
                let in1 = e1 > 0.0 || (e1 == 0.0 && tl1);
                let in2 = e2 > 0.0 || (e2 == 0.0 && tl2);
                if in0 && in1 && in2 {
                    px_total += 1;
                    let w0 = e0 * inv_area;
                    let w1 = e1 * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    let i = row_off + x as usize * 3;
                    if white_uv {
                        if uniform {
                            if ua >= 255 {
                                fb_band[i] = ur as u8;
                                fb_band[i + 1] = ug as u8;
                                fb_band[i + 2] = ub as u8;
                            } else {
                                blend_pixel(fb_band, i, ur, ug, ub, ua);
                            }
                        } else {
                            let vr = w0 * ar + w1 * br + w2 * cr;
                            let vg = w0 * ag + w1 * bg_ + w2 * cg;
                            let vb = w0 * ab + w1 * bb + w2 * cb;
                            let va = w0 * aa + w1 * ba + w2 * ca;
                            blend_pixel(
                                fb_band,
                                i,
                                vr.round() as u32,
                                vg.round() as u32,
                                vb.round() as u32,
                                va.round() as u32,
                            );
                        }
                    } else {
                        text_total += 1;
                        let u = w0 * uv[0] + w1 * uv[2] + w2 * uv[4];
                        let v = w0 * uv[1] + w1 * uv[3] + w2 * uv[5];
                        let tx = (u * twf - 0.5).clamp(0.0, (tw - 1) as f32);
                        let ty = (v * thf - 0.5).clamp(0.0, (th - 1) as f32);
                        let ix = tx as i32;
                        let iy = ty as i32;
                        let fx = tx - ix as f32;
                        let fy = ty - iy as f32;
                        let ix1 = (ix + 1).min(tw - 1);
                        let iy1 = (iy + 1).min(th - 1);
                        let p00 = ((iy * tw + ix) * 4) as usize;
                        let p10 = ((iy * tw + ix1) * 4) as usize;
                        let p01 = ((iy1 * tw + ix) * 4) as usize;
                        let p11 = ((iy1 * tw + ix1) * 4) as usize;
                        let w00 = (1.0 - fx) * (1.0 - fy);
                        let w10 = fx * (1.0 - fy);
                        let w01 = (1.0 - fx) * fy;
                        let w11 = fx * fy;
                        let cov = tex_px[p00] as f32 * w00
                            + tex_px[p10] as f32 * w10
                            + tex_px[p01] as f32 * w01
                            + tex_px[p11] as f32 * w11;
                        let cov = (cov + 0.5) as u32;
                        if cov > 0 {
                            if uniform {
                                let sr = (ur * cov + 127) / 255;
                                let sg = (ug * cov + 127) / 255;
                                let sb = (ub * cov + 127) / 255;
                                let sa = (ua * cov + 127) / 255;
                                blend_pixel(fb_band, i, sr, sg, sb, sa);
                            } else {
                                let vr = w0 * ar + w1 * br + w2 * cr;
                                let vg = w0 * ag + w1 * bg_ + w2 * cg;
                                let vb = w0 * ab + w1 * bb + w2 * cb;
                                let va = w0 * aa + w1 * ba + w2 * ca;
                                let sr = (vr * cov as f32 / 255.0) as u32;
                                let sg = (vg * cov as f32 / 255.0) as u32;
                                let sb = (vb * cov as f32 / 255.0) as u32;
                                let sa = (va * cov as f32 / 255.0) as u32;
                                blend_pixel(fb_band, i, sr, sg, sb, sa);
                            }
                        }
                    }
                }
                e0 += d0a;
                e1 += d1a;
                e2 += d2a;
            }
            row_e0 += d0b;
            row_e1 += d1b;
            row_e2 += d2b;
        }
    }
    let _ = bg_rgb;
    (px_total, text_total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Color32, FontId, Stroke, Vec2};

    const W: usize = 96;
    const H: usize = 64;
    const BG: [u8; 3] = [10, 14, 12];

    fn draw_frame(ui: &mut egui::Ui, frame: usize) {
        let painter = ui.painter();
        let w = W as f32;
        let h = H as f32;
        painter.rect_filled(
            eframe::egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)),
            0.0,
            Color32::from_rgb(BG[0], BG[1], BG[2]),
        );
        let (ox, oy, zoom) = match frame {
            0 => (0.0, 0.0, 1.0),
            1 => (-5.0, -2.0, 1.35),
            2 => (-12.0, 1.0, 1.35),
            _ => (-12.0, 1.0, 1.35),
        };
        let trunk = Color32::from_rgb(220, 225, 215);
        let leaf = Color32::from_rgb(150, 175, 160);
        painter.rect_filled(
            eframe::egui::Rect::from_center_size(
                Pos2::new(44.0 + ox, 38.0 + oy),
                Vec2::new(7.0 * zoom, 28.0 * zoom),
            ),
            0.0,
            trunk,
        );
        for (dx, dy, r, tone) in [
            (-18.0f32, -18.0f32, 11.0f32, 170u8),
            (0.0, -24.0, 13.0, 190),
            (18.0, -18.0, 11.0, 160),
            (-8.0, -8.0, 8.0, 140),
        ] {
            painter.circle_filled(
                Pos2::new(44.0 + ox + dx * zoom, 30.0 + oy + dy * zoom),
                r * zoom,
                Color32::from_rgb(tone, tone + 12, tone),
            );
        }
        painter.line_segment(
            [Pos2::new(10.0 + ox, 52.0 + oy), Pos2::new(44.0, 30.0 + oy)],
            Stroke::new(1.4, leaf),
        );
        painter.text(
            Pos2::new(4.0 + ox, 4.0 + oy),
            eframe::egui::Align2::LEFT_TOP,
            "feature/01",
            FontId::monospace(8.0),
            Color32::from_rgb(235, 235, 225),
        );
        if frame == 3 {
            painter.circle_filled(Pos2::new(34.0, 18.0), 4.5, Color32::from_rgb(255, 190, 120));
            painter.line_segment(
                [Pos2::new(34.0, 18.0), Pos2::new(45.0, 12.0)],
                Stroke::new(1.0, Color32::from_rgb(255, 210, 150)),
            );
        }
        if frame >= 4 {
            let mini =
                eframe::egui::Rect::from_min_size(Pos2::new(72.0, 5.0), Vec2::new(19.0, 15.0));
            painter.rect_filled(mini, 2.0, Color32::from_rgb(22, 28, 24));
            painter.rect_filled(
                eframe::egui::Rect::from_min_size(Pos2::new(77.0, 9.0), Vec2::new(9.0, 7.0)),
                0.0,
                Color32::from_rgb(170, 175, 165),
            );
            painter.line_segment(
                [Pos2::new(72.0, 5.0), Pos2::new(91.0, 5.0)],
                Stroke::new(1.0, Color32::from_rgb(255, 190, 120)),
            );
        }
    }

    #[test]
    fn incremental_render_matches_clean_buffer_for_zoom_pan_hover_minimap() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let mut raster = Rasterizer::new(BG);
        raster.resize(W, H);
        for frame in 0..5 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(W as f32, H as f32),
                )),
                time: Some(frame as f64 / 60.0),
                focused: true,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| draw_frame(ui, frame));
            raster.apply_textures(&output.textures_delta);
            output.textures_delta.clear();
            let primitives = ctx.tessellate(output.shapes, 1.0);
            raster.render(&primitives, 1.0);

            let mut clean = Rasterizer::new(BG);
            clean.resize(W, H);
            for (id, tex) in &raster.textures {
                clean.textures.insert(
                    *id,
                    Texture {
                        w: tex.w,
                        h: tex.h,
                        px: tex.px.clone(),
                    },
                );
            }
            clean.render(&primitives, 1.0);
            assert_eq!(
                raster.rgb, clean.rgb,
                "incremental raster differs from clean buffer at frame {frame}"
            );
            assert!(raster.rgb.as_chunks::<3>().0.iter().any(|p| p != &BG));
        }
    }

    #[test]
    fn later_background_coloured_rect_covers_earlier_shapes() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(W as f32, H as f32),
            )),
            time: Some(0.0),
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            painter.rect_filled(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(W as f32, H as f32)),
                0.0,
                Color32::from_rgb(220, 220, 220),
            );
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(20.0, 16.0), Vec2::new(30.0, 20.0)),
                0.0,
                Color32::from_rgb(BG[0], BG[1], BG[2]),
            );
        });
        let mut raster = Rasterizer::new(BG);
        raster.resize(W, H);
        raster.apply_textures(&output.textures_delta);
        output.textures_delta.clear();
        let primitives = ctx.tessellate(output.shapes, 1.0);
        raster.render(&primitives, 1.0);
        for y in 18..34 {
            for x in 22..48 {
                let i = (y * W + x) * 3;
                assert_eq!(
                    &raster.rgb[i..i + 3],
                    &BG,
                    "background-coloured panel must cover earlier content at ({x},{y})"
                );
            }
        }
        let i = (4 * W + 4) * 3;
        assert_eq!(&raster.rgb[i..i + 3], &[220, 220, 220]);
    }

    #[test]
    fn dirty_rects_cover_scattered_changes_and_skip_clean_frames() {
        let mut raster = Rasterizer::new([0, 0, 0]);
        raster.resize(96, 64);
        raster.has_prev = true;
        raster.prev.fill(0);
        raster.rgb.fill(0);
        let mut changed = Vec::new();
        for (ox, oy) in [(9usize, 11usize), (80, 50)] {
            for y in oy..oy + 2 {
                for x in ox..ox + 2 {
                    let i = (y * 96 + x) * 3;
                    raster.rgb[i..i + 3].copy_from_slice(&[220, 40, 20]);
                    changed.push((x, y));
                }
            }
        }
        let rects = raster.dirty_rects(16).expect("changes detected");
        assert!(rects.len() >= 2, "islands should stay separate: {rects:?}");
        for (x, y) in changed {
            assert!(
                rects
                    .iter()
                    .any(|&(x0, y0, x1, y1)| x >= x0 && x < x1 && y >= y0 && y < y1),
                "changed pixel ({x},{y}) uncovered by {rects:?}"
            );
        }
        raster.mark_clean();
        assert!(raster.dirty_rects(16).is_none());
    }

    #[test]
    fn static_base_in_place_overlay_matches_clean_render() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let base_raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(W as f32, H as f32),
            )),
            time: Some(0.0),
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(base_raw.clone(), |ui| draw_frame(ui, 0));
        let mut raster = Rasterizer::new(BG);
        raster.resize(W, H);
        raster.apply_textures(&output.textures_delta);
        output.textures_delta.clear();
        let base_primitives = ctx.tessellate(output.shapes, 1.0);
        raster.render(&base_primitives, 1.0);
        let base = raster.rgb.clone();

        let overlay = |ui: &mut egui::Ui, frame: usize| {
            ui.painter().circle_filled(
                Pos2::new(14.0 + frame as f32 * 19.0, 12.0 + (frame % 3) as f32 * 11.0),
                5.0,
                Color32::from_rgb(200, 80, 40),
            );
        };
        let mut dirty = Vec::new();
        for frame in 0..4 {
            raster.restore_rects(&base, &dirty);
            let mut raw = base_raw.clone();
            raw.time = Some((frame + 1) as f64 / 12.0);
            let mut output = ctx.run_ui(raw, |ui| overlay(ui, frame));
            output.textures_delta.clear();
            let primitives = ctx.tessellate(output.shapes, 1.0);
            raster.render_in_place(&primitives, 1.0);
            dirty = raster.dirty_rects(16).expect("overlay changed pixels");

            let mut clean = Rasterizer::new(BG);
            clean.resize(W, H);
            for (id, tex) in &raster.textures {
                clean.textures.insert(
                    *id,
                    Texture {
                        w: tex.w,
                        h: tex.h,
                        px: tex.px.clone(),
                    },
                );
            }
            clean.render(&base_primitives, 1.0);
            clean.render_in_place(&primitives, 1.0);
            assert_eq!(raster.rgb, clean.rgb, "overlay differs at frame {frame}");
        }
    }
}

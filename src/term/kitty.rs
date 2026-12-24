// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_chunk(src: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i + 3 <= src.len() {
        let n = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8) | src[i + 2] as u32;
        out.push(B64[(n >> 18) as usize & 63]);
        out.push(B64[(n >> 12) as usize & 63]);
        out.push(B64[(n >> 6) as usize & 63]);
        out.push(B64[n as usize & 63]);
        i += 3;
    }
    let rem = src.len() - i;
    if rem == 1 {
        let n = (src[i] as u32) << 16;
        out.push(B64[(n >> 18) as usize & 63]);
        out.push(B64[(n >> 12) as usize & 63]);
        out.push(b'=');
        out.push(b'=');
    } else if rem == 2 {
        let n = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8);
        out.push(B64[(n >> 18) as usize & 63]);
        out.push(B64[(n >> 12) as usize & 63]);
        out.push(B64[(n >> 6) as usize & 63]);
        out.push(b'=');
    }
}

pub fn delete_image(out: &mut Vec<u8>, id: u32) {
    out.extend_from_slice(b"\x1b_Ga=d,d=I,q=2,i=");
    write_u32(out, id);
    out.extend_from_slice(b"\x1b\\");
}

fn write_compressed_chunks(
    out: &mut Vec<u8>,
    header: &[u8],
    continuation: &[u8],
    compressed: &[u8],
) {
    const RAW_PER_CHUNK: usize = 3072;
    let chunks: Vec<&[u8]> = compressed.chunks(RAW_PER_CHUNK).collect();
    let count = chunks.len().max(1);
    for (i, chunk) in chunks.iter().enumerate() {
        let more = if i + 1 < count { 1 } else { 0 };
        out.extend_from_slice(b"\x1b_G");
        if i == 0 {
            out.extend_from_slice(header);
        } else {
            out.extend_from_slice(continuation);
        }
        out.extend_from_slice(b"m=");
        out.push(b'0' + more as u8);
        out.push(b';');
        base64_chunk(chunk, out);
        out.extend_from_slice(b"\x1b\\");
    }
}

fn compress_rect(
    rgb: &[u8],
    stride: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
) -> std::io::Result<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(1));
    let row_bytes = w * 3;
    for row in y..y + h {
        let start = (row * stride + x) * 3;
        enc.write_all(&rgb[start..start + row_bytes])?;
    }
    enc.finish()
}

/// Transmits and displays an RGB frame at the current cursor cell using the
/// kitty graphics protocol (zlib-compressed, chunked base64). Cursor is not
/// moved after placement.
pub fn encode_frame(
    out: &mut Vec<u8>,
    rgb: &[u8],
    w: usize,
    h: usize,
    id: u32,
) -> std::io::Result<()> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::new(1));
    enc.write_all(rgb)?;
    let compressed = enc.finish()?;
    let mut header = Vec::new();
    header.extend_from_slice(b"a=T,f=24,o=z,q=2,C=1,i=");
    write_u32(&mut header, id);
    header.extend_from_slice(b",s=");
    write_u32(&mut header, w as u32);
    header.extend_from_slice(b",v=");
    write_u32(&mut header, h as u32);
    header.push(b',');
    write_compressed_chunks(out, &header, b"", &compressed);
    Ok(())
}

/// Updates a rectangle of the displayed root frame under the same image id.
#[allow(clippy::too_many_arguments)]
pub fn encode_rect(
    out: &mut Vec<u8>,
    rgb: &[u8],
    stride: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    id: u32,
) -> std::io::Result<()> {
    let compressed = compress_rect(rgb, stride, x, y, w, h)?;
    let mut header = Vec::new();
    header.extend_from_slice(b"a=f,i=");
    write_u32(&mut header, id);
    header.extend_from_slice(b",r=1,f=24,o=z,q=2,X=1,x=");
    write_u32(&mut header, x as u32);
    header.extend_from_slice(b",y=");
    write_u32(&mut header, y as u32);
    header.extend_from_slice(b",s=");
    write_u32(&mut header, w as u32);
    header.extend_from_slice(b",v=");
    write_u32(&mut header, h as u32);
    header.push(b',');
    let mut continuation = Vec::new();
    continuation.extend_from_slice(b"a=f,i=");
    write_u32(&mut continuation, id);
    continuation.extend_from_slice(b",r=1,q=2,");
    write_compressed_chunks(out, &header, &continuation, &compressed);
    Ok(())
}

fn write_u32(out: &mut Vec<u8>, mut v: u32) {
    let mut tmp = [0u8; 10];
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn b64_decode(text: &[u8]) -> Vec<u8> {
        let mut rev = [255u8; 256];
        for (i, &c) in B64.iter().enumerate() {
            rev[c as usize] = i as u8;
        }
        let mut out = Vec::new();
        let mut acc = 0u32;
        let mut bits = 0u32;
        for &c in text {
            if c == b'=' {
                break;
            }
            let v = rev[c as usize] as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        out
    }

    #[test]
    fn frame_roundtrip() {
        let (w, h) = (80usize, 60usize);
        let mut seed = 123456789u32;
        let rgb: Vec<u8> = (0..w * h * 3)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        let mut out = Vec::new();
        encode_frame(&mut out, &rgb, w, h, 7).unwrap();
        let mut payload = Vec::new();
        let mut chunks = 0usize;
        let mut rest: &[u8] = &out;
        while let Some(pos) = rest.windows(3).position(|x| x == b"\x1b_G") {
            let start = pos + 3;
            let end = rest[start..]
                .windows(2)
                .position(|x| x == b"\x1b\\")
                .expect("ST terminator")
                + start;
            let body = &rest[start..end];
            let semi = body
                .iter()
                .position(|&c| c == b';')
                .expect("control separator");
            let control = std::str::from_utf8(&body[..semi]).unwrap();
            if chunks == 0 {
                assert!(control.contains("a=T,f=24,o=z,q=2,C=1,i=7"));
                assert!(control.contains("s=80,v=60"));
                assert!(control.contains("m=1"));
            } else {
                assert!(control.starts_with("m="));
            }
            payload.extend_from_slice(&body[semi + 1..]);
            chunks += 1;
            rest = &rest[end + 2..];
        }
        assert!(chunks >= 2);
        let compressed = b64_decode(&payload);
        let mut decoder = flate2::read::ZlibDecoder::new(&compressed[..]);
        let mut decoded = Vec::new();
        decoder.read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, rgb);

        let mut del = Vec::new();
        delete_image(&mut del, 7);
        assert_eq!(del, b"\x1b_Ga=d,d=I,q=2,i=7\x1b\\");
    }

    fn decode_stream(out: &[u8]) -> (Vec<String>, Vec<u8>) {
        let mut controls = Vec::new();
        let mut payload = Vec::new();
        let mut rest = out;
        while let Some(pos) = rest.windows(3).position(|x| x == b"\x1b_G") {
            let start = pos + 3;
            let end = rest[start..]
                .windows(2)
                .position(|x| x == b"\x1b\\")
                .expect("ST terminator")
                + start;
            let body = &rest[start..end];
            let semi = body
                .iter()
                .position(|&c| c == b';')
                .expect("control separator");
            controls.push(std::str::from_utf8(&body[..semi]).unwrap().to_owned());
            payload.extend_from_slice(&body[semi + 1..]);
            rest = &rest[end + 2..];
        }
        (controls, b64_decode(&payload))
    }

    #[test]
    fn rect_update_edits_root_frame_and_composes_pixel_exact() {
        let (w, h) = (60usize, 40usize);
        let mut seed = 987654321u32;
        let mut rgb: Vec<u8> = (0..w * h * 3)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        let mut full = Vec::new();
        encode_frame(&mut full, &rgb, w, h, 9).unwrap();
        let (_, compressed) = decode_stream(&full);
        let mut decoder = flate2::read::ZlibDecoder::new(&compressed[..]);
        let mut screen = Vec::new();
        decoder.read_to_end(&mut screen).unwrap();
        assert_eq!(screen, rgb);

        let (x, y, rw, rh) = (7usize, 4usize, 45usize, 28usize);
        for row in y..y + rh {
            for col in x..x + rw {
                let i = (row * w + col) * 3;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                rgb[i] = (seed >> 24) as u8;
                rgb[i + 1] = (seed >> 16) as u8;
                rgb[i + 2] = (seed >> 8) as u8;
            }
        }
        let mut update = Vec::new();
        encode_rect(&mut update, &rgb, w, x, y, rw, rh, 9).unwrap();
        let (controls, compressed) = decode_stream(&update);
        assert!(controls[0].starts_with("a=f,i=9,r=1,f=24,o=z,q=2,X=1,x=7,y=4,s=45,v=28,m="));
        assert!(controls.len() > 1);
        assert!(
            controls[1..]
                .iter()
                .all(|c| c.starts_with("a=f,i=9,r=1,q=2,m="))
        );
        let mut decoder = flate2::read::ZlibDecoder::new(&compressed[..]);
        let mut rect = Vec::new();
        decoder.read_to_end(&mut rect).unwrap();
        assert_eq!(rect.len(), rw * rh * 3);
        for row in 0..rh {
            let dst = ((y + row) * w + x) * 3;
            screen[dst..dst + rw * 3].copy_from_slice(&rect[row * rw * 3..(row + 1) * rw * 3]);
        }
        assert_eq!(screen, rgb);
    }
}

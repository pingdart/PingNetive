//! Embedded official PingNative default logo (`docs/icon.png`) plus a lightweight,
//! zero-dependency PNG decoder and box/bilinear RGBA resizer shared across native hosts and CLI packaging.

/// Raw bytes of the canonical PingNative default logo (`docs/icon.png`).
pub const DEFAULT_ICON_PNG: &[u8] = include_bytes!("assets/default-icon.png");

/// Decodes the embedded default PingNative icon PNG into `(width, height, rgba)`.
pub fn decode_default_icon_rgba() -> Option<(u32, u32, Vec<u8>)> {
    decode_png_rgba(DEFAULT_ICON_PNG)
}

/// Decodes `DEFAULT_ICON_PNG` and resizes it cleanly to `(dst_w, dst_h)` RGBA bytes.
pub fn default_icon_rgba_resized(dst_w: u32, dst_h: u32) -> Option<Vec<u8>> {
    let (sw, sh, rgba) = decode_default_icon_rgba()?;
    if sw == dst_w && sh == dst_h {
        Some(rgba)
    } else {
        Some(resize_rgba(&rgba, sw, sh, dst_w, dst_h))
    }
}

/// Returns pixel `(0, 0)` of `DEFAULT_ICON_PNG` as `#RRGGBB` uppercase hex (for adaptive backgrounds).
pub fn default_icon_corner_hex() -> String {
    if let Some((_, _, rgba)) = decode_default_icon_rgba() {
        if rgba.len() >= 4 && rgba[3] > 0 {
            return format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2]);
        }
    }
    "#020624".to_string()
}

/// Decodes an 8-bit non-interlaced PNG image (`color_type` 0, 2, 3, 4, or 6) into `(width, height, rgba)`.
pub fn decode_png_rgba(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 33 || data[..8] != SIG {
        return None;
    }

    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut seen_ihdr = false;
    let mut plte: Vec<u8> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        let crc_end = payload_end.checked_add(4)?;
        if crc_end > data.len() {
            return None;
        }
        let payload = &data[payload_start..payload_end];
        pos = crc_end;

        match kind {
            b"IHDR" => {
                if payload.len() != 13 {
                    return None;
                }
                width = u32::from_be_bytes(payload[0..4].try_into().ok()?);
                height = u32::from_be_bytes(payload[4..8].try_into().ok()?);
                let bit_depth = payload[8];
                color_type = payload[9];
                let compression = payload[10];
                let filter = payload[11];
                let interlace = payload[12];
                if width == 0
                    || height == 0
                    || bit_depth != 8
                    || compression != 0
                    || filter != 0
                    || interlace != 0
                {
                    return None;
                }
                seen_ihdr = true;
            }
            b"PLTE" => plte.extend_from_slice(payload),
            b"tRNS" => trns.extend_from_slice(payload),
            b"IDAT" => idat.extend_from_slice(payload),
            b"IEND" => break,
            _ => {}
        }
    }

    if !seen_ihdr || idat.is_empty() {
        return None;
    }
    let bpp = match color_type {
        0 => 1usize, // Gray
        2 => 3usize, // RGB
        3 => 1usize, // Indexed
        4 => 2usize, // Gray + Alpha
        6 => 4usize, // RGBA
        _ => return None,
    };

    let raw = zlib_decompress(&idat)?;
    let w = width as usize;
    let h = height as usize;
    let stride = w.checked_mul(bpp)?;
    let expected = h.checked_mul(stride.checked_add(1)?)?;
    if raw.len() < expected {
        return None;
    }

    let mut unfiltered = vec![0u8; h * stride];
    for y in 0..h {
        let row_start = y * (stride + 1);
        let filter = raw[row_start];
        let src_row = &raw[row_start + 1..row_start + 1 + stride];
        let dst_off = y * stride;
        let prev_off = y.saturating_sub(1) * stride;
        for i in 0..stride {
            let x = src_row[i];
            let a = if i >= bpp {
                unfiltered[dst_off + i - bpp]
            } else {
                0
            };
            let b = if y > 0 { unfiltered[prev_off + i] } else { 0 };
            let c = if y > 0 && i >= bpp {
                unfiltered[prev_off + i - bpp]
            } else {
                0
            };
            let val = match filter {
                0 => x,
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => x.wrapping_add(paeth_predictor(a, b, c)),
                _ => return None,
            };
            unfiltered[dst_off + i] = val;
        }
    }

    let mut rgba = vec![0u8; w * h * 4];
    match color_type {
        6 => rgba.copy_from_slice(&unfiltered),
        2 => {
            for idx in 0..(w * h) {
                let s = idx * 3;
                let d = idx * 4;
                rgba[d] = unfiltered[s];
                rgba[d + 1] = unfiltered[s + 1];
                rgba[d + 2] = unfiltered[s + 2];
                rgba[d + 3] = 255;
            }
        }
        0 => {
            for (idx, &g) in unfiltered.iter().enumerate().take(w * h) {
                let d = idx * 4;
                rgba[d] = g;
                rgba[d + 1] = g;
                rgba[d + 2] = g;
                rgba[d + 3] = 255;
            }
        }
        4 => {
            for idx in 0..(w * h) {
                let g = unfiltered[idx * 2];
                let a = unfiltered[idx * 2 + 1];
                let d = idx * 4;
                rgba[d] = g;
                rgba[d + 1] = g;
                rgba[d + 2] = g;
                rgba[d + 3] = a;
            }
        }
        3 => {
            let palette_len = plte.len() / 3;
            for (idx, &pal_idx) in unfiltered.iter().enumerate().take(w * h) {
                let pi = pal_idx as usize;
                if pi >= palette_len {
                    return None;
                }
                let d = idx * 4;
                rgba[d] = plte[pi * 3];
                rgba[d + 1] = plte[pi * 3 + 1];
                rgba[d + 2] = plte[pi * 3 + 2];
                rgba[d + 3] = trns.get(pi).copied().unwrap_or(255);
            }
        }
        _ => return None,
    }

    Some((width, height, rgba))
}

/// Resizes an RGBA pixel buffer cleanly using box area-averaging when downsampling and bilinear interpolation when upsampling.
pub fn resize_rgba(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src[..(sw as usize) * (sh as usize) * 4].to_vec();
    }

    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    let sw_f = sw as f64;
    let sh_f = sh as f64;
    let dw_f = dw as f64;
    let dh_f = dh as f64;

    if dw <= sw && dh <= sh {
        // Area-box filter over fractional source footprint for crisp, alias-free downscaling.
        let scale_x = sw_f / dw_f;
        let scale_y = sh_f / dh_f;
        for dy in 0..dh {
            let sy0 = (dy as f64) * scale_y;
            let sy1 = ((dy + 1) as f64) * scale_y;
            let iy0 = (sy0.floor() as u32).min(sh - 1);
            let iy1 = ((sy1.ceil() as u32).saturating_sub(1)).min(sh - 1);

            for dx in 0..dw {
                let sx0 = (dx as f64) * scale_x;
                let sx1 = ((dx + 1) as f64) * scale_x;
                let ix0 = (sx0.floor() as u32).min(sw - 1);
                let ix1 = ((sx1.ceil() as u32).saturating_sub(1)).min(sw - 1);

                let mut sum_r = 0.0f64;
                let mut sum_g = 0.0f64;
                let mut sum_b = 0.0f64;
                let mut sum_a = 0.0f64;
                let mut total_w = 0.0f64;

                for sy in iy0..=iy1 {
                    let wy = (sy1.min((sy + 1) as f64) - sy0.max(sy as f64)).max(0.0);
                    let row_off = (sy as usize) * (sw as usize);
                    for sx in ix0..=ix1 {
                        let wx = (sx1.min((sx + 1) as f64) - sx0.max(sx as f64)).max(0.0);
                        let weight = wx * wy;
                        let p = (row_off + (sx as usize)) * 4;
                        let a = f64::from(src[p + 3]) / 255.0;
                        sum_r += f64::from(src[p]) * a * weight;
                        sum_g += f64::from(src[p + 1]) * a * weight;
                        sum_b += f64::from(src[p + 2]) * a * weight;
                        sum_a += f64::from(src[p + 3]) * weight;
                        total_w += weight;
                    }
                }

                let dst_i = ((dy as usize) * (dw as usize) + (dx as usize)) * 4;
                if total_w > 0.0 && sum_a > 0.0 {
                    let out_a = (sum_a / total_w).clamp(0.0, 255.0);
                    let alpha_norm = sum_a / 255.0;
                    out[dst_i] = (sum_r / alpha_norm).round().clamp(0.0, 255.0) as u8;
                    out[dst_i + 1] = (sum_g / alpha_norm).round().clamp(0.0, 255.0) as u8;
                    out[dst_i + 2] = (sum_b / alpha_norm).round().clamp(0.0, 255.0) as u8;
                    out[dst_i + 3] = out_a.round() as u8;
                }
            }
        }
    } else {
        // Bilinear sampling for smooth upscaling (e.g., 949 -> 1024).
        for dy in 0..dh {
            let fy = ((dy as f64 + 0.5) * sh_f / dh_f - 0.5).clamp(0.0, sh_f - 1.0);
            let y0 = fy.floor() as u32;
            let y1 = (y0 + 1).min(sh - 1);
            let ty = fy - f64::from(y0);

            for dx in 0..dw {
                let fx = ((dx as f64 + 0.5) * sw_f / dw_f - 0.5).clamp(0.0, sw_f - 1.0);
                let x0 = fx.floor() as u32;
                let x1 = (x0 + 1).min(sw - 1);
                let tx = fx - f64::from(x0);

                let idx00 = ((y0 as usize) * (sw as usize) + (x0 as usize)) * 4;
                let idx10 = ((y0 as usize) * (sw as usize) + (x1 as usize)) * 4;
                let idx01 = ((y1 as usize) * (sw as usize) + (x0 as usize)) * 4;
                let idx11 = ((y1 as usize) * (sw as usize) + (x1 as usize)) * 4;

                let w00 = (1.0 - tx) * (1.0 - ty);
                let w10 = tx * (1.0 - ty);
                let w01 = (1.0 - tx) * ty;
                let w11 = tx * ty;

                let dst_i = ((dy as usize) * (dw as usize) + (dx as usize)) * 4;
                for c in 0..4 {
                    let v = f64::from(src[idx00 + c]) * w00
                        + f64::from(src[idx10 + c]) * w10
                        + f64::from(src[idx01 + c]) * w01
                        + f64::from(src[idx11 + c]) * w11;
                    out[dst_i + c] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    out
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let ai = i32::from(a);
    let bi = i32::from(b);
    let ci = i32::from(c);
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure(&mut self, n: u8) -> bool {
        while self.bit_cnt < n {
            if self.byte_pos >= self.data.len() {
                return false;
            }
            self.bit_buf |= u32::from(self.data[self.byte_pos]) << self.bit_cnt;
            self.byte_pos += 1;
            self.bit_cnt += 8;
        }
        true
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if !self.ensure(n) {
            return None;
        }
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Some(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_aligned(&mut self) -> Option<u16> {
        let mut bytes = [0u8; 2];
        for b in &mut bytes {
            *b = self.read_bits(8)? as u8;
        }
        Some(u16::from_le_bytes(bytes))
    }
}

struct HuffmanTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffmanTree {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len as usize >= counts.len() {
                return None;
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offsets[bits] = total;
            total = total.checked_add(counts[bits])?;
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let dst = &mut offsets[len as usize];
                symbols[*dst as usize] = sym as u16;
                *dst += 1;
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=15 {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

fn fixed_huffman_trees() -> Option<(HuffmanTree, HuffmanTree)> {
    let mut lit_lens = [0u8; 288];
    lit_lens[..144].fill(8);
    lit_lens[144..256].fill(9);
    lit_lens[256..280].fill(7);
    lit_lens[280..288].fill(8);
    let dist_lens = [5u8; 32];
    Some((
        HuffmanTree::from_lengths(&lit_lens)?,
        HuffmanTree::from_lengths(&dist_lens)?,
    ))
}

fn read_dynamic_trees(br: &mut BitReader<'_>) -> Option<(HuffmanTree, HuffmanTree)> {
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return None;
    }

    let mut cl_lens = [0u8; 19];
    for &idx in CL_ORDER.iter().take(hclen) {
        cl_lens[idx] = br.read_bits(3)? as u8;
    }
    let cl_tree = HuffmanTree::from_lengths(&cl_lens)?;

    let mut lengths = Vec::with_capacity(hlit + hdist);
    while lengths.len() < hlit + hdist {
        let sym = cl_tree.decode(br)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths.last()?;
                let rep = br.read_bits(2)? as usize + 3;
                lengths.resize(lengths.len() + rep, prev);
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lengths.resize(lengths.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lengths.resize(lengths.len() + rep, 0);
            }
            _ => return None,
        }
    }
    if lengths.len() != hlit + hdist {
        return None;
    }
    Some((
        HuffmanTree::from_lengths(&lengths[..hlit])?,
        HuffmanTree::from_lengths(&lengths[hlit..])?,
    ))
}

fn zlib_decompress(zlib: &[u8]) -> Option<Vec<u8>> {
    if zlib.len() < 6 {
        return None;
    }
    let cmf = zlib[0];
    let flg = zlib[1];
    if (cmf & 0x0F) != 8 || (((u16::from(cmf) << 8) | u16::from(flg)) % 31) != 0 {
        return None;
    }
    let mut start = 2usize;
    if (flg & 0x20) != 0 {
        start += 4;
    }
    if start >= zlib.len() {
        return None;
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let mut br = BitReader::new(&zlib[start..]);
    let mut out = Vec::with_capacity(zlib.len() * 3);

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()?;
                let nlen = br.read_u16_aligned()?;
                if len != !nlen {
                    return None;
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_huffman_trees()?
                } else {
                    read_dynamic_trees(&mut br)?
                };
                loop {
                    let sym = lit_tree.decode(&mut br)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let l_idx = (sym as usize).checked_sub(257)?;
                        if l_idx >= LEN_BASE.len() {
                            return None;
                        }
                        let length =
                            usize::from(LEN_BASE[l_idx]) + br.read_bits(LEN_EXTRA[l_idx])? as usize;
                        let d_sym = dist_tree.decode(&mut br)? as usize;
                        if d_sym >= DIST_BASE.len() {
                            return None;
                        }
                        let dist = usize::from(DIST_BASE[d_sym])
                            + br.read_bits(DIST_EXTRA[d_sym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return None;
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return None,
        }
        if bfinal == 1 {
            break;
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_resizes_embedded_default_icon_png() {
        let (w, h, rgba) = decode_default_icon_rgba().expect("decode docs/icon.png");
        assert!(w > 0 && h > 0);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
        assert_eq!(w, 949);
        assert_eq!(h, 949);

        let resized_48 = default_icon_rgba_resized(48, 48).expect("resize 48x48");
        assert_eq!(resized_48.len(), 48 * 48 * 4);
        let resized_1024 = default_icon_rgba_resized(1024, 1024).expect("resize 1024x1024");
        assert_eq!(resized_1024.len(), 1024 * 1024 * 4);
    }
}

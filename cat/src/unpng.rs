//! A small PNG decoder for the sprite strips: 8-bit RGBA, not interlaced (what the pack uses),
//! with its own inflate. Returns straight (not premultiplied) RGBA rows.

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    n: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0, bit: 0, n: 0 }
    }

    fn need(&mut self, k: u32) -> Result<(), String> {
        while self.n < k {
            let b = *self.data.get(self.pos).ok_or("PNG: Daten zu kurz")?;
            self.pos += 1;
            self.bit |= (b as u32) << self.n;
            self.n += 8;
        }
        Ok(())
    }

    fn get(&mut self, k: u32) -> Result<u32, String> {
        if k == 0 {
            return Ok(0);
        }
        self.need(k)?;
        let v = self.bit & ((1u32 << k) - 1);
        self.bit >>= k;
        self.n -= k;
        Ok(v)
    }

    fn align(&mut self) {
        self.bit = 0;
        self.n = 0;
    }
}

/// Canonical Huffman code: counts per length and the symbols in order.
struct Huff {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Huff {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Huff { counts, symbols }
    }

    fn decode(&self, b: &mut Bits) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("PNG: falscher Huffman-Code".into())
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Inflate a zlib stream.
pub fn inflate(zlib: &[u8]) -> Result<Vec<u8>, String> {
    if zlib.len() < 2 {
        return Err("PNG: kein zlib-Strom".into());
    }
    let mut b = Bits::new(&zlib[2..]);
    let mut out = Vec::new();
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                b.align();
                let p = b.pos;
                let len = u16::from_le_bytes([*b.data.get(p).ok_or("PNG")?, *b.data.get(p + 1).ok_or("PNG")?]) as usize;
                let data = b.data.get(p + 4..p + 4 + len).ok_or("PNG: Block zu kurz")?;
                out.extend_from_slice(data);
                b.pos = p + 4 + len;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    let mut l = [0u8; 288];
                    for (i, v) in l.iter_mut().enumerate() {
                        *v = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    (Huff::new(&l), Huff::new(&[5u8; 30]))
                } else {
                    let hlit = b.get(5)? as usize + 257;
                    let hdist = b.get(5)? as usize + 1;
                    let hclen = b.get(4)? as usize + 4;
                    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut cl = [0u8; 19];
                    for &o in ORDER.iter().take(hclen) {
                        cl[o] = b.get(3)? as u8;
                    }
                    let ch = Huff::new(&cl);
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let sym = ch.decode(&mut b)?;
                        match sym {
                            0..=15 => lens.push(sym as u8),
                            16 => {
                                let prev = *lens.last().ok_or("PNG: Wiederholung ohne Wert")?;
                                for _ in 0..3 + b.get(2)? {
                                    lens.push(prev);
                                }
                            }
                            17 => lens.extend(std::iter::repeat_n(0, 3 + b.get(3)? as usize)),
                            _ => lens.extend(std::iter::repeat_n(0, 11 + b.get(7)? as usize)),
                        }
                    }
                    (Huff::new(&lens[..hlit]), Huff::new(&lens[hlit..hlit + hdist]))
                };
                loop {
                    let sym = lit.decode(&mut b)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let i = (sym - 257) as usize;
                        if i >= 29 {
                            return Err("PNG: falsche Länge".into());
                        }
                        let len = LEN_BASE[i] as usize + b.get(LEN_EXTRA[i] as u32)? as usize;
                        let ds = dist.decode(&mut b)? as usize;
                        if ds >= 30 {
                            return Err("PNG: falscher Abstand".into());
                        }
                        let d = DIST_BASE[ds] as usize + b.get(DIST_EXTRA[ds] as u32)? as usize;
                        if d > out.len() {
                            return Err("PNG: Abstand zu weit".into());
                        }
                        let start = out.len() - d;
                        for k in 0..len {
                            out.push(out[start + k]);
                        }
                    }
                }
            }
            _ => return Err("PNG: unbekannter Blocktyp".into()),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

/// Decode an 8-bit RGBA PNG. Returns width, height and RGBA bytes.
pub fn decode(png: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    if png.len() < 8 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Kein PNG".into());
    }
    let (mut w, mut h) = (0usize, 0usize);
    let mut idat = Vec::new();
    let mut i = 8;
    while i + 8 <= png.len() {
        let len = u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as usize;
        let kind = &png[i + 4..i + 8];
        let data = png.get(i + 8..i + 8 + len).ok_or("PNG: Abschnitt zu kurz")?;
        match kind {
            b"IHDR" => {
                w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
                h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
                if data[8] != 8 || data[9] != 6 || data[12] != 0 {
                    return Err("PNG: nur 8-Bit-RGBA ohne Zeilensprung".into());
                }
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    let raw = inflate(&idat)?;
    let stride = w * 4;
    if raw.len() < h * (stride + 1) {
        return Err("PNG: zu wenig Bilddaten".into());
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= 4 { out[y * stride + x - 4] as i32 } else { 0 };
            let b = if y > 0 { out[(y - 1) * stride + x] as i32 } else { 0 };
            let c = if x >= 4 && y > 0 { out[(y - 1) * stride + x - 4] as i32 } else { 0 };
            let pred = match f {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return Err("PNG: unbekannter Filter".into()),
            };
            out[y * stride + x] = (src[x] as i32 + pred) as u8;
        }
    }
    Ok((w, h, out))
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip_with_the_encoder() {
        let (w, h) = (7, 5);
        let mut px = Vec::new();
        for i in 0..w * h {
            px.extend_from_slice(&[(i * 9) as u8, (i * 3) as u8, 200, if i % 3 == 0 { 0 } else { 255 }]);
        }
        let png = crate::png::encode_rgba(w, h, &px);
        let (dw, dh, dp) = super::decode(&png).unwrap();
        assert_eq!((dw, dh), (w, h));
        assert_eq!(dp, px);
    }

    #[test]
    fn decodes_the_pack() {
        let (w, h, px) = super::decode(include_bytes!("../assets/petcats/Cat-6/Cat-6-Walk.png")).unwrap();
        assert_eq!((w, h), (400, 50));
        assert!(px.chunks(4).any(|p| p[3] == 255));
    }
}

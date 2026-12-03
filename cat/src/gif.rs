//! A small animated-GIF encoder (median-cut palette, LZW), for previews of the cat's
//! animations.

/// Encode RGBA frames (all `w`×`h`) as a looping GIF; `delay` in hundredths of a second.
pub fn encode(w: usize, h: usize, frames: &[Vec<u8>], delay: u16) -> Vec<u8> {
    let palette = median_cut(frames, 256);
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    out.push(0xF7); // global colour table, 8 bits, 256 entries
    out.push(0);
    out.push(0);
    for i in 0..256 {
        let c = palette.get(i).copied().unwrap_or([0, 0, 0]);
        out.extend_from_slice(&c);
    }
    // Loop forever.
    out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    out.extend_from_slice(b"NETSCAPE2.0");
    out.extend_from_slice(&[0x03, 0x01, 0x00, 0x00, 0x00]);
    let mut cache = std::collections::HashMap::new();
    for f in frames {
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        out.extend_from_slice(&delay.to_le_bytes());
        out.extend_from_slice(&[0x00, 0x00]);
        out.push(0x2C);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&(w as u16).to_le_bytes());
        out.extend_from_slice(&(h as u16).to_le_bytes());
        out.push(0);
        let idx: Vec<u8> = f
            .chunks_exact(4)
            .map(|p| {
                let key = [p[0], p[1], p[2]];
                *cache.entry(key).or_insert_with(|| nearest(&palette, key))
            })
            .collect();
        lzw(&idx, 8, &mut out);
    }
    out.push(0x3B);
    out
}

fn nearest(pal: &[[u8; 3]], c: [u8; 3]) -> u8 {
    let mut best = (u32::MAX, 0);
    for (i, p) in pal.iter().enumerate() {
        let d = (0..3).map(|k| (p[k] as i32 - c[k] as i32).pow(2) as u32).sum::<u32>();
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1 as u8
}

fn median_cut(frames: &[Vec<u8>], n: usize) -> Vec<[u8; 3]> {
    let mut px: Vec<[u8; 3]> = Vec::new();
    let total: usize = frames.iter().map(|f| f.len() / 4).sum();
    let step = (total / 60000).max(1);
    let mut i = 0;
    for f in frames {
        for p in f.chunks_exact(4) {
            if i % step == 0 {
                px.push([p[0], p[1], p[2]]);
            }
            i += 1;
        }
    }
    let mut boxes = vec![px];
    while boxes.len() < n {
        // Split the box with the widest range.
        let (bi, ch, range) = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut best = (0, 0);
                for k in 0..3 {
                    let lo = b.iter().map(|p| p[k]).min().unwrap_or(0);
                    let hi = b.iter().map(|p| p[k]).max().unwrap_or(0);
                    if (hi - lo) as usize > best.1 {
                        best = (k, (hi - lo) as usize);
                    }
                }
                (i, best.0, best.1 * b.len().min(4000))
            })
            .max_by_key(|x| x.2)
            .unwrap();
        if range == 0 {
            break;
        }
        let mut b = boxes.swap_remove(bi);
        b.sort_unstable_by_key(|p| p[ch]);
        let tail = b.split_off(b.len() / 2);
        boxes.push(b);
        boxes.push(tail);
    }
    boxes
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let mut s = [0u64; 3];
            for p in b {
                for k in 0..3 {
                    s[k] += p[k] as u64;
                }
            }
            let n = b.len() as u64;
            [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8]
        })
        .collect()
}

fn lzw(data: &[u8], min_bits: u8, out: &mut Vec<u8>) {
    out.push(min_bits);
    let clear = 1u16 << min_bits;
    let end = clear + 1;
    let mut bits = min_bits + 1;
    let mut next = end + 1;
    let mut dict: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();
    let mut buf: u32 = 0;
    let mut nbuf = 0;
    let mut bytes: Vec<u8> = Vec::new();
    let mut emit = |code: u16, bits: u8, bytes: &mut Vec<u8>| {
        buf |= (code as u32) << nbuf;
        nbuf += bits as u32;
        while nbuf >= 8 {
            bytes.push(buf as u8);
            buf >>= 8;
            nbuf -= 8;
        }
    };
    emit(clear, bits, &mut bytes);
    let mut cur: Option<u16> = None;
    for &b in data {
        match cur {
            None => cur = Some(b as u16),
            Some(c) => {
                if let Some(&code) = dict.get(&(c, b)) {
                    cur = Some(code);
                } else {
                    emit(c, bits, &mut bytes);
                    if next < 4096 {
                        dict.insert((c, b), next);
                        next += 1;
                        if next > (1 << bits) && bits < 12 {
                            bits += 1;
                        }
                    } else {
                        emit(clear, bits, &mut bytes);
                        dict.clear();
                        bits = min_bits + 1;
                        next = end + 1;
                    }
                    cur = Some(b as u16);
                }
            }
        }
    }
    if let Some(c) = cur {
        emit(c, bits, &mut bytes);
    }
    emit(end, bits, &mut bytes);
    if nbuf > 0 {
        bytes.push(buf as u8);
    }
    for chunk in bytes.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0);
}

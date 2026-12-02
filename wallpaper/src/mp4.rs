//! A small MP4 (ISO BMFF) reader: just enough to play an H.264 or HEVC video track. It reads
//! the sample tables of the first video track (`stts`, `ctts`, `stsc`, `stsz`, `stco`/`co64`)
//! and the decoder configuration (`avcC`/`hvcC`). Samples are read from the file on demand.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub struct Sample {
    pub offset: u64,
    pub size: u32,
    /// Presentation time in track time units, starting at 0.
    pub pts: i64,
    pub duration: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

pub struct VideoTrack {
    file: File,
    pub codec: Codec,
    pub timescale: u32,
    /// Bytes of each NAL length prefix in the samples.
    pub length_size: usize,
    /// SPS and PPS from `avcC`, or VPS, SPS, PPS (and SEI) from `hvcC`.
    pub parameter_sets: Vec<Vec<u8>>,
    pub samples: Vec<Sample>,
    /// Length of one loop in track time units.
    pub duration: i64,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

/// The child boxes of `data`: (type, content).
fn boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 8 <= data.len() {
        let size32 = be32(data, at).unwrap_or(0) as u64;
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (header, size) = match size32 {
            0 => (8, (data.len() - at) as u64),
            1 => (16, be64(data, at + 8).unwrap_or(0)),
            s => (8, s),
        };
        if size < header as u64 || at as u64 + size > data.len() as u64 {
            break;
        }
        out.push((kind, &data[at + header..at + size as usize]));
        at += size as usize;
    }
    out
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).into_iter().find(|(k, _)| k == kind).map(|(_, c)| c)
}

/// Whether `path` is an MP4 whose first video track is HEVC (`hvc1`/`hev1`).
pub fn is_hevc(path: &Path) -> bool {
    matches!(VideoTrack::open(path), Ok(Some(t)) if t.codec == Codec::Hevc)
}

impl VideoTrack {
    /// `Ok(None)` if the file is no MP4 with an H.264 or HEVC video track.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        // Find `moov` among the top-level boxes without reading the media data.
        let mut at = 0u64;
        let mut moov = None;
        while at + 8 <= len {
            let mut head = [0u8; 16];
            file.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
            let n = file.read(&mut head).map_err(|e| e.to_string())?;
            if n < 8 {
                break;
            }
            let size32 = be32(&head, 0).unwrap() as u64;
            let (header, size) = match size32 {
                0 => (8, len - at),
                1 => (16, be64(&head, 8).unwrap_or(0)),
                s => (8, s),
            };
            if size < header {
                break;
            }
            if &head[4..8] == b"moov" {
                if size > 256 << 20 {
                    return Err("moov zu groß".into());
                }
                let mut data = vec![0u8; (size - header) as usize];
                file.seek(SeekFrom::Start(at + header)).map_err(|e| e.to_string())?;
                file.read_exact(&mut data).map_err(|e| e.to_string())?;
                moov = Some(data);
                break;
            }
            at += size;
        }
        let Some(moov) = moov else { return Ok(None) };
        for (kind, trak) in boxes(&moov) {
            if &kind != b"trak" {
                continue;
            }
            if let Some(track) = Self::from_trak(trak) {
                let (codec, (timescale, width, height, length_size, parameter_sets, samples, duration)) = track?;
                let _ = (width, height);
                return Ok(Some(VideoTrack { file, codec, timescale, length_size, parameter_sets, samples, duration }));
            }
        }
        Ok(None)
    }

    #[allow(clippy::type_complexity)]
    fn from_trak(trak: &[u8]) -> Option<Result<(Codec, (u32, u32, u32, usize, Vec<Vec<u8>>, Vec<Sample>, i64)), String>> {
        let mdia = child(trak, b"mdia")?;
        let hdlr = child(mdia, b"hdlr")?;
        if hdlr.get(8..12)? != b"vide" {
            return None;
        }
        let stbl = child(child(mdia, b"minf")?, b"stbl")?;
        let stsd = child(stbl, b"stsd")?;
        // stsd: version/flags, count, then sample entries.
        let entry = boxes(stsd.get(8..)?).into_iter().next()?;
        let codec = match &entry.0 {
            b"hvc1" | b"hev1" => Codec::Hevc,
            b"avc1" | b"avc3" => Codec::H264,
            _ => return None,
        };
        Some(Self::parse_track(codec, mdia, stbl, entry.1).map(|t| (codec, t)))
    }

    #[allow(clippy::type_complexity)]
    fn parse_track(codec: Codec, mdia: &[u8], stbl: &[u8], entry: &[u8]) -> Result<(u32, u32, u32, usize, Vec<Vec<u8>>, Vec<Sample>, i64), String> {
        let bad = || "MP4-Tabellen unvollständig".to_string();
        let mdhd = child(mdia, b"mdhd").ok_or_else(bad)?;
        let timescale = if mdhd[0] == 1 { be32(mdhd, 20) } else { be32(mdhd, 12) }.ok_or_else(bad)?;
        // VisualSampleEntry: 6 reserved + 2 index + 16 + width/height at 24/26, 78 bytes total.
        let width = be16(entry, 24).ok_or_else(bad)? as u32;
        let height = be16(entry, 26).ok_or_else(bad)? as u32;
        let mut parameter_sets = Vec::new();
        let length_size;
        if codec == Codec::Hevc {
            let hvcc = child(entry.get(78..).ok_or_else(bad)?, b"hvcC").ok_or_else(bad)?;
            length_size = (*hvcc.get(21).ok_or_else(bad)? as usize & 3) + 1;
            let arrays = *hvcc.get(22).ok_or_else(bad)? as usize;
            let mut at = 23;
            for _ in 0..arrays {
                let count = be16(hvcc, at + 1).ok_or_else(bad)? as usize;
                at += 3;
                for _ in 0..count {
                    let n = be16(hvcc, at).ok_or_else(bad)? as usize;
                    parameter_sets.push(hvcc.get(at + 2..at + 2 + n).ok_or_else(bad)?.to_vec());
                    at += 2 + n;
                }
            }
        } else {
            let avcc = child(entry.get(78..).ok_or_else(bad)?, b"avcC").ok_or_else(bad)?;
            length_size = (*avcc.get(4).ok_or_else(bad)? as usize & 3) + 1;
            let mut at = 5;
            for kind in 0..2 {
                let count = (*avcc.get(at).ok_or_else(bad)? as usize) & if kind == 0 { 0x1F } else { 0xFF };
                at += 1;
                for _ in 0..count {
                    let n = be16(avcc, at).ok_or_else(bad)? as usize;
                    parameter_sets.push(avcc.get(at + 2..at + 2 + n).ok_or_else(bad)?.to_vec());
                    at += 2 + n;
                }
            }
        }

        // Sizes.
        let mut sizes = Vec::new();
        if let Some(stsz) = child(stbl, b"stsz") {
            let fixed = be32(stsz, 4).ok_or_else(bad)?;
            let count = be32(stsz, 8).ok_or_else(bad)? as usize;
            for i in 0..count {
                sizes.push(if fixed != 0 { fixed } else { be32(stsz, 12 + 4 * i).ok_or_else(bad)? });
            }
        } else {
            return Err("stsz fehlt".into());
        }
        let n = sizes.len();
        // Chunk offsets and sample-to-chunk.
        let mut chunks = Vec::new();
        if let Some(stco) = child(stbl, b"stco") {
            for i in 0..be32(stco, 4).ok_or_else(bad)? as usize {
                chunks.push(be32(stco, 8 + 4 * i).ok_or_else(bad)? as u64);
            }
        } else if let Some(co64) = child(stbl, b"co64") {
            for i in 0..be32(co64, 4).ok_or_else(bad)? as usize {
                chunks.push(be64(co64, 8 + 8 * i).ok_or_else(bad)?);
            }
        }
        let stsc = child(stbl, b"stsc").ok_or_else(bad)?;
        let runs: Vec<(usize, usize)> = (0..be32(stsc, 4).ok_or_else(bad)? as usize)
            .map(|i| Some((be32(stsc, 8 + 12 * i)? as usize, be32(stsc, 12 + 12 * i)? as usize)))
            .collect::<Option<_>>()
            .ok_or_else(bad)?;
        let mut offsets = Vec::with_capacity(n);
        'chunks: for (c, &chunk_offset) in chunks.iter().enumerate() {
            let chunk_no = c + 1;
            let per = runs.iter().rev().find(|r| r.0 <= chunk_no).map_or(0, |r| r.1);
            let mut off = chunk_offset;
            for _ in 0..per {
                if offsets.len() == n {
                    break 'chunks;
                }
                offsets.push(off);
                off += sizes[offsets.len() - 1] as u64;
            }
        }
        if offsets.len() < n {
            return Err("stsc/stco passen nicht zu stsz".into());
        }
        // Decode times and composition offsets.
        let stts = child(stbl, b"stts").ok_or_else(bad)?;
        let mut durations = Vec::with_capacity(n);
        for i in 0..be32(stts, 4).ok_or_else(bad)? as usize {
            let count = be32(stts, 8 + 8 * i).ok_or_else(bad)?;
            let delta = be32(stts, 12 + 8 * i).ok_or_else(bad)?;
            durations.extend(std::iter::repeat_n(delta, count as usize));
        }
        durations.resize(n, *durations.last().unwrap_or(&1));
        let mut cts = vec![0i64; n];
        if let Some(ctts) = child(stbl, b"ctts") {
            let mut i = 0;
            for e in 0..be32(ctts, 4).ok_or_else(bad)? as usize {
                let count = be32(ctts, 8 + 8 * e).ok_or_else(bad)?;
                let off = be32(ctts, 12 + 8 * e).ok_or_else(bad)? as i32 as i64; // signed in v1, small in v0
                for _ in 0..count {
                    if i < n {
                        cts[i] = off;
                        i += 1;
                    }
                }
            }
        }
        let mut samples = Vec::with_capacity(n);
        let mut dts = 0i64;
        for i in 0..n {
            samples.push(Sample { offset: offsets[i], size: sizes[i], pts: dts + cts[i], duration: durations[i] });
            dts += durations[i] as i64;
        }
        let first = samples.iter().map(|s| s.pts).min().unwrap_or(0);
        for s in &mut samples {
            s.pts -= first;
        }
        let duration = samples.iter().map(|s| s.pts + s.duration as i64).max().unwrap_or(1).max(1);
        Ok((timescale.max(1), width, height, length_size, parameter_sets, samples, duration))
    }

    /// Read sample `i` into `buf`.
    pub fn read_sample(&mut self, i: usize, buf: &mut Vec<u8>) -> Result<(), String> {
        let s = self.samples.get(i).ok_or("Sample fehlt")?;
        buf.resize(s.size as usize, 0);
        self.file.seek(SeekFrom::Start(s.offset)).map_err(|e| e.to_string())?;
        self.file.read_exact(buf).map_err(|e| e.to_string())
    }
}

/// Convert length-prefixed NAL units to Annex B (start code 00 00 00 01 before each).
pub fn to_annex_b(sample: &[u8], length_size: usize, out: &mut Vec<u8>) {
    let mut at = 0;
    while at + length_size <= sample.len() {
        let mut n = 0usize;
        for i in 0..length_size {
            n = (n << 8) | sample[at + i] as usize;
        }
        at += length_size;
        if n == 0 || at + n > sample.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&sample[at..at + n]);
        at += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annex_b_conversion() {
        let sample = [0, 0, 0, 2, 0x26, 0x01, 0, 0, 0, 3, 0x02, 0x01, 0xAA];
        let mut out = Vec::new();
        to_annex_b(&sample, 4, &mut out);
        assert_eq!(out, vec![0, 0, 0, 1, 0x26, 0x01, 0, 0, 0, 1, 0x02, 0x01, 0xAA]);
    }

    #[test]
    fn walks_boxes() {
        let data = [0, 0, 0, 12, b'a', b'b', b'c', b'd', 1, 2, 3, 4, 0, 0, 0, 8, b'e', b'f', b'g', b'h'];
        let b = boxes(&data);
        assert_eq!(b.len(), 2);
        assert_eq!(&b[0].0, b"abcd");
        assert_eq!(b[0].1, &[1, 2, 3, 4]);
        assert!(b[1].1.is_empty());
    }
}

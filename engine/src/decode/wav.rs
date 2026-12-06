// wav.rs — RIFF/WAVE reader: PCM 8/16/24/32-bit, IEEE float 32/64-bit, and WAVE_FORMAT_EXTENSIBLE of those.
// Returns planar f32 in [-1, 1]. Unknown chunks are skipped; a truncated data chunk keeps the whole frames it has.

pub struct Decoded {
    pub rate: u32,
    pub chans: Vec<Vec<f32>>,
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

pub fn decode(b: &[u8]) -> Result<Decoded, String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a WAV file (no RIFF/WAVE header)".into());
    }
    let mut i = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // format, channels, rate, bits
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let size = u32le(b, i + 4) as usize;
        let body = i + 8;
        let end = body.saturating_add(size).min(b.len());
        if id == b"fmt " {
            if end - body < 16 {
                return Err("WAV fmt chunk too short".into());
            }
            let mut format = u16le(b, body);
            let ch = u16le(b, body + 2);
            let rate = u32le(b, body + 4);
            let bits = u16le(b, body + 14);
            if format == 0xFFFE && end - body >= 26 {
                format = u16le(b, body + 24); // the sub-format GUID starts with the format code
            }
            fmt = Some((format, ch, rate, bits));
        } else if id == b"data" {
            let (format, ch, rate, bits) = fmt.ok_or("WAV data before fmt")?;
            return samples(&b[body..end], format, ch, rate, bits);
        }
        i = body + size + (size & 1); // chunks are padded to an even size
    }
    Err("WAV file has no data chunk".into())
}

fn samples(d: &[u8], format: u16, ch: u16, rate: u32, bits: u16) -> Result<Decoded, String> {
    let nch = ch as usize;
    if nch == 0 || nch > 32 || rate == 0 {
        return Err("WAV: bad channel count or sample rate".into());
    }
    let bps = (bits as usize).div_ceil(8);
    if bps == 0 {
        return Err("WAV: bad bit depth".into());
    }
    let frames = d.len() / (bps * nch);
    let mut chans = vec![Vec::with_capacity(frames); nch];
    let read: fn(&[u8]) -> f32 = match (format, bits) {
        (1, 8) => |s| (s[0] as f32 - 128.0) / 128.0,
        (1, 16) => |s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
        (1, 24) => |s| (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
        (1, 32) => |s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
        (3, 32) => |s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        (3, 64) => |s| f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
        _ => return Err(format!("WAV: unsupported format {format} with {bits} bits")),
    };
    for f in 0..frames {
        for (c, chan) in chans.iter_mut().enumerate() {
            let o = (f * nch + c) * bps;
            chan.push(read(&d[o..o + bps]));
        }
    }
    Ok(Decoded { rate, chans })
}

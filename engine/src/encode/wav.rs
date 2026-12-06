// wav.rs — RIFF/WAVE writer. Integer formats are clamped and dithered (TPDF, 1 LSB) here and only here; 32-bit
// float is written as is.

/// `bits`: 16, 24 (PCM) or 32 (float). Planar input.
pub fn encode(chans: &[Vec<f32>], rate: u32, bits: u32) -> Vec<u8> {
    let nch = chans.len().max(1);
    let frames = chans.first().map_or(0, |c| c.len());
    let (format, bps): (u16, usize) = match bits {
        16 => (1, 2),
        24 => (1, 3),
        _ => (3, 4),
    };
    let data_len = frames * nch * bps;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&(nch as u16).to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&((rate as usize * nch * bps) as u32).to_le_bytes());
    out.extend_from_slice(&((nch * bps) as u16).to_le_bytes());
    out.extend_from_slice(&((bps * 8) as u16).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    let mut seed = 0x9E37_79B9u32;
    let mut rnd = move || {
        // xorshift32, uniform in [-0.5, 0.5)
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / 4_294_967_296.0 - 0.5
    };
    for f in 0..frames {
        for c in 0..nch {
            let v = chans.get(c).map_or(0.0, |ch| ch[f]);
            match bps {
                2 => {
                    let q = (v * 32767.0 + rnd() + rnd())
                        .round()
                        .clamp(-32768.0, 32767.0) as i16;
                    out.extend_from_slice(&q.to_le_bytes());
                }
                3 => {
                    let q = (v * 8_388_607.0 + rnd() + rnd())
                        .round()
                        .clamp(-8_388_608.0, 8_388_607.0) as i32;
                    out.extend_from_slice(&q.to_le_bytes()[0..3]);
                }
                _ => out.extend_from_slice(&v.to_le_bytes()),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::decode::wav::decode;

    #[test]
    fn roundtrip_all_formats() {
        let x: Vec<Vec<f32>> = vec![
            (0..1000).map(|i| (i as f32 * 0.05).sin() * 0.8).collect(),
            (0..1000).map(|i| (i as f32 * 0.03).cos() * 0.3).collect(),
        ];
        // TPDF dither (±1 LSB) + rounding + full-scale 2^(n-1)-1: at most 3 LSB
        for (bits, tol) in [(16, 3.0 / 32768.0), (24, 3.0 / 8_388_608.0), (32, 0.0)] {
            let d = decode(&super::encode(&x, 44100, bits)).unwrap();
            assert_eq!(d.rate, 44100);
            assert_eq!(d.chans.len(), 2);
            let err = d
                .chans
                .iter()
                .flatten()
                .zip(x.iter().flatten())
                .fold(0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(err <= tol, "{bits} bits: error {err}");
        }
    }

    #[test]
    fn clips_at_export_only() {
        let d = decode(&super::encode(&[vec![2.0, -2.0]], 8000, 16)).unwrap();
        assert!(d.chans[0][0] <= 1.0 && d.chans[0][1] >= -1.0);
    }
}

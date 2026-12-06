// ogg.rs — Ogg Opus muxer (RFC 3533 pages, RFC 7845 mapping). The browser encodes (WebCodecs AudioEncoder); this
// file only wraps its packets: OpusHead and OpusTags pages first, then the audio packets grouped into pages whose
// granule position counts 48 kHz samples, pre-skip included. The last page carries the exact end, so a decoder
// trims the encoder's padding.

const CRC_POLY: u32 = 0x04C1_1DB7;

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() {
        let mut r = (i as u32) << 24;
        for _ in 0..8 {
            r = if r & 0x8000_0000 != 0 {
                (r << 1) ^ CRC_POLY
            } else {
                r << 1
            };
        }
        *e = r;
    }
    t
}

pub struct OggOpus {
    out: Vec<u8>,
    serial: u32,
    seq: u32,
    crc: [u32; 256],
    pending: Vec<Vec<u8>>, // packets of the page being filled
    pending_segs: usize,
    granule: u64, // 48 kHz samples written so far, pre-skip included
    preskip: u16,
}

impl OggOpus {
    pub fn new(channels: u8, input_rate: u32, preskip: u16) -> Self {
        let mut m = OggOpus {
            out: Vec::new(),
            serial: 0x4F41_4544, // "OAED"
            seq: 0,
            crc: crc_table(),
            pending: Vec::new(),
            pending_segs: 0,
            granule: preskip as u64,
            preskip,
        };
        let mut head = b"OpusHead".to_vec();
        head.push(1); // version
        head.push(channels);
        head.extend_from_slice(&preskip.to_le_bytes());
        head.extend_from_slice(&input_rate.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        head.push(0); // mapping family 0: mono or stereo
        m.page(&[head], 0, 0x02);
        let vendor = b"oaeditor";
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0u32.to_le_bytes()); // no comments
        m.page(&[tags], 0, 0);
        m
    }

    /// Adds one Opus packet lasting `samples48` samples at 48 kHz.
    pub fn packet(&mut self, data: &[u8], samples48: u32) {
        let segs = data.len() / 255 + 1;
        if self.pending_segs + segs > 255
            || self.pending.iter().map(|p| p.len()).sum::<usize>() > 4000
        {
            self.flush(false);
        }
        self.pending.push(data.to_vec());
        self.pending_segs += segs;
        self.granule += samples48 as u64;
    }

    /// Ends the stream. `total48`: the true length in 48 kHz samples (without pre-skip and padding).
    pub fn finish(mut self, total48: u64) -> Vec<u8> {
        self.granule = self.granule.min(total48 + self.preskip as u64);
        self.flush(true);
        self.out
    }

    fn flush(&mut self, last: bool) {
        if self.pending.is_empty() && !last {
            return;
        }
        let packets = core::mem::take(&mut self.pending);
        self.pending_segs = 0;
        self.page(&packets, self.granule, if last { 0x04 } else { 0 });
    }

    fn page(&mut self, packets: &[Vec<u8>], granule: u64, flags: u8) {
        let mut lacing = Vec::new();
        for p in packets {
            let mut n = p.len();
            while n >= 255 {
                lacing.push(255u8);
                n -= 255;
            }
            lacing.push(n as u8);
        }
        let start = self.out.len();
        self.out.extend_from_slice(b"OggS");
        self.out.push(0);
        self.out.push(flags);
        self.out.extend_from_slice(&granule.to_le_bytes());
        self.out.extend_from_slice(&self.serial.to_le_bytes());
        self.out.extend_from_slice(&self.seq.to_le_bytes());
        self.out.extend_from_slice(&0u32.to_le_bytes()); // CRC, filled below
        self.out.push(lacing.len() as u8);
        self.out.extend_from_slice(&lacing);
        for p in packets {
            self.out.extend_from_slice(p);
        }
        let mut crc = 0u32;
        for &b in &self.out[start..] {
            crc = (crc << 8) ^ self.crc[((crc >> 24) as u8 ^ b) as usize];
        }
        self.out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
        self.seq += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads pages back: (flags, granule, packets).
    fn pages(b: &[u8]) -> Vec<(u8, u64, Vec<Vec<u8>>)> {
        let mut out = Vec::new();
        let mut i = 0;
        let crc = crc_table();
        while i < b.len() {
            assert_eq!(&b[i..i + 4], b"OggS");
            let flags = b[i + 5];
            let granule = u64::from_le_bytes(b[i + 6..i + 14].try_into().unwrap());
            let n = b[i + 26] as usize;
            let lacing = &b[i + 27..i + 27 + n];
            let body = i + 27 + n;
            let len: usize = lacing.iter().map(|&l| l as usize).sum();
            // the CRC is computed with its own field zeroed
            let mut page = b[i..body + len].to_vec();
            let stored = u32::from_le_bytes(page[22..26].try_into().unwrap());
            page[22..26].fill(0);
            let mut c = 0u32;
            for &x in &page {
                c = (c << 8) ^ crc[((c >> 24) as u8 ^ x) as usize];
            }
            assert_eq!(c, stored, "page CRC");
            let mut packets = vec![];
            let mut cur = vec![];
            let mut o = body;
            for &l in lacing {
                cur.extend_from_slice(&b[o..o + l as usize]);
                o += l as usize;
                if l < 255 {
                    packets.push(core::mem::take(&mut cur));
                }
            }
            out.push((flags, granule, packets));
            i = body + len;
        }
        out
    }

    #[test]
    fn headers_packets_and_granules() {
        let mut m = OggOpus::new(2, 44100, 312);
        let big = vec![7u8; 600]; // spans three lacing values
        for _ in 0..100 {
            m.packet(&big, 960);
        }
        let b = m.finish(100 * 960 - 500);
        let p = pages(&b);
        assert_eq!(p[0].0, 0x02);
        assert_eq!(&p[0].2[0][0..8], b"OpusHead");
        assert_eq!(p[0].2[0][9], 2);
        assert_eq!(&p[1].2[0][0..8], b"OpusTags");
        let audio: Vec<&Vec<u8>> = p[2..].iter().flat_map(|x| x.2.iter()).collect();
        assert_eq!(audio.len(), 100);
        assert!(audio.iter().all(|a| a.len() == 600 && a[0] == 7));
        let last = p.last().unwrap();
        assert_eq!(last.0 & 0x04, 0x04);
        assert_eq!(last.1, 312 + 100 * 960 - 500);
        assert!(p.windows(2).skip(2).all(|w| w[0].1 <= w[1].1));
    }
}

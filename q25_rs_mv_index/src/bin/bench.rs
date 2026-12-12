//! Throughput and residency of the record index builder.

use std::time::Instant;

use q25_rs_mv_index::{index, HEADER};

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 ^ (self.0 >> 33)
    }

    fn byte(&mut self) -> u8 {
        (self.next() >> 24) as u8
    }

    fn below(&mut self, n: u32) -> u32 {
        ((self.next() >> 33) as u32) % n
    }
}

fn crc16(data: &[u8]) -> u16 {
    let mut c: u16 = 0x1D0F;
    for &b in data {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x1021
            } else {
                c << 1
            };
        }
    }
    c
}

fn corpus(records: usize) -> Vec<u8> {
    let mut lcg = Lcg(0x5252_2026);
    let mut out = Vec::new();
    let mut ts = 0u32;
    for i in 0..records {
        let n = 200 + lcg.below(900) as usize;
        let mut body = vec![0u8; n];
        for b in body.iter_mut() {
            *b = lcg.byte();
        }
        let side: &[u8] = if i % 8 == 0 { b"ZL" } else { b"" };
        let mut kind = if i % 3 == 2 { 0x04u8 } else { 0u8 };
        if !side.is_empty() {
            kind |= 0x01;
        }
        if i % 11 == 0 {
            kind |= 0x02;
        }
        let align = (i % 4) as u8;
        let pad = if align == 0 {
            0
        } else {
            let m = 4 * align as usize;
            (m - (HEADER + body.len() + side.len()) % m) % m
        };
        let total = HEADER + body.len() + side.len() + pad;
        out.push(b'M');
        out.push(b'V');
        out.extend_from_slice(&(total as u16).to_le_bytes());
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.push(18);
        out.push(kind);
        out.push(align);
        out.push(0);
        out.extend_from_slice(&(i as u16).to_le_bytes());
        out.extend_from_slice(&ts.to_le_bytes());
        out.extend_from_slice(&crc16(&body).to_le_bytes());
        out.extend_from_slice(&(side.len() as u16).to_le_bytes());
        out.push(0);
        out.push(2);
        out.extend_from_slice(&body);
        out.extend_from_slice(side);
        for _ in 0..pad {
            out.push(0);
        }
        ts = ts.wrapping_add(31);
    }
    out
}

fn main() {
    let src = corpus(8000);
    let mut dst: Vec<u8> = Vec::with_capacity(src.len() + 64);
    let t0 = Instant::now();
    let stats = index(&src, &mut dst);
    let dt = t0.elapsed().as_secs_f64();
    assert_eq!(stats.out_len, dst.len());
    println!(
        "bytes={} seconds={:.4} GB/s={:.2} kept={} dropped={} resynced={} keyframes={} out_len={}",
        src.len(),
        dt,
        src.len() as f64 / dt / 1e9,
        stats.kept,
        stats.dropped,
        stats.resynced,
        stats.keyframes,
        stats.out_len
    );
}

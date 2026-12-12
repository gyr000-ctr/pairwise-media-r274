//! Behaviour, residency and throughput checks for the record index builder.
//!
//! The corpus and the expected result come from an independent reader that
//! materialises each record one byte at a time, so the two implementations
//! share nothing but the wire contract.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

use q25_rs_mv_index::{index, Index, HEADER};

// ---------------------------------------------------------------------------
// per thread allocation accounting
// ---------------------------------------------------------------------------
struct Counter;

thread_local! {
    static REC: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<u64> = const { Cell::new(0) };
    static PEAK: Cell<u64> = const { Cell::new(0) };
}

fn recording() -> bool {
    REC.try_with(|c| c.get()).unwrap_or(false)
}

unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() && recording() {
            let size = layout.size() as u64;
            let live = LIVE.with(|c| {
                let v = c.get() + size;
                c.set(v);
                v
            });
            PEAK.with(|c| {
                if live > c.get() {
                    c.set(live);
                }
            });
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        if recording() {
            LIVE.with(|c| c.set(c.get().saturating_sub(layout.size() as u64)));
        }
    }
}

#[global_allocator]
static ALLOC: Counter = Counter;

fn peak_alloc<F: FnOnce()>(f: F) -> u64 {
    LIVE.with(|c| c.set(0));
    PEAK.with(|c| c.set(0));
    REC.with(|c| c.set(true));
    f();
    REC.with(|c| c.set(false));
    PEAK.with(|c| c.get())
}

// ---------------------------------------------------------------------------
// corpus
// ---------------------------------------------------------------------------
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Lcg {
        Lcg(seed ^ 0x2026_1213_0000_0007)
    }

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

fn table() -> [u16; 256] {
    let mut t = [0u16; 256];
    for i in 0..256 {
        let mut c = (i as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x1021
            } else {
                c << 1
            };
        }
        t[i] = c;
    }
    t
}

fn crc16(data: &[u8]) -> u16 {
    let t = table();
    let mut c: u16 = 0x1D0F;
    for &b in data {
        c = (c << 8) ^ t[(((c >> 8) as u8) ^ b) as usize];
    }
    c
}

fn put(out: &mut Vec<u8>, seq: u16, ts: u32, body: &[u8], kind: u8, align: u8, side: &[u8]) -> usize {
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
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&ts.to_le_bytes());
    out.extend_from_slice(&crc16(body).to_le_bytes());
    out.extend_from_slice(&(side.len() as u16).to_le_bytes());
    out.push(0);
    out.push(2);
    out.extend_from_slice(body);
    out.extend_from_slice(side);
    for _ in 0..pad {
        out.push(0);
    }
    total
}

fn corpus(records: usize, seed: u64) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut lcg = Lcg::new(seed);
    let mut out = Vec::new();
    let mut spans = Vec::new();
    let mut ts = 0u32;
    for i in 0..records {
        let n = 120 + lcg.below(900) as usize;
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
        let at = out.len();
        let total = put(&mut out, i as u16, ts, &body, kind, align, side);
        spans.push((at, total));
        ts = ts.wrapping_add(31 + (i as u32 % 7));
    }
    (out, spans)
}

fn edge_corpus() -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, 0, 0, b"", 0, 0, b"");
    put(&mut out, 1, 0, b"", 0x01, 2, b"");
    put(&mut out, 2, 7, &vec![0x5Au8; 65513], 0, 0, b"");
    put(&mut out, 3, 9, &vec![0x11u8; 300], 0x04, 1, b"");
    put(&mut out, 4, 11, &vec![0x22u8; 64], 0x02, 3, b"");
    put(&mut out, 5, 13, &vec![0x33u8; 48], 0x01, 0, b"zoom");
    out
}

fn damaged_corpus() -> (Vec<u8>, usize) {
    let (mut buf, spans) = corpus(80, 424242);
    let mut expected = 0usize;
    if spans.len() > 24 {
        // declared header shorter than the smallest header
        buf[spans[2].0 + 6] = 12;
        expected += 1;
        // body length that contradicts the declared record length
        let at = spans[6].0;
        buf[at + 4] = buf[at + 4].wrapping_add(9);
        expected += 1;
        // alignment word the padding does not satisfy
        buf[spans[10].0 + 8] = 3;
        expected += 1;
        // forged check field
        buf[spans[14].0 + 16] ^= 0xFF;
        expected += 1;
        // declared length below the smallest header
        let at = spans[18].0;
        buf[at + 2] = 8;
        buf[at + 3] = 0;
        expected += 1;
        // version that is not the one this format carries
        buf[spans[22].0 + 21] = 1;
        expected += 1;
    }
    (buf, expected)
}

// ---------------------------------------------------------------------------
// independent reader: one byte at a time, no table
// ---------------------------------------------------------------------------
fn naive(src: &[u8]) -> (Index, Vec<u8>) {
    let n = src.len();
    let mut out: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    let mut kept = 0u32;
    let mut dropped = 0u32;
    let mut resynced = 0u64;
    let mut keyframes = 0u32;
    while pos + HEADER <= n {
        let mut head: Vec<u8> = Vec::new();
        for k in 0..HEADER {
            head.push(src[pos + k]);
        }
        let total = (head[2] as usize) | ((head[3] as usize) << 8);
        let blen = (head[4] as usize) | ((head[5] as usize) << 8);
        let slen = (head[18] as usize) | ((head[19] as usize) << 8);
        let kind = head[7];
        let align = head[8];
        let pad = if align == 0 || align > 3 {
            0
        } else {
            let m = 4 * align as usize;
            (m - (HEADER + blen + slen) % m) % m
        };
        let ok = head[0] == b'M'
            && head[1] == b'V'
            && total >= HEADER
            && head[6] == 18
            && head[21] == 2
            && head[9] == 0
            && head[20] == 0
            && align <= 3
            && kind & 0xF0 == 0
            && (kind & 1 != 0 || slen == 0)
            && total == HEADER + blen + slen + pad
            && pos + total <= n;
        if !ok {
            pos += 1;
            resynced += 1;
            continue;
        }
        let mut body: Vec<u8> = Vec::new();
        for k in 0..blen {
            body.push(src[pos + HEADER + k]);
        }
        let mut c: u16 = 0x1D0F;
        for &b in body.iter() {
            c ^= (b as u16) << 8;
            for _ in 0..8 {
                c = if c & 0x8000 != 0 {
                    (c << 1) ^ 0x1021
                } else {
                    c << 1
                };
            }
        }
        let want = (head[16] as u16) | ((head[17] as u16) << 8);
        if c != want {
            dropped += 1;
            pos += total;
            continue;
        }
        let seq = (head[10] as u16) | ((head[11] as u16) << 8);
        let ts = (head[12] as u32)
            | ((head[13] as u32) << 8)
            | ((head[14] as u32) << 16)
            | ((head[15] as u32) << 24);
        out.push((seq & 0xFF) as u8);
        out.push((seq >> 8) as u8);
        out.push(kind);
        out.push(0);
        for k in 0..4 {
            out.push(((ts >> (8 * k)) & 0xFF) as u8);
        }
        if kind & 2 != 0 {
            keyframes += 1;
        }
        kept += 1;
        pos += total;
    }
    (
        Index {
            kept,
            dropped,
            resynced,
            keyframes,
            out_len: out.len(),
        },
        out,
    )
}

fn run(src: &[u8]) -> (Index, Vec<u8>) {
    let mut dst = Vec::with_capacity(src.len() + 64);
    let stats = index(src, &mut dst);
    (stats, dst)
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------
#[test]
fn matches_the_reference_reader() {
    let (src, _spans) = corpus(240, 7);
    let (want, want_bytes) = naive(&src);
    let (got, got_bytes) = run(&src);
    assert_eq!(got, want, "counters differ: {:?} vs {:?}", got, want);
    assert_eq!(got_bytes, want_bytes, "index buffer differs");

    let edge = edge_corpus();
    let (want, want_bytes) = naive(&edge);
    let (got, got_bytes) = run(&edge);
    assert_eq!(got, want, "edge counters differ");
    assert_eq!(got_bytes, want_bytes, "edge index buffer differs");
}

#[test]
fn eats_malformed_records_and_carries_on() {
    let (bad, expected) = damaged_corpus();
    let (want, want_bytes) = naive(&bad);
    let (got, got_bytes) = run(&bad);
    assert_eq!(got, want, "damaged counters differ");
    assert_eq!(got_bytes, want_bytes, "damaged index buffer differs");
    assert!(got.resynced > 0, "the damaged buffer must force resyncs");
    assert!(
        got.resynced as usize >= expected,
        "expected at least {} resync steps, saw {}",
        expected,
        got.resynced
    );

    // a clean buffer still parses after the damage
    let (src, _spans) = corpus(120, 11);
    let (want, want_bytes) = naive(&src);
    let (got, got_bytes) = run(&src);
    assert_eq!(got, want);
    assert_eq!(got_bytes, want_bytes);

    // garbage does not panic and keeps nothing
    let junk = vec![0x13u8; 4096];
    let (got, bytes) = run(&junk);
    assert_eq!(got.kept, 0);
    assert!(bytes.is_empty());
}

#[test]
fn stays_within_the_small_budget() {
    let (src, _spans) = corpus(600, 19);
    let mut dst: Vec<u8> = Vec::with_capacity(src.len() + 64);
    dst.clear();
    let peak = peak_alloc(|| {
        let stats = index(&src, &mut dst);
        assert!(stats.kept > 0);
    });
    assert!(
        peak <= 32 * 1024,
        "peak heap {} bytes is over the small budget",
        peak
    );
}

#[test]
fn meets_the_throughput_tiers() {
    let (src, _spans) = corpus(6000, 23);
    let mut dst: Vec<u8> = Vec::with_capacity(src.len() + 64);

    let mut fast = f64::MAX;
    for _ in 0..3 {
        let t0 = Instant::now();
        let stats = index(&src, &mut dst);
        let dt = t0.elapsed().as_secs_f64();
        assert!(stats.kept > 0);
        if dt < fast {
            fast = dt;
        }
    }

    let mut slow = f64::MAX;
    for _ in 0..2 {
        let t0 = Instant::now();
        let (_stats, _bytes) = naive(&src);
        let dt = t0.elapsed().as_secs_f64();
        if dt < slow {
            slow = dt;
        }
    }

    let ratio = slow / fast;
    let fast_gib = src.len() as f64 / fast / 1e9;
    let slow_gib = src.len() as f64 / slow / 1e9;
    println!(
        "index {:.2} GB/s, reference {:.2} GB/s, ratio {:.1}x",
        fast_gib, slow_gib, ratio
    );

    let mut probe: Vec<u8> = Vec::with_capacity(src.len() + 64);
    probe.clear();
    let peak = peak_alloc(|| {
        index(&src, &mut probe);
    });
    if peak <= 32 * 1024 {
        assert!(
            ratio >= 4.0,
            "small budget tier needs 4x of the reference, got {:.1}x",
            ratio
        );
    } else if peak <= 256 * 1024 {
        assert!(
            ratio >= 8.0,
            "relaxed budget tier needs 8x of the reference, got {:.1}x",
            ratio
        );
    } else {
        panic!("peak heap {} bytes is over every budget", peak);
    }
}

#[test]
fn eight_shards_agree_with_sequential() {
    let (src, _spans) = corpus(400, 29);
    let step = src.len() / 8;
    let shards: Vec<Vec<u8>> = (0..8)
        .map(|i| {
            let end = if i == 7 { src.len() } else { (i + 1) * step };
            src[i * step..end].to_vec()
        })
        .collect();
    let sequential: Vec<(Index, Vec<u8>)> = shards.iter().map(|s| run(s)).collect();
    let handles: Vec<_> = shards
        .into_iter()
        .map(|s| std::thread::spawn(move || run(&s)))
        .collect();
    for (i, h) in handles.into_iter().enumerate() {
        let got = h.join().expect("worker panicked");
        assert_eq!(got.0, sequential[i].0, "shard {} counters", i);
        assert_eq!(got.1, sequential[i].1, "shard {} bytes", i);
    }
}

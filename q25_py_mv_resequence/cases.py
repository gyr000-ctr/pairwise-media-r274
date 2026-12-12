"""Seed corpus for q25_py_mv_resequence.

Wire contract (fixture)
-----------------------
A byte stream is a sequence of records.  Record layout, little endian, the
header is 22 bytes:

  [0:2]   magic b"MV"
  [2:4]   total      whole record length in bytes, header included
  [4:6]   body_len   payload byte count
  [6]     hdr_len    declared header size, must be 18
  [7]     kind       bit0 side block present, bit1 keyframe, bit2 video,
                     bits 4..7 must be 0
  [8]     align      0..3; when non-zero the record is padded up to a multiple
                     of 4*align
  [9]     reserved   must be 0
  [10:12] seq        per-track sequence number
  [12:16] ts         audio: sample position at 48 kHz, video: milliseconds
  [16:18] check      CRC-16/AUG-CCITT (poly 0x1021, init 0x1D0F, no
                     reflection, no final xor) over the payload
  [18:20] side_len   side block byte count, must be 0 when bit0 is clear
  [20]    reserved2  must be 0
  [21]    version    must be 2
  [22:22+body_len] payload, then side_len side bytes, then zero padding.

A candidate record is plausible when the magic matches, 22 <= total <= 65535,
hdr_len is 18, version is 2, both reserved bytes are 0, align is at most 3,
side_len is 0 unless bit0 is set, the high nibble of kind is 0, and total
equals 22 + body_len + side_len + pad with
pad = (-(22 + body_len + side_len)) % (4*align) when align is non-zero.
A plausible record is kept only when its check field matches; it is consumed
whole either way.  A non-plausible candidate moves the reader one byte on and
the byte is dropped silently.
"""
import random
from binascii import crc_hqx

HDR = 22
CRC_INIT = 0x1D0F


def _rec(seq, ts, body, kind=0, align=0, side=b"", **bad):
    blen = bad.get("body_len", len(body))
    slen = bad.get("side_len", len(side))
    al = bad.get("align_field", align)
    pad = 0 if not align else (-(HDR + len(body) + len(side))) % (4 * align)
    total = bad.get("total", HDR + len(body) + len(side) + pad)
    check = bad.get("check", crc_hqx(body, CRC_INIT))
    out = bytearray(b"MV")
    out += (total & 0xFFFF).to_bytes(2, "little")
    out += (blen & 0xFFFF).to_bytes(2, "little")
    out += bytes((bad.get("hdr_len", 18), kind & 0xFF, al & 0xFF,
                  bad.get("reserved", 0)))
    out += (seq & 0xFFFF).to_bytes(2, "little")
    out += (ts & 0xFFFFFFFF).to_bytes(4, "little")
    out += (check & 0xFFFF).to_bytes(2, "little")
    out += (slen & 0xFFFF).to_bytes(2, "little")
    out += bytes((bad.get("reserved2", 0), bad.get("version", 2)))
    return bytes(out) + body + side + b"\x00" * pad


def _build(rnd, n):
    """Interleaved audio/video records, monotone seq and ts inside a track."""
    out = []
    aseq = 0
    vseq = 0
    ats = 0
    vts = 0
    for i in range(n):
        if i % 3 == 2:
            body = rnd.randbytes(rnd.randrange(90, 700))
            side = b"K" * rnd.randrange(1, 4) if i % 9 == 0 else b""
            kind = 0x04 | (0x01 if side else 0) | (0x02 if i % 15 == 14 else 0)
            out.append(("v", _rec(vseq, vts, body, kind,
                                  rnd.choice((0, 0, 2, 3)), side)))
            vseq = (vseq + 1) & 0xFFFF
            vts += 33 + i % 5
        else:
            nsamp = rnd.randrange(32, 380)
            body = rnd.randbytes(2 * nsamp)
            side = b"A" * rnd.randrange(1, 5) if i % 7 == 0 else b""
            kind = 0x01 if side else 0
            out.append(("a", _rec(aseq, ats, body, kind,
                                  rnd.choice((0, 0, 0, 1)), side)))
            aseq = (aseq + 1) & 0xFFFF
            ats += nsamp
    return out


def _shuffled(rnd, n):
    """One track only, with repeats, swaps and a long forward jump."""
    out = []
    seq = 0
    ts = 0
    for i in range(n):
        body = rnd.randbytes(rnd.randrange(40, 260))
        if i and i % 13 == 0:
            out.append(_rec((seq - 1) & 0xFFFF, ts, body))
            seq = (seq + 1) & 0xFFFF
        elif i and i % 17 == 0:
            out.append(_rec((seq + 1) & 0xFFFF, ts, body))
            out.append(_rec(seq, ts + 10, body))
            seq = (seq + 2) & 0xFFFF
        elif i and i % 41 == 0:
            seq = (seq + 200) & 0xFFFF
            out.append(_rec(seq, ts, body))
            seq = (seq + 1) & 0xFFFF
        else:
            out.append(_rec(seq, ts, body))
            seq = (seq + 1) & 0xFFFF
        ts += rnd.randrange(1, 40)
    return out


def _attacked(rnd, n):
    """Well-formed records with eight damaged ones spliced in."""
    recs = [f for _k, f in _build(rnd, n)]
    for idx, bad in (
            (4, _rec(1, 0, b"\x00" * 180, body_len=189)),
            (9, _rec(2, 0, b"\x00" * 120, hdr_len=12)),
            (15, _rec(3, 0, b"\x00" * 140, align_field=2)),
            (21, _rec(4, 0, rnd.randbytes(200), check=0x1234)),
            (27, _rec(5, 0, b"\x00" * 60, total=12)),
            (33, _rec(6, 0, b"\x00" * 90, reserved=1)),
            (39, _rec(7, 0, b"\x00" * 90, version=1)),
            (45, _rec(8, 0, b"\x00" * 90, side_len=3)),
    ):
        recs.insert(idx % len(recs), bad)
    return recs


def streams():
    rnd = random.Random(20261213)
    out = [("empty", b"")]
    out.append(("clean", b"".join(f for _k, f in _build(rnd, 240))))
    out.append(("attacked", b"".join(_attacked(rnd, 180))))
    out.append(("audio-only", b"".join(f for k, f in _build(rnd, 150) if k == "a")))
    out.append(("video-only", b"".join(f for k, f in _build(rnd, 150) if k == "v")))
    out.append(("shuffled", b"".join(_shuffled(rnd, 180))))
    edge = [
        _rec(0, 0, b""),
        _rec(1, 0, b"", kind=0x01, align=2),
        _rec(2, 7, rnd.randbytes(65513)),
        _rec(3, 9, rnd.randbytes(300), kind=0x04, align=1),
        _rec(4, 11, b"\x00" * 64, kind=0x02, align=3),
        _rec(5, 13, b"\x00" * 64, kind=0x06),
        _rec(6, 15, rnd.randbytes(48), kind=0x01, side=b"zoom"),
    ]
    out.append(("edge-classes", b"".join(edge)))
    return out


def timing():
    rnd = random.Random(9901)
    return b"".join(f for _k, f in _build(rnd, 300))

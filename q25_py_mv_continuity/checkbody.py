# -*- coding: utf-8 -*-
"""Straightforward materialising reader; timing denominator only."""
import time

HDR = 22
CRC_INIT = 0x1D0F
M64 = (1 << 64) - 1
INIT = 0x243F6A8885A308D3


def timeit(fn, repeat):
    best = 1e9
    for _ in range(repeat):
        t0 = time.perf_counter()
        fn()
        dt = time.perf_counter() - t0
        if dt < best:
            best = dt
    return best


def _crc_byte(c, b):
    c ^= b << 8
    for _ in range(8):
        if c & 0x8000:
            c = ((c << 1) ^ 0x1021) & 0xFFFF
        else:
            c = (c << 1) & 0xFFFF
    return c


class _Slow(object):
    def __init__(self):
        self.buf = bytearray()
        self.st = 0
        self.remain = 0
        self.crc = CRC_INIT
        self.pend = None
        self.pad = 0
        self.h = INIT
        self.recs = 0
        self.back = 0
        self.fwd = 0
        self.gaps = 0
        self.max_step = 0
        self.sum_step = 0
        self.prev = [None, None]

    def _open(self):
        b = self.buf
        if b[0] != 0x4D or b[1] != 0x56:
            return False
        total = b[2] | (b[3] << 8)
        blen = b[4] | (b[5] << 8)
        slen = b[18] | (b[19] << 8)
        kind = b[7]
        align = b[8]
        if total < HDR or b[6] != 18 or b[21] != 2 or b[9] or b[20]:
            return False
        if align > 3 or (kind & 0xF0) or (not (kind & 1) and slen):
            return False
        pad = (-(HDR + blen + slen)) % (4 * align) if align else 0
        if total != HDR + blen + slen + pad:
            return False
        self.pend = (b[10] | (b[11] << 8),
                     b[12] | (b[13] << 8) | (b[14] << 16) | (b[15] << 24),
                     kind, blen, slen, b[16] | (b[17] << 8))
        self.buf = bytearray()
        self.crc = CRC_INIT
        self.pad = pad
        self.st = 1
        self.remain = blen
        if not blen:
            if slen:
                self.st = 2
                self.remain = slen
            elif pad:
                self.st = 3
                self.remain = pad
            else:
                self.st = 0
                self._commit()
        return True

    def _commit(self):
        seq, ts, kind, blen, _slen, want = self.pend
        self.pend = None
        self.st = 0
        if self.crc != want:
            return
        tr = 1 if kind & 4 else 0
        self.recs += 1
        prev = self.prev[tr]
        if prev is None:
            d = 0
        else:
            d = ts - prev
            if d < 0:
                self.back += 1
            elif d:
                self.fwd += 1
                if d > 900:
                    self.gaps += 1
                if d > self.max_step:
                    self.max_step = d
                self.sum_step += d
        self.prev[tr] = ts
        self.h = (self.h * 1000003 +
                  (((seq << 32) | (d & 0xFFFFFFFF)) & M64)) & M64

    def push(self, byte):
        st = self.st
        if st == 0:
            self.buf.append(byte)
            if len(self.buf) < HDR:
                return
            if not self._open():
                del self.buf[0]
            return
        if st == 1:
            self.crc = _crc_byte(self.crc, byte)
        if self.remain > 1:
            self.remain -= 1
            return
        self.remain = 0
        if st == 1:
            slen = self.pend[4]
            if slen:
                self.st = 2
                self.remain = slen
            elif self.pad:
                self.st = 3
                self.remain = self.pad
            else:
                self._commit()
        elif st == 2:
            if self.pad:
                self.st = 3
                self.remain = self.pad
            else:
                self._commit()
        else:
            self._commit()

    def result(self):
        return (self.recs, self.back, self.gaps, self.max_step,
                self.sum_step, self.h)


def naive(stream):
    r = _Slow()
    for k in stream:
        r.push(k)
    return r.result()

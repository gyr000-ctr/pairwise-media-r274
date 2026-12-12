"""Windowed resequencer over a chunked media record stream

Wire contract (fixture)
-----------------------
A byte stream is a sequence of records, little endian, 22 byte header:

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
whole either way.  A non-plausible candidate moves the reader one byte on.

finish() returns six ints: (accepted, duplicates, late, restarts,
delivered, digest).  A track keeps a base seq and a 64 slot window; delta is
(seq - base) modulo 65536, taken before the base moves.
  accepted    delta below 64 and the slot was still empty
  duplicates  delta below 64 and the slot was already set
  late        delta at or above 0xFFC0, i.e. behind the base by less than 64
  restarts    any other delta: the base jumps to seq + 1 and the window clears
  delivered   number of times the base advanced by one, including the cascade
              that follows a fill of the lowest slot
  digest      h = (h * 1000003 + ((seq << 24) | (delta << 8) | track)) with h
              starting at 0x243F6A8885A308D3, track 1 for video and 0 for audio
"""


class ReorderWindow:
    def __init__(self):
        raise NotImplementedError

    def feed(self, chunk):
        raise NotImplementedError

    def finish(self):
        raise NotImplementedError

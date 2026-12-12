//! Record index builder for the capture mirror.
//!
//! Wire contract (fixture)
//! -----------------------
//! A capture buffer is a run of records.  Record layout, little endian, the
//! header is 22 bytes:
//!
//! ```text
//!   [0:2]   magic b"MV"
//!   [2:4]   total      whole record length in bytes, header included
//!   [4:6]   body_len   payload byte count
//!   [6]     hdr_len    declared header size, must be 18
//!   [7]     kind       bit0 side block present, bit1 keyframe, bit2 video,
//!                      bits 4..7 must be 0
//!   [8]     align      0..3; when non-zero the record is padded up to a
//!                      multiple of 4*align
//!   [9]     reserved   must be 0
//!   [10:12] seq        per-track sequence number
//!   [12:16] ts         audio: sample position at 48 kHz, video: milliseconds
//!   [16:18] check      CRC-16/AUG-CCITT (poly 0x1021, init 0x1D0F, no
//!                      reflection, no final xor) over the payload
//!   [18:20] side_len   side block byte count, must be 0 when bit0 is clear
//!   [20]    reserved2  must be 0
//!   [21]    version    must be 2
//!   [22:22+body_len] payload, then side_len side bytes, then zero padding
//! ```
//!
//! A candidate record is plausible when the magic matches, total is between
//! 22 and 65535, hdr_len is 18, version is 2, both reserved bytes are 0,
//! align is at most 3, side_len is 0 unless bit0 is set, the high nibble of
//! kind is 0, and total equals 22 + body_len + side_len + pad with
//! pad = (-(22 + body_len + side_len)) % (4*align) when align is non-zero.
//! A plausible record is kept only when its check field matches; it is
//! consumed whole either way.  A non-plausible candidate moves the reader one
//! byte on and that byte is dropped.
//!
//! `index` appends eight bytes per kept record to `dst`: seq (u16 LE), kind
//! (u8), 0, ts (u32 LE).  `kept` counts the entries written, `dropped` the
//! plausible records rejected by the check field, `resynced` the one byte
//! steps, `keyframes` the kept records whose bit1 is set, and `out_len` the
//! length of `dst`.

pub const HEADER: usize = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Index {
    pub kept: u32,
    pub dropped: u32,
    pub resynced: u64,
    pub keyframes: u32,
    pub out_len: usize,
}

pub fn index(src: &[u8], dst: &mut Vec<u8>) -> Index {
    todo!()
}

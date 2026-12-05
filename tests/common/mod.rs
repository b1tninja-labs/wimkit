//! Hand-built images for the tests. The paper has no sample (its figures show "TBD" values), so every image here is
//! built from the derived layout in `docs/sources.md`, not captured from a real file.
#![allow(dead_code)]

pub const HEADER_LEN: usize = 208;

/// A valid uncompressed header: one part, one image, boot index 0, all resource headers zero.
pub fn header() -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..8].copy_from_slice(b"MSWIM\0\0\0");
    put32(&mut h, 8, 208); // cbSize
    put32(&mut h, 12, 0x0001_0d00); // version (a reported value only)
    put16(&mut h, 40, 1); // part number
    put16(&mut h, 42, 1); // total parts
    put32(&mut h, 44, 1); // image count
    h
}

pub fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

pub fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub fn put64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// A 24-byte resource header: stored size (low 56 bits), flags (top byte), offset, original size.
pub fn reshdr(size: u64, flags: u8, offset: u64, original: u64) -> [u8; 24] {
    let mut r = [0u8; 24];
    put64(&mut r, 0, size | (u64::from(flags) << 56));
    put64(&mut r, 8, offset);
    put64(&mut r, 16, original);
    r
}

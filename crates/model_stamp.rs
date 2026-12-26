/// FNV-1a over eight bytes at a time, shared with the installer builder.
pub fn stamp(data: &[u8]) -> u64 {
    data.chunks(8).fold(0xcbf29ce484222325, |h: u64, c| {
        let mut b = [0; 8];
        b[..c.len()].copy_from_slice(c);
        (h ^ u64::from_le_bytes(b)).wrapping_mul(0x100000001b3)
    })
}

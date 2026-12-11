// FNV-1a, the byte hash shared by the runtime's row kinds and the engine's build ID. The engine's
// build script includes this file whole (`include!`), so it names nothing else in the crate.

/// FNV-1a's 64-bit offset basis.
pub const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a's 64-bit prime.
pub const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// `hash` folded over `bytes` (FNV-1a).
pub const fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        hash = (hash ^ bytes[i] as u64).wrapping_mul(FNV_PRIME);
        i += 1;
    }
    hash
}

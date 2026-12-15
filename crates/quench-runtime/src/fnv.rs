// FNV-1a, the byte hash shared by the runtime's row kinds, the engine's build ID and the bjit build's
// cache keys. The engine's build script includes this file whole (`include!`), and the bjit build
// includes it as a module (`#[path]`), so it names nothing else in the crate.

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

/// FNV-1a's 128-bit offset basis. A stable hash (the standard library's is not promised across
/// releases), wide enough that two different inputs never share a key in practice.
#[allow(dead_code)] // The engine's build script hashes 64 bits only.
pub const FNV128_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;

/// FNV-1a's 128-bit prime.
#[allow(dead_code)] // The engine's build script hashes 64 bits only.
pub const FNV128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

/// `hash` folded over `bytes` (128-bit FNV-1a).
#[allow(dead_code)] // The engine's build script hashes 64 bits only.
pub const fn fnv128_bytes(mut hash: u128, mut bytes: &[u8]) -> u128 {
    // The build script runs without LLVM optimization. One slice match
    // proves all eight bytes are present while retaining the serial FNV fold.
    macro_rules! fold {
        ($($byte:ident),+) => {
            $(hash = (hash ^ *$byte as u128).wrapping_mul(FNV128_PRIME);)+
        };
    }
    while let [a, b, c, d, e, f, g, h, rest @ ..] = bytes {
        fold!(a, b, c, d, e, f, g, h);
        bytes = rest;
    }
    while let [byte, rest @ ..] = bytes {
        fold!(byte);
        bytes = rest;
    }
    hash
}

/// A 128-bit FNV-1a state that hashes fields: each `field` or `fragments` sequence is framed by its
/// length, so the concatenation of two fields is not ambiguous.
#[allow(dead_code)] // The engine's build script hashes 64 bits only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fnv128(pub u128);

impl Default for Fnv128 {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)] // The engine's build script hashes 64 bits only.
impl Fnv128 {
    pub const fn new() -> Self {
        Self(FNV128_OFFSET_BASIS)
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.0 = fnv128_bytes(self.0, bytes);
    }

    /// `bytes` with its length first, so the concatenation of two fields is not ambiguous.
    pub fn field(&mut self, bytes: &[u8]) {
        self.fragments(&[bytes]);
    }

    /// The entire sequence is one field, independent of how it was split.
    pub fn fragments(&mut self, parts: &[impl AsRef<[u8]>]) {
        let length: usize = parts.iter().map(|part| part.as_ref().len()).sum();
        self.bytes(&(length as u64).to_le_bytes());
        for part in parts {
            self.bytes(part.as_ref());
        }
    }
}

//! Words both sides of the stencil boundary read: the stencils (`stencils/layout.rs` includes this
//! file by path) and the runtime (`quench_bjit::shared_words`). One home: the runtime's own copies
//! of these words are re-exports.

/// Bits of a body's capture word that hold the dense slots' address (a user-space address fits
/// 48 bits); the slot count sits above them.
pub const CAPTURE_ADDRESS_BITS: u32 = 48;
/// The bit of a body's capture word that says its dense slots admit every direct store (`dispatch_fast::CAPTURE_STORES`).
pub const CAPTURE_STORES_BIT: u64 = 1;

/// The dense slots' address a body's capture word names (its low bit cleared).
pub const fn capture_values(word: u64) -> u64 {
    word & ((1 << CAPTURE_ADDRESS_BITS) - 1) & !CAPTURE_STORES_BIT
}
/// Whether those slots admit every direct store.
pub const fn capture_stores(word: u64) -> u64 {
    word & CAPTURE_STORES_BIT
}
/// The count of those slots.
pub const fn capture_len(word: u64) -> u64 {
    word >> CAPTURE_ADDRESS_BITS
}

/// The discriminants of `FlatUnits`, which a string record starts with.
pub mod string_tag {
    /// Where a record keeps its form's tag: the record is its `FlatUnits`.
    pub const TAG_OFFSET: i32 = 0;
    /// `FlatUnits::Short`: ASCII text inline in the record.
    pub const TAG_SHORT: u8 = 0;
    /// `FlatUnits::Ascii`: ASCII text in a shared allocation of its bytes.
    pub const TAG_ASCII: u8 = 1;
    /// `FlatUnits::AsciiSlice`, which follows `Ascii`.
    pub const TAG_ASCII_SLICE: u8 = TAG_ASCII + 1;
    /// `FlatUnits::Wide`: UTF-16 text in a shared allocation of its units.
    pub const TAG_WIDE: u8 = TAG_ASCII_SLICE + 1;
    /// `FlatUnits::AsciiPrefix`: the first units of an ASCII append buffer, text built by appends
    /// (`WideSlice` lies between it and `Wide`).
    pub const TAG_ASCII_PREFIX: u8 = TAG_WIDE + 2;
    /// `FlatUnits::Latin1`: one byte per unit, units up to U+00FF, with some unit past ASCII, in
    /// a shared allocation of its bytes (laid out as `Ascii` is).
    pub const TAG_LATIN1: u8 = 8;
    /// The niche rustc gives the first variant past `FlatUnits`'s tags, the one value below
    /// `TAG_SHORT` (wrapping): `Repr::Shared`, a record whose text is behind its
    /// `Rc<JsStringInner>`, and an unset `OnceCell<FlatUnits>`. `native_string` proves both.
    pub const TAG_SHARED_REPR: u8 = TAG_SHORT.wrapping_sub(1);
}

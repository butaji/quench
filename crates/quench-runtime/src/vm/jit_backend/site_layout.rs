//! The words of a residual image's site table (`code_sites`), one home for the build that writes it and the image
//! that reads it (`aot::residual::unwind`, compiled into the support object by path): a header (the count of spans,
//! then of sites), each function's span (its address, its code's bytes with `FRAMED`, the end of its sites), each
//! call site (its return address's offset, its handler's or `NO_HANDLER`, its frame distance with its count of root
//! words above `FRAME_BITS`), then the sites' root bitmaps.

/// The bytes of the table's header: the count of spans, then of sites, a `u32` each.
pub const HEADER_BYTES: usize = 2 * size_of::<u32>();
/// The bytes of a span (its function's address, then two words) and of a site (three words).
pub const SPAN_BYTES: usize = size_of::<u64>() + 2 * size_of::<u32>();
pub const SITE_BYTES: usize = 3 * size_of::<u32>();
/// The bit of a span's code bytes that marks a function keeping a frame record.
pub const FRAMED: u32 = 1 << 31;
/// The handler of a call site that catches nothing.
pub const NO_HANDLER: u32 = u32::MAX;
/// The bits of a site's frame distance: its count of root words is above them.
pub const FRAME_BITS: u32 = 24;
/// The bytes of a root slot, the unit of a site's root bitmap: a word.
pub const ROOT_SLOT_BYTES: u32 = 8;

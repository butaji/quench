//! The words of a residual image's site table (`code_sites`), one home for the build that writes it and the image
//! that reads it (`aot::residual::unwind`, compiled into the support object by path): a header (the counts of spans
//! and of sites), each function's span (its address, its code's bytes with `FRAMED`, the end of its sites), then each
//! catching call site (its return address's offset, the stack pointer's distance below the frame pointer there, and
//! its handler's offset).

/// The counts the header holds: spans, sites.
pub const HEADER_COUNTS: usize = 2;
/// The bytes of the table's header: its counts, padded to the alignment of a span's address.
pub const HEADER_BYTES: usize =
    (HEADER_COUNTS * size_of::<u32>()).next_multiple_of(size_of::<u64>());
/// The bytes of a span (its function's address, then two words) and of a site (three words).
pub const SPAN_BYTES: usize = size_of::<u64>() + 2 * size_of::<u32>();
pub const SITE_BYTES: usize = 3 * size_of::<u32>();
/// The bit of a span's code bytes that marks a function keeping a frame record.
pub const FRAMED: u32 = 1 << 31;

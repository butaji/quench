//! The words of a residual image's site table (`code_sites`), one home for the build that writes it and the image
//! that reads it (`aot::residual::unwind`, compiled into the support object by path): a header (the counts of spans,
//! sites, catches and root words), each function's span (its address, its code's bytes with `FRAMED`, the end of its sites), each
//! call site (its return address's offset, its frame distance with its count of root words above `FRAME_BITS`, and
//! where its root bitmap starts), each catching site (its index and its handler's offset), then the root bitmaps, each
//! held once however many sites share it.

/// The counts the header holds: spans, sites, catches, root words.
pub const HEADER_COUNTS: usize = 4;
/// The bytes of the table's header: its counts, padded to the alignment of a span's address.
pub const HEADER_BYTES: usize = (HEADER_COUNTS * size_of::<u32>()).next_multiple_of(size_of::<u64>());
/// The bytes of a span (its function's address, then two words), of a site (three words) and of a catch (two words).
pub const SPAN_BYTES: usize = size_of::<u64>() + 2 * size_of::<u32>();
pub const SITE_BYTES: usize = 3 * size_of::<u32>();
pub const CATCH_BYTES: usize = 2 * size_of::<u32>();
/// The bit of a span's code bytes that marks a function keeping a frame record.
pub const FRAMED: u32 = 1 << 31;
/// The bits of a site's frame distance word below its count of root words.
pub const FRAME_BITS: u32 = 24;
/// The bytes of a root slot, the unit of a site's root bitmap: a word.
pub const ROOT_SLOT_BYTES: u32 = 8;

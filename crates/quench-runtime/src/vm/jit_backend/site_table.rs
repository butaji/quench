//! The words of a residual image's site table (`code_sites`) that the table's reader also needs: a
//! file of its own so the strict image's support object (`aot/residual/unwind.rs`), which links no
//! crate, mounts it.

/// The first word of a span entry (`unwind::SPAN`), and a site's handler where it catches nothing.
pub const SPAN: u32 = u32::MAX;
/// The bytes of the table's header: the entry count.
pub const HEADER_BYTES: usize = 8;

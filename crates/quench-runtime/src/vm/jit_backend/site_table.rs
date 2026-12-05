//! The layout of a residual image's site table: the compiler writes it (`code_sites`) and the
//! image's unwinder reads it (`quench/src/aot/residual/unwind.rs`, which includes this file by path).

/// The first word of a span entry: the function's code, not a call site.
pub const SPAN: u32 = u32::MAX;
/// The handler of a call site that catches nothing.
pub const NO_HANDLER: u32 = u32::MAX;
/// The bytes of the table before its entries: the entry count.
pub const HEADER_BYTES: usize = 8;
/// The bytes of one entry: a function's address and four words.
pub const ENTRY_BYTES: usize = 24;

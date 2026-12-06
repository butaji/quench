//! The UTF-16 code units of the line terminators text readers split on. A file of its own so the
//! strict image's support object (`aot/replay_support.rs`), which links no crate, mounts it too.

pub const LINE_FEED: u16 = b'\n' as u16;
pub const CARRIAGE_RETURN: u16 = b'\r' as u16;

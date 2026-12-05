//! The UTF-16 code units of the line terminators text readers split on: the runtime's `units`
//! re-exports them, and a strict image's input reader (`quench/src/aot/replay_support/input.rs`)
//! reads them from this file, included by path.

pub const LINE_FEED: u16 = b'\n' as u16;
pub const CARRIAGE_RETURN: u16 = b'\r' as u16;

//! Lua 5.4 string library semantics hosted by the runtime: pattern matching (`find`, `match`,
//! `gmatch`, `gsub`) and `format`. The Lua library crate registers these as host functions.

pub mod helpers;
pub mod string_format;
pub mod string_pattern;
mod string_pattern_engine;

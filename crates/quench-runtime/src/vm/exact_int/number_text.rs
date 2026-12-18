//! A float's text in the exact-number languages (Lua's `tostring` and `..`): C's `%.14g`, then `.0`
//! where that text reads as an integer, so a float never prints as an integer.

pub use crate::staged::host_rows::spelling::float_text;

#[cfg(test)]
#[path = "number_text/tests.rs"]
mod tests;

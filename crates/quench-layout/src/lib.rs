#![cfg_attr(not(test), no_std)]

pub mod decimal_digits;
pub mod fdlibm_exponential;
pub mod hex;
pub mod float_layout;
pub mod js_step_head;
// Stencil builds do not use the allocating LEB128 helpers.
#[cfg(not(stencil_build))]
pub mod leb128;
pub mod line_terminators;
pub mod number_format;
pub mod number_radix;
pub mod number_shortest;
pub mod object_encoding;
pub mod site_layout;
pub mod string_layout;
pub mod value_encoding;

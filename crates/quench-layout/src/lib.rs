#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod decimal_digits;
pub mod fdlibm_exponential;
pub mod hex;
pub mod float_layout;
pub mod js_step_head;
pub mod leb128;
pub mod line_terminators;
pub mod number_format;
pub mod number_radix;
pub mod number_shortest;
pub mod object_encoding;
pub mod site_layout;
pub mod string_layout;
pub mod value_encoding;

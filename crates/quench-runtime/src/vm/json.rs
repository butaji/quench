use super::atom_keys::AtomText;
use super::number_parse::{decimal_value, exact_integer, scan_decimal};
use super::object_descriptors::PropertyDescriptorRecord;
use super::wtf16::{JsString, Units};
use super::*;
use crate::units::{CARRIAGE_RETURN, DECIMAL_RADIX, HEXADECIMAL_RADIX, LINE_FEED};
use crate::{number_to_string::AppendBytes as _, unicode};
use std::hash::BuildHasher as _;
use std::io::Write as _;
use std::ops::Range;

mod byte_class;
mod error_message;
mod heap_builder;
mod json_keys;
mod json_parse_revive;
mod json_serialization;
mod parse_builder;
mod parse_stacks;
mod parse_units;
mod parser;
mod plain_write;
mod scan;
mod syntax_error;
mod write_text;
mod writer;
#[cfg(target_arch = "x86_64")]
use byte_class::WHITESPACE_BYTES;
use byte_class::{JsonByteClass, byte_class, byte_class_of, exponent_mark};
use error_message::json_syntax_message;
pub(super) use heap_builder::parse_cache::JsonParseCache;
use heap_builder::{
    JsonBuildError, JsonHeapBuilder, JsonRevivalBuilder, JsonSnapshot, short_run_ends,
};
pub(crate) use parse_builder::json_literal_length;
use parse_builder::*;
use parse_stacks::{JsonFrame, JsonStacks};
use parse_units::*;
use parser::*;
use scan::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    __m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_cmpeq_epi16, _mm_loadu_si128, _mm_min_epu8,
    _mm_movemask_epi8, _mm_or_si128, _mm_packs_epi16, _mm_set1_epi8, _mm_set1_epi16,
    _mm_setzero_si128,
};
use syntax_error::*;
use write_text::*;
pub(crate) use writer::JsonPlainCache;
use writer::*;

const JSON_NULL_INITIAL: u16 = b'n' as u16;
const JSON_TRUE_INITIAL: u16 = b't' as u16;
const JSON_FALSE_INITIAL: u16 = b'f' as u16;
const JSON_QUOTE: u16 = b'"' as u16;
const JSON_ESCAPE: u16 = b'\\' as u16;
const JSON_OBJECT_END: u16 = b'}' as u16;
const JSON_ARRAY_END: u16 = b']' as u16;
const JSON_COMMA: u16 = b',' as u16;
const JSON_COLON: u16 = b':' as u16;
const JSON_MINUS: u16 = b'-' as u16;
const JSON_DIGIT_START: u16 = b'0' as u16;
const JSON_DIGIT_END: u16 = b'9' as u16;
const JSON_UNESCAPED_START: u16 = b' ' as u16;
const JSON_HEX_ESCAPE_DIGITS: usize = 4;
/// The two quote units that bracket a string's text.
const QUOTE_UNITS: usize = 2;
/// The units of a surrogate pair: a high and a low surrogate.
const SURROGATE_PAIR_UNITS: usize = 2;
/// The first byte of a UTF-8 multi-byte sequence, the first byte past ASCII.
const FIRST_NON_ASCII_BYTE: u8 = 0x80;
const JSON_HEX_LETTER_VALUE_START: u16 = 10;
const JSON_BACKSPACE: u16 = b'\x08' as u16;
const JSON_FORM_FEED: u16 = b'\x0C' as u16;

#[cfg(test)]
mod tests;
